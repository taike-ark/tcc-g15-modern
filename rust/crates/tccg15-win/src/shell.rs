//! Shell integration: tray icon and generated HICONs.
#![allow(dead_code)]

use crate::com::wide;
use crate::ffi;
use crate::types::*;
use core::ffi::c_void;
use core::ptr;

pub fn icon_from_bgra(width: u32, height: u32, pixels: &[u8]) -> Option<HICON> {
    let expected = (width * height * 4) as usize;
    if pixels.len() < expected || width == 0 || height == 0 {
        return None;
    }
    unsafe {
        let screen_dc = ffi::GetDC(ptr::null_mut());
        let mem_dc = ffi::CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                biSizeImage: width * height * 4,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let color = ffi::CreateDIBSection(mem_dc, &bmi, 0, &mut bits, ptr::null_mut(), 0);
        if color.is_null() || bits.is_null() {
            ffi::DeleteDC(mem_dc);
            ffi::ReleaseDC(ptr::null_mut(), screen_dc);
            return None;
        }
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, expected);

        // All-zero mask = fully opaque; the colour bitmap carries the alpha.
        // CreateBitmap does not initialise its bits, so pass an explicit zeroed
        // buffer (an uninitialised mask can punch random holes in the icon).
        let mask_stride = ((width + 7) / 8) as usize;
        let mask_bits = vec![0u8; mask_stride * height as usize];
        let mask = ffi::CreateBitmap(
            width as i32,
            height as i32,
            1,
            1,
            mask_bits.as_ptr() as *const c_void,
        );
        let info = ICONINFO {
            fIcon: TRUE,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        ffi::DeleteObject(color);
        if !mask.is_null() {
            ffi::DeleteObject(mask);
        }
        ffi::DeleteDC(mem_dc);
        ffi::ReleaseDC(ptr::null_mut(), screen_dc);
        if icon.is_null() {
            None
        } else {
            Some(icon)
        }
    }
}

#[link(name = "user32")]
extern "system" {
    fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
    fn DestroyIcon(hicon: HICON) -> BOOL;
}

pub fn destroy_icon(icon: HICON) {
    if !icon.is_null() {
        unsafe {
            DestroyIcon(icon);
        }
    }
}

pub struct TrayIcon {
    data: NOTIFYICONDATAW,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, id: u32, callback_message: u32) -> Self {
        let mut data: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
        data.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = id;
        data.uCallbackMessage = callback_message;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        Self { data, added: false }
    }

    pub fn add(&mut self) -> bool {
        let ok = unsafe { ffi::Shell_NotifyIconW(NIM_ADD, &mut self.data) } != 0;
        if ok {
            self.added = true;
            self.data.uTimeoutOrVersion = NOTIFYICON_VERSION_4;
            unsafe {
                ffi::Shell_NotifyIconW(NIM_SETVERSION, &mut self.data);
            }
        }
        ok
    }

    pub fn set_icon(&mut self, icon: HICON) -> bool {
        self.data.hIcon = icon;
        self.data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        if !self.added {
            return false;
        }
        (unsafe { ffi::Shell_NotifyIconW(NIM_MODIFY, &mut self.data) }) != 0
    }

    pub fn set_tip(&mut self, tip: &str) -> bool {
        crate::com::write_wide_buf(&mut self.data.szTip, tip);
        self.data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        if !self.added {
            return false;
        }
        (unsafe { ffi::Shell_NotifyIconW(NIM_MODIFY, &mut self.data) }) != 0
    }

    pub fn balloon(&mut self, title: &str, text: &str, flags: u32) -> bool {
        crate::com::write_wide_buf(&mut self.data.szInfoTitle, title);
        crate::com::write_wide_buf(&mut self.data.szInfo, text);
        self.data.dwInfoFlags = flags;
        self.data.uTimeoutOrVersion = 8000;
        self.data.uFlags = NIF_INFO;
        if !self.added {
            return false;
        }
        let ok = unsafe { ffi::Shell_NotifyIconW(NIM_MODIFY, &mut self.data) } != 0;
        self.data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        ok
    }

    pub fn remove(&mut self) {
        if self.added {
            unsafe {
                ffi::Shell_NotifyIconW(NIM_DELETE, &mut self.data);
            }
            self.added = false;
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

pub fn shell_wide(s: &str) -> Vec<u16> {
    wide(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_icon_from_pixels() {
        let mut pixels = vec![0u8; 16 * 16 * 4];
        for px in pixels.chunks_exact_mut(4) {
            px[0] = 0x30;
            px[1] = 0x80;
            px[2] = 0xC0;
            px[3] = 0xFF;
        }
        let icon = icon_from_bgra(16, 16, &pixels);
        assert!(icon.is_some(), "CreateIconIndirect should succeed");
        destroy_icon(icon.unwrap());
    }
}
