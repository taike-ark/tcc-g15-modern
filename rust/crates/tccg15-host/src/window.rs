//! Window class registration, message routing and the message loop.

use tccg15_win::gui;
use tccg15_win::types::*;

use crate::app::{Host, FLYOUT_CLASS};

pub const MAIN_CLASS: &str = "TccG15MainWindow";

pub fn register_classes() -> Result<(), String> {
    gui::register_class(MAIN_CLASS, main_proc).map_err(|e| format!("注册主窗口类失败:{e}"))?;
    gui::register_class(FLYOUT_CLASS, flyout_proc).map_err(|e| format!("注册托盘弹层类失败:{e}"))?;
    Ok(())
}

pub fn create_main() -> Option<HWND> {
    boot("create_main: before CreateWindowExW");
    let hwnd = gui::create_window(
        MAIN_CLASS,
        "TCC-G15",
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
        WS_EX_APPWINDOW,
        0,
        0,
        1120,
        720,
        core::ptr::null_mut(),
    );
    boot(if hwnd.is_some() {
        "create_main: window created"
    } else {
        "create_main: CreateWindowExW failed"
    });
    hwnd
}

fn boot(message: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("tccg15-boot.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

pub unsafe extern "system" fn main_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let host = tccg15_win::ffi::GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Host;
    if !host.is_null() {
        return (*host).handle_message(msg, w, l);
    }
    tccg15_win::ffi::DefWindowProcW(hwnd, msg, w, l)
}

pub unsafe extern "system" fn flyout_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let host = tccg15_win::ffi::GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Host;
    if !host.is_null() {
        return (*host).flyout_message(msg, w, l);
    }
    tccg15_win::ffi::DefWindowProcW(hwnd, msg, w, l)
}

pub fn run_message_loop() {
    let mut msg = MSG::default();
    loop {
        let result = unsafe { tccg15_win::ffi::GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        unsafe {
            tccg15_win::ffi::TranslateMessage(&msg);
            tccg15_win::ffi::DispatchMessageW(&msg);
        }
    }
}
