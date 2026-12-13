//! Global hotkey registration through `RegisterHotKey`.

use tccg15_win::ffi;
use tccg15_win::types::*;

pub const HOTKEY_ID: i32 = 0x5443;

pub struct HotkeyService {
    hwnd: HWND,
    registered: bool,
    current: Option<(u32, u32)>,
}

impl HotkeyService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            registered: false,
            current: None,
        }
    }

    pub fn register(&mut self, vk: u32, modifiers: u32) -> Result<(), String> {
        self.unregister();
        let ok = unsafe {
            ffi::RegisterHotKey(
                self.hwnd,
                HOTKEY_ID,
                modifiers | MOD_NOREPEAT,
                vk,
            )
        };
        if ok == 0 {
            let err = unsafe { ffi::GetLastError() };
            return Err(match err {
                1409 => "热键已被其他程序占用。".to_string(),
                1400 => "热键无效。".to_string(),
                other => format!("注册热键失败(错误 {other})。"),
            });
        }
        self.registered = true;
        self.current = Some((vk, modifiers));
        Ok(())
    }

    pub fn unregister(&mut self) {
        if self.registered {
            unsafe { ffi::UnregisterHotKey(self.hwnd, HOTKEY_ID) };
            self.registered = false;
            self.current = None;
        }
    }

    pub fn current(&self) -> Option<(u32, u32)> {
        self.current
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        self.unregister();
    }
}
