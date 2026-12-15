//! Window class registration and small window helpers.
#![allow(dead_code)]

use crate::com::wide;
use crate::ffi;
use crate::types::*;

/// Opt into Per-Monitor V2 DPI awareness before any window is created.
/// Without this the process is DPI-unaware at 125%/150% and Windows
/// bitmap-stretches it, clipping the right/bottom of the UI.
pub fn enable_dpi_awareness() {
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
    }
    #[link(name = "shcore")]
    extern "system" {
        fn SetProcessDpiAwareness(value: i32) -> i32;
    }
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
    if unsafe { SetProcessDpiAwarenessContext(-4) } != 0 {
        return;
    }
    // PROCESS_PER_MONITOR_DPI_AWARE = 2
    if unsafe { SetProcessDpiAwareness(2) } >= 0 {
        return;
    }
    unsafe {
        SetProcessDPIAware();
    }
}
use core::ffi::c_void;

pub fn register_class(name: &str, wndproc: WNDPROC) -> Result<ATOM, u32> {
    let class = wide(name);
    let wc = WNDCLASSEXW {
        cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: unsafe { ffi::GetModuleHandleW(core::ptr::null()) },
        hIcon: load_app_icon(),
        hCursor: unsafe { ffi::LoadCursorW(core::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: core::ptr::null_mut(),
        lpszMenuName: core::ptr::null(),
        lpszClassName: class.as_ptr(),
        hIconSm: load_app_icon(),
    };
    let atom = unsafe { ffi::RegisterClassExW(&wc) };
    if atom == 0 {
        Err(unsafe { ffi::GetLastError() })
    } else {
        Ok(atom)
    }
}

/// Load the application icon embedded as resource 101 (the main project's
/// `app.ico`). Falls back to the stock application icon when the resource is
/// missing (for example a non-icon development build).
pub fn load_app_icon() -> HICON {
    unsafe {
        let module = ffi::GetModuleHandleW(core::ptr::null());
        let icon = ffi::LoadIconW(module, 101usize as *const u16);
        if icon.is_null() {
            ffi::LoadIconW(core::ptr::null_mut(), 32512usize as *const u16)
        } else {
            icon
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create_window(
    class_name: &str,
    title: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    param: *mut c_void,
) -> Option<HWND> {
    let class = wide(class_name);
    let title = wide(title);
    let hwnd = unsafe {
        ffi::CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            ffi::GetModuleHandleW(core::ptr::null()),
            param,
        )
    };
    if hwnd.is_null() {
        None
    } else {
        Some(hwnd)
    }
}

pub fn set_dark_mode(hwnd: HWND, dark: bool) {
    let value: BOOL = if dark { 1 } else { 0 };
    unsafe {
        ffi::DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const BOOL as *const c_void,
            core::mem::size_of::<BOOL>() as u32,
        );
    }
}

pub fn set_round_corners(hwnd: HWND, round: bool) {
    let preference: u32 = if round { DWMWCP_ROUND } else { 1 }; // 1 = DONOTROUND
    unsafe {
        ffi::DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &preference as *const u32 as *const c_void,
            4,
        );
    }
}

pub fn set_border_color(hwnd: HWND, color: u32) {
    unsafe {
        ffi::DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const u32 as *const c_void,
            4,
        );
    }
}

pub fn dpi_of(hwnd: HWND) -> u32 {
    let dpi = unsafe { ffi::GetDpiForWindow(hwnd) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}

pub fn work_area(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = ffi::MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: core::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if ffi::GetMonitorInfoW(monitor, &mut info) != 0 {
            info.rcWork
        } else {
            RECT::new(0, 0, 1920, 1080)
        }
    }
}

/// Clamp a window rectangle to the monitor work area (keeping it reachable).
pub fn clamp_rect(rect: RECT, work: RECT) -> RECT {
    let w = rect.width().max(200);
    let h = rect.height().max(200);
    // Prefer fully visible on the work area; only allow partial off-screen
    // when the window is larger than the monitor.
    let left = if w <= work.width() {
        rect.left.clamp(work.left, work.right - w)
    } else {
        rect.left.max(work.left)
    };
    let top = if h <= work.height() {
        rect.top.clamp(work.top, work.bottom - h)
    } else {
        rect.top.max(work.top)
    };
    RECT::new(left, top, left + w, top + h)
}

pub fn center_in_work(win: RECT, work: RECT) -> RECT {
    let w = win.width();
    let h = win.height();
    let x = work.left + (work.width() - w) / 2;
    let y = work.top + (work.height() - h) / 2;
    RECT::new(x, y, x + w, y + h)
}
