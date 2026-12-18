//! System services: paths, elevation, process metrics, dialogs, clipboard.
#![allow(dead_code)]

use crate::com::{from_wide, wide};
use crate::ffi;
use crate::ffi::{
    OPENFILENAMEW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST,
};
use crate::types::*;
use core::ffi::c_void;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

pub fn exe_path() -> PathBuf {
    let mut buf = vec![0u16; 1024];
    let len = unsafe { ffi::GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), 1024) };
    if len == 0 {
        return PathBuf::from("tccg15.exe");
    }
    PathBuf::from(from_wide(&buf[..len as usize]))
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut psz: *mut u16 = core::ptr::null_mut();
    let hr = unsafe { ffi::SHGetKnownFolderPath(id, 0, core::ptr::null_mut(), &mut psz) };
    if failed(hr) || psz.is_null() {
        return None;
    }
    let s = unsafe {
        let len = (0..).take_while(|&i| *psz.offset(i) != 0).count();
        from_wide(core::slice::from_raw_parts(psz, len))
    };
    unsafe { ffi::CoTaskMemFree(psz as *mut c_void) };
    Some(PathBuf::from(s))
}

pub fn env_var(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

fn dir_is_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe.tmp");
    let ok = std::fs::write(&probe, b"probe").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

pub struct DataDir {
    pub path: PathBuf,
    pub used_fallback: bool,
}

/// `TCCG15_DATA_DIR` -> `%APPDATA%\TccG15Modern` -> `%LOCALAPPDATA%` -> `%TEMP%`.
pub fn resolve_data_dir() -> DataDir {
    if let Some(custom) = env_var("TCCG15_DATA_DIR") {
        if !custom.trim().is_empty() {
            let p = PathBuf::from(custom);
            if dir_is_writable(&p) {
                return DataDir {
                    path: p,
                    used_fallback: false,
                };
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = known_folder(&crate::com::guid::FOLDERID_ROAMING_APP_DATA) {
        candidates.push(p.join("TccG15Rust"));
    } else if let Some(p) = env_var("APPDATA") {
        candidates.push(PathBuf::from(p).join("TccG15Rust"));
    }
    if let Some(p) = known_folder(&crate::com::guid::FOLDERID_LOCAL_APP_DATA) {
        candidates.push(p.join("TccG15Rust"));
    } else if let Some(p) = env_var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(p).join("TccG15Rust"));
    }
    if let Some(p) = env_var("TEMP") {
        candidates.push(PathBuf::from(p).join("TccG15Rust"));
    }

    for (i, c) in candidates.iter().enumerate() {
        if dir_is_writable(c) {
            return DataDir {
                path: c.clone(),
                used_fallback: i > 0,
            };
        }
    }
    DataDir {
        path: PathBuf::from(".tccg15"),
        used_fallback: true,
    }
}

// ---------------------------------------------------------------------------
// Process / elevation
// ---------------------------------------------------------------------------

pub fn is_admin() -> bool {
    unsafe {
        let mut token: HANDLE = core::ptr::null_mut();
        if ffi::OpenProcessToken(ffi::GetCurrentProcess(), 0x0008, &mut token) == 0 {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut len: u32 = 0;
        let ok = ffi::GetTokenInformation(
            token,
            20, // TokenElevation
            &mut elevated as *mut u32 as *mut c_void,
            4,
            &mut len,
        ) != 0;
        ffi::CloseHandle(token);
        ok && elevated != 0
    }
}

pub fn process_memory_bytes() -> usize {
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        counters.cb = core::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if ffi::GetProcessMemoryInfo(ffi::GetCurrentProcess(), &mut counters, counters.cb) != 0 {
            counters.WorkingSetSize
        } else {
            0
        }
    }
}

pub fn process_cpu_time_100ns() -> u64 {
    unsafe {
        let mut creation = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit = creation;
        let mut kernel = creation;
        let mut user = creation;
        if ffi::GetProcessTimes(
            ffi::GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        ) == 0
        {
            return 0;
        }
        let k = ((kernel.dwHighDateTime as u64) << 32) | kernel.dwLowDateTime as u64;
        let u = ((user.dwHighDateTime as u64) << 32) | user.dwLowDateTime as u64;
        k + u
    }
}

pub fn local_time() -> SYSTEMTIME {
    let mut st = SYSTEMTIME::default();
    unsafe { ffi::GetLocalTime(&mut st) };
    st
}

pub fn system_time() -> SYSTEMTIME {
    let mut st = SYSTEMTIME::default();
    unsafe { ffi::GetSystemTime(&mut st) };
    st
}

pub fn sleep_ms(ms: u32) {
    unsafe { ffi::Sleep(ms) };
}

// ---------------------------------------------------------------------------
// Child processes
// ---------------------------------------------------------------------------

/// Run a child without a window. `application` is passed as lpApplicationName
/// (an absolute path, so no PATH search), `command_line` is the full command
/// line. Returns None on spawn failure or timeout; a timed-out child is
/// terminated and never reported as exit code STILL_ACTIVE.
pub fn run_hidden(application: &str, command_line: &str) -> Option<u32> {
    let app: Vec<u16> = application
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut cmd: Vec<u16> = command_line.encode_utf16().collect();
    cmd.push(0);
    unsafe {
        let mut si: STARTUPINFOW = core::mem::zeroed();
        si.cb = core::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = core::mem::zeroed();
        let ok = ffi::CreateProcessW(
            app.as_ptr(),
            cmd.as_mut_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            0,
            CREATE_NO_WINDOW,
            core::ptr::null_mut(),
            core::ptr::null(),
            &mut si,
            &mut pi,
        );
        if ok == 0 {
            return None;
        }
        let wait = ffi::WaitForSingleObject(pi.hProcess, 15_000);
        if wait != 0 {
            // WAIT_TIMEOUT (0x102) or a wait failure: never report
            // STILL_ACTIVE (259) as a normal exit code.
            ffi::TerminateProcess(pi.hProcess, 1);
            ffi::CloseHandle(pi.hProcess);
            ffi::CloseHandle(pi.hThread);
            return None;
        }
        let mut code: u32 = 0;
        ffi::GetExitCodeProcess(pi.hProcess, &mut code);
        ffi::CloseHandle(pi.hProcess);
        ffi::CloseHandle(pi.hThread);
        Some(code)
    }
}

pub fn elevate_self(hwnd: HWND, extra_args: &str) -> bool {
    let exe = exe_path();
    let exe_w = wide(&exe.to_string_lossy());
    let op = wide("runas");
    let args = wide(extra_args);
    let result = unsafe {
        ffi::ShellExecuteW(
            hwnd,
            op.as_ptr(),
            exe_w.as_ptr(),
            args.as_ptr(),
            core::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

// ---------------------------------------------------------------------------
// Clipboard / dialogs
// ---------------------------------------------------------------------------

pub fn copy_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    unsafe {
        if ffi::OpenClipboard(hwnd) == 0 {
            return false;
        }
        ffi::EmptyClipboard();
        let mem = ffi::GlobalAlloc(0x0042, bytes); // GMEM_MOVEABLE
        if mem.is_null() {
            ffi::CloseClipboard();
            return false;
        }
        let dst = ffi::GlobalLock(mem) as *mut u16;
        if dst.is_null() {
            ffi::GlobalFree(mem);
            ffi::CloseClipboard();
            return false;
        }
        core::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        ffi::GlobalUnlock(mem);
        ffi::SetClipboardData(13, mem); // CF_UNICODETEXT
        ffi::CloseClipboard();
        true
    }
}

pub fn open_file_dialog(
    hwnd: HWND,
    title: &str,
    filter: &[(&str, &str)],
    default_ext: &str,
    save: bool,
) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let mut filter_str = String::new();
    for (label, pattern) in filter {
        filter_str.push_str(label);
        filter_str.push('\u{0}');
        filter_str.push_str(pattern);
        filter_str.push('\u{0}');
    }
    filter_str.push('\u{0}');
    let filter_w: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w = wide(title);
    let ext_w = wide(default_ext);
    let mut ofn = OPENFILENAMEW::default();
    ofn.lStructSize = core::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.lpstrDefExt = if default_ext.is_empty() {
        core::ptr::null()
    } else {
        ext_w.as_ptr()
    };
    ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    if save {
        ofn.Flags |= OFN_OVERWRITEPROMPT;
    } else {
        ofn.Flags |= OFN_FILEMUSTEXIST;
    }
    let ok = unsafe {
        if save {
            ffi::GetSaveFileNameW(&mut ofn)
        } else {
            ffi::GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let s = from_wide(&file_buf);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

pub fn save_file_dialog(
    hwnd: HWND,
    title: &str,
    filter: &[(&str, &str)],
    default_ext: &str,
    default_name: &str,
) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let seed: Vec<u16> = default_name.encode_utf16().collect();
    for (i, unit) in seed.iter().enumerate().take(file_buf.len() - 1) {
        file_buf[i] = *unit;
    }
    let mut filter_str = String::new();
    for (label, pattern) in filter {
        filter_str.push_str(label);
        filter_str.push('\u{0}');
        filter_str.push_str(pattern);
        filter_str.push('\u{0}');
    }
    filter_str.push('\u{0}');
    let filter_w: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w = wide(title);
    let ext_w = wide(default_ext);
    let mut ofn = OPENFILENAMEW::default();
    ofn.lStructSize = core::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.lpstrDefExt = if default_ext.is_empty() {
        core::ptr::null()
    } else {
        ext_w.as_ptr()
    };
    ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT;
    let ok = unsafe { ffi::GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let s = from_wide(&file_buf);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

pub fn message_box(hwnd: HWND, text: &str, title: &str, flags: u32) -> i32 {
    let t = wide(text);
    let c = wide(title);
    unsafe { ffi::MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), flags) }
}

// ---------------------------------------------------------------------------
// Registry (theme)
// ---------------------------------------------------------------------------

pub fn reg_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let sub = wide(subkey);
    let val = wide(value);
    let mut data: u32 = 0;
    let mut size: u32 = 4;
    let rc = unsafe {
        ffi::RegGetValueW(
            root,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_DWORD,
            core::ptr::null_mut(),
            &mut data as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    if rc == 0 {
        Some(data)
    } else {
        None
    }
}

pub fn reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let sub = wide(subkey);
    let val = wide(value);
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        ffi::RegGetValueW(
            root,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            core::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
        )
    };
    if rc == 0 {
        Some(from_wide(&buf))
    } else {
        None
    }
}

/// `true` when the user prefers the light theme.
pub fn system_prefers_light() -> bool {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v != 0)
    .unwrap_or(false)
}

pub fn accent_color() -> Option<u32> {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\DWM",
        "AccentColor",
    )
    .map(|v| ((v & 0xFF) << 16) | (v & 0xFF00) | ((v >> 16) & 0xFF))
}

pub fn set_dpi_awareness() {
    unsafe {
        if ffi::SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            ffi::SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
        }
    }
}

pub fn command_line_with_args(args: &[String]) -> String {
    let mut s = format!("\"{}\"", exe_path().to_string_lossy());
    for a in args {
        s.push(' ');
        if a.contains(' ') || a.contains('\t') {
            s.push('"');
            s.push_str(a);
            s.push('"');
        } else {
            s.push_str(a);
        }
    }
    s
}
