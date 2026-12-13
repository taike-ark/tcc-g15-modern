//! Named mutex single-instance guard.

use tccg15_win::com::wide;
use tccg15_win::ffi;
use tccg15_win::types::*;

/// The Rust edition uses its own mutex so it can run side by side with the C#
/// edition during the parallel-branch period. Double-launching the Rust
/// edition is still prevented.
pub const INSTANCE_MUTEX: &str = r"Local\TccG15Modern.Rust.Instance";

pub struct SingleInstance {
    handle: HANDLE,
}

impl SingleInstance {
    pub fn acquire(name: &str) -> Option<Self> {
        let name_w = wide(name);
        let handle = unsafe { ffi::CreateMutexW(core::ptr::null(), 0, name_w.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        if unsafe { ffi::GetLastError() } == 183 {
            // ERROR_ALREADY_EXISTS
            unsafe { ffi::CloseHandle(handle) };
            return None;
        }
        Some(Self { handle })
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { ffi::CloseHandle(self.handle) };
        }
    }
}
