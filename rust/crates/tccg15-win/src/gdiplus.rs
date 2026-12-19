//! GDI+ PNG encoder (compressed screenshots without a third-party crate).

#![allow(dead_code)]

use crate::com::wide;
use crate::types::{GUID, HDC};
use core::ffi::c_void;

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> u32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *const u8,
        bitmap: *mut *mut c_void,
    ) -> u32;
    fn GdipSaveImageToFile(
        image: *mut c_void,
        filename: *const u16,
        clsid_encoder: *const GUID,
        encoder_params: *const c_void,
    ) -> u32;
    fn GdipDisposeImage(image: *mut c_void) -> u32;
    fn GdipCreateFromHDC(hdc: HDC, graphics: *mut *mut c_void) -> u32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> u32;
    fn GdipSetTextRenderingHint(graphics: *mut c_void, hint: i32) -> u32;
    fn GdipCreateFontFamilyFromName(
        name: *const u16,
        font_collection: *mut c_void,
        family: *mut *mut c_void,
    ) -> u32;
    fn GdipDeleteFontFamily(family: *mut c_void) -> u32;
    fn GdipCreateFont(
        family: *mut c_void,
        em_size: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> u32;
    fn GdipDeleteFont(font: *mut c_void) -> u32;
    fn GdipCreateStringFormat(
        format_attributes: i32,
        language: u16,
        format: *mut *mut c_void,
    ) -> u32;
    fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> u32;
    fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> u32;
    fn GdipDeleteStringFormat(format: *mut c_void) -> u32;
    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> u32;
    fn GdipDeleteBrush(brush: *mut c_void) -> u32;
    fn GdipDrawString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *mut c_void,
        layout_rect: *const RectF,
        string_format: *mut c_void,
        brush: *mut c_void,
    ) -> u32;
}

const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

const PNG_ENCODER: GUID = GUID {
    data1: 0x557C_F406,
    data2: 0x1A04,
    data3: 0x11D3,
    data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
};

#[repr(C)]
struct RectF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// Draw one line with GDI+ (Segoe UI Bold, ClearTypeGridFit), matching the C#
/// tray renderer. `layout` is in pixels relative to the HDC origin.
pub fn draw_text_on_hdc(
    hdc: HDC,
    text: &str,
    layout: (f32, f32, f32, f32),
    em_size: f32,
    rgb: [u8; 3],
) -> bool {
    let mut token: usize = 0;
    let input = GdiplusStartupInput {
        gdiplus_version: 1,
        debug_event_callback: core::ptr::null(),
        suppress_background_thread: 0,
        suppress_external_codecs: 0,
    };
    let status = unsafe { GdiplusStartup(&mut token, &input, core::ptr::null_mut()) };
    if status != 0 {
        return false;
    }
    let mut ok = false;
    unsafe {
        let mut graphics: *mut c_void = core::ptr::null_mut();
        if GdipCreateFromHDC(hdc, &mut graphics) == 0 && !graphics.is_null() {
            // 5 = TextRenderingHintClearTypeGridFit, same as C#'s
            // TextRenderingHint.ClearTypeGridFit.
            GdipSetTextRenderingHint(graphics, 5);
            let mut family: *mut c_void = core::ptr::null_mut();
            let face = wide("Segoe UI");
            if GdipCreateFontFamilyFromName(face.as_ptr(), core::ptr::null_mut(), &mut family) == 0
                && !family.is_null()
            {
                let mut font: *mut c_void = core::ptr::null_mut();
                // FontStyleBold = 1, UnitPixel = 2.
                if GdipCreateFont(family, em_size, 1, 2, &mut font) == 0 && !font.is_null() {
                    let mut format: *mut c_void = core::ptr::null_mut();
                    if GdipCreateStringFormat(0, 0, &mut format) == 0 && !format.is_null() {
                        // StringAlignmentCenter = 1 for both axes.
                        GdipSetStringFormatAlign(format, 1);
                        GdipSetStringFormatLineAlign(format, 1);
                        let color = 0xFF00_0000
                            | ((rgb[0] as u32) << 16)
                            | ((rgb[1] as u32) << 8)
                            | rgb[2] as u32;
                        let mut brush: *mut c_void = core::ptr::null_mut();
                        if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                            let text_wide = wide(text);
                            let rect = RectF {
                                x: layout.0,
                                y: layout.1,
                                width: layout.2,
                                height: layout.3,
                            };
                            ok = GdipDrawString(
                                graphics,
                                text_wide.as_ptr(),
                                (text_wide.len().saturating_sub(1)) as i32,
                                font,
                                &rect,
                                format,
                                brush,
                            ) == 0;
                            GdipDeleteBrush(brush);
                        }
                        GdipDeleteStringFormat(format);
                    }
                    GdipDeleteFont(font);
                }
                GdipDeleteFontFamily(family);
            }
            GdipDeleteGraphics(graphics);
        }
        GdiplusShutdown(token);
    }
    ok
}

/// A single GDI+ lifetime shared by all screenshots in one process.
pub struct Encoder {
    token: usize,
}

impl Encoder {
    pub fn new() -> Result<Self, String> {
        let mut token: usize = 0;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: core::ptr::null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        let status = unsafe { GdiplusStartup(&mut token, &input, core::ptr::null_mut()) };
        if status != 0 {
            return Err(format!("GDI+ 初始化失败(状态 {status})"));
        }
        Ok(Self { token })
    }

    pub fn save(&self, path: &str, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() < expected {
        return Err("像素缓冲过小".to_string());
    }
    // GDI+ wants BGRA (little-endian ARGB).
    let mut bgra = Vec::with_capacity(expected);
    for chunk in rgba[..expected].chunks_exact(4) {
        bgra.push(chunk[2]);
        bgra.push(chunk[1]);
        bgra.push(chunk[0]);
        bgra.push(255);
    }

    let mut bitmap: *mut c_void = core::ptr::null_mut();
    let status = unsafe {
        GdipCreateBitmapFromScan0(
            width as i32,
            height as i32,
            (width * 4) as i32,
            PIXEL_FORMAT_32BPP_ARGB,
            bgra.as_ptr(),
            &mut bitmap as *mut *mut c_void,
        )
    };
    if status != 0 || bitmap.is_null() {
        return Err(format!("创建 GDI+ 位图失败(状态 {status})"));
    }

    let filename = wide(path);
    let status = unsafe {
        GdipSaveImageToFile(
            bitmap,
            filename.as_ptr(),
            &PNG_ENCODER,
            core::ptr::null(),
        )
    };
    unsafe { GdipDisposeImage(bitmap) };
    if status != 0 {
        return Err(format!("GDI+ 保存 PNG 失败(状态 {status})"));
    }
    Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.token) };
    }
}

/// Save an RGBA buffer (opaque) as a compressed PNG.
pub fn save_png(path: &str, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let encoder = Encoder::new()?;
    encoder.save(path, width, height, rgba)
}
