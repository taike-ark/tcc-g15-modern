//! Console output for CLI modes of a GUI-subsystem executable.

use tccg15_win::com::wide;
use tccg15_win::ffi;
use tccg15_win::types::*;

pub struct Console {
    handle: HANDLE,
}

impl Console {
    pub fn attach() -> Option<Self> {
        unsafe {
            ffi::AttachConsole(0xFFFF_FFFF);
        }
        let name = wide("CONOUT$");
        let handle = unsafe {
            ffi::CreateFileW(
                name.as_ptr(),
                0x4000_0000, // GENERIC_WRITE
                0x3,          // FILE_SHARE_READ | FILE_SHARE_WRITE
                core::ptr::null(),
                3, // OPEN_EXISTING
                0,
                core::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self { handle })
        }
    }

    pub fn println(&self, text: &str) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.extend("\r\n".encode_utf16());
        let mut written = 0u32;
        unsafe {
            ffi::WriteConsoleW(
                self.handle,
                units.as_ptr() as *const core::ffi::c_void,
                units.len() as u32,
                &mut written,
                core::ptr::null_mut(),
            );
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
            unsafe { ffi::CloseHandle(self.handle) };
        }
    }
}

/// Print to the console when attached. Never blocks automation with a dialog.
pub fn info(title: &str, text: &str) {
    if let Some(console) = Console::attach() {
        console.println(text);
    }
    let _ = title;
}

/// Console output plus a message box — only for interactive, user-facing errors.
pub fn alert(title: &str, text: &str) {
    info(title, text);
    let t = wide(text);
    let c = wide(title);
    unsafe {
        ffi::MessageBoxW(
            core::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST,
        )
    };
}
