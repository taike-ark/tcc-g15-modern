//! 32-bit top-down DIB section for offscreen rendering and icon capture.

use crate::ffi;
use crate::types::*;

pub struct Dib {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub width: u32,
    pub height: u32,
}

impl Dib {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        unsafe {
            let screen = ffi::GetDC(core::ptr::null_mut());
            let dc = ffi::CreateCompatibleDC(screen);
            ffi::ReleaseDC(core::ptr::null_mut(), screen);
            if dc.is_null() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    biSizeImage: width * height * 4,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD::default()],
            };
            let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
            let bitmap = ffi::CreateDIBSection(dc, &bmi, 0, &mut bits, core::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                ffi::DeleteDC(dc);
                return None;
            }
            let old = ffi::SelectObject(dc, bitmap as HGDIOBJ);
            // Zero the buffer (fully transparent).
            core::ptr::write_bytes(bits as *mut u8, 0, (width * height * 4) as usize);
            Some(Self {
                dc,
                bitmap,
                old,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe {
            core::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            ffi::SelectObject(self.dc, self.old);
            ffi::DeleteObject(self.bitmap as HGDIOBJ);
            ffi::DeleteDC(self.dc);
        }
    }
}
