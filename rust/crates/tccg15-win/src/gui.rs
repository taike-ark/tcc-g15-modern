//! Window class registration and small window helpers.
#![allow(dead_code)]

use crate::com::wide;
use crate::ffi;
use crate::types::*;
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
        hIcon: core::ptr::null_mut(),
        hCursor: unsafe { ffi::LoadCursorW(core::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: core::ptr::null_mut(),
        lpszMenuName: core::ptr::null(),
        lpszClassName: class.as_ptr(),
        hIconSm: core::ptr::null_mut(),
    };
    let atom = unsafe { ffi::RegisterClassExW(&wc) };
    if atom == 0 {
        Err(unsafe { ffi::GetLastError() })
    } else {
        Ok(atom)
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
    let mut left = rect.left.min(work.right - 80).max(work.left - w + 80);
    let mut top = rect.top.min(work.bottom - 80).max(work.top - 40);
    if left + w > work.right && work.right - w >= work.left {
        left = work.right - w;
    }
    if top + h > work.bottom && work.bottom - h >= work.top {
        top = work.bottom - h;
    }
    RECT::new(left, top, left + w, top + h)
}

pub fn center_in_work(win: RECT, work: RECT) -> RECT {
    let w = win.width();
    let h = win.height();
    let x = work.left + (work.width() - w) / 2;
    let y = work.top + (work.height() - h) / 2;
    RECT::new(x, y, x + w, y + h)
}
