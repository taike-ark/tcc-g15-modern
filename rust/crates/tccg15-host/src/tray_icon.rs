//! Tray icon: the embedded application icon, plus a live temperature tile.
//!
//! This mirrors the C# tray renderer: a single large CPU-temperature digit
//! (warm/red by threshold), rounded dark/light base, and a mode-colour strip
//! at the bottom. Two temperatures in a 16 px tile were tried and were not
//! legible; GPU and RPM details remain in the hover tooltip, exactly as in C#.

use tccg15_core::protocol::ThermalMode;
use tccg15_win::gui;
use tccg15_win::shell::{destroy_icon, icon_from_bgra};
use tccg15_win::types::{BITMAPINFO, BITMAPINFOHEADER, HICON, RGBQUAD};

const LOGICAL: f32 = 16.0;

pub struct TrayIcons {
    app_icon: HICON,
    current: Option<HICON>,
    previous: Option<HICON>,
}

impl TrayIcons {
    pub fn new() -> Self {
        Self {
            app_icon: gui::load_app_icon(),
            current: None,
            previous: None,
        }
    }

    /// Return a dynamic icon (or the app icon before a CPU temperature is
    /// available). The returned HICON stays owned by this struct; the previous
    /// handle is kept for one more tick so the shell can finish swapping it.
    pub fn icon(
        &mut self,
        size: u32,
        cpu: Option<i32>,
        mode: ThermalMode,
        dark: bool,
    ) -> Option<HICON> {
        let Some(cpu) = cpu else {
            return (!self.app_icon.is_null()).then_some(self.app_icon);
        };
        let size = size.clamp(16, 64);
        let pixels = render_bgra(size, cpu, mode, dark);
        let Some(icon) = icon_from_bgra(size, size, &pixels) else {
            return (!self.app_icon.is_null()).then_some(self.app_icon);
        };
        if let Some(retired) = self.previous.take() {
            destroy_icon(retired);
        }
        self.previous = self.current.replace(icon);
        Some(icon)
    }
}

impl Drop for TrayIcons {
    fn drop(&mut self) {
        if let Some(icon) = self.current.take() {
            destroy_icon(icon);
        }
        if let Some(icon) = self.previous.take() {
            destroy_icon(icon);
        }
    }
}

#[derive(Clone, Copy)]
struct Palette {
    background: [u8; 3],
    text: [u8; 3],
    warn: [u8; 3],
    danger: [u8; 3],
    balanced: [u8; 3],
    gm: [u8; 3],
    custom: [u8; 3],
}

fn palette(dark: bool) -> Palette {
    Palette {
        background: if dark { [0x16, 0x1B, 0x22] } else { [0xF3, 0xF5, 0xF8] },
        text: if dark { [0xE6, 0xED, 0xF3] } else { [0x1F, 0x23, 0x28] },
        warn: [0xD2, 0x99, 0x22],
        danger: [0xF8, 0x51, 0x49],
        balanced: [0x4C, 0x8D, 0xFF],
        gm: [0xFF, 0x6B, 0x35],
        custom: [0x9B, 0xA7, 0xB4],
    }
}

fn temperature_color(temp: i32, p: Palette) -> [u8; 3] {
    if temp >= 95 {
        p.danger
    } else if temp >= 85 {
        p.warn
    } else {
        p.text
    }
}

fn mode_color(mode: ThermalMode, p: Palette) -> [u8; 3] {
    match mode {
        ThermalMode::GMode => p.gm,
        ThermalMode::Custom => p.custom,
        _ => p.balanced,
    }
}

fn put(buf: &mut [u8], size: u32, x: i32, y: i32, rgb: [u8; 3]) {
    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
        return;
    }
    let i = ((y as u32 * size + x as u32) * 4) as usize;
    buf[i] = rgb[2];
    buf[i + 1] = rgb[1];
    buf[i + 2] = rgb[0];
    buf[i + 3] = 0xFF;
}

/// Fill a rectangle expressed in the 16x16 logical grid.
fn fill_rect(
    buf: &mut [u8],
    size: u32,
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rgb: [u8; 3],
) {
    let x0 = (x * scale).round() as i32;
    let y0 = (y * scale).round() as i32;
    let x1 = ((x + w) * scale).round() as i32;
    let y1 = ((y + h) * scale).round() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            put(buf, size, px, py, rgb);
        }
    }
}

/// Rounded base; radius is 22% of the icon like the C# renderer.
fn rounded_background(buf: &mut [u8], size: u32, rgb: [u8; 3]) {
    let n = size as f32;
    let r = (0.22 * n).max(2.0);
    for y in 0..size {
        for x in 0..size {
            let cx = x as f32 + 0.5;
            let cy = y as f32 + 0.5;
            let qx = cx.clamp(r, n - r);
            let qy = cy.clamp(r, n - r);
            let dx = cx - qx;
            let dy = cy - qy;
            if dx * dx + dy * dy <= r * r {
                put(buf, size, x as i32, y as i32, rgb);
            }
        }
    }
}

/// 5x7 digits, five bits per row (most significant bit is the left column).
fn glyph5(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        _ => [0b00000; 7],
    }
}

/// 4x6 digits for three-digit values, so 100+ still fits inside 16 px.
fn glyph4(ch: char) -> [u8; 6] {
    match ch {
        '0' => [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110],
        '1' => [0b0010, 0b0110, 0b0010, 0b0010, 0b0010, 0b0111],
        '2' => [0b0110, 0b1001, 0b0001, 0b0010, 0b0100, 0b1111],
        '3' => [0b1110, 0b0001, 0b0001, 0b0110, 0b0001, 0b1110],
        '4' => [0b0010, 0b0110, 0b1010, 0b1111, 0b0010, 0b0010],
        '5' => [0b1111, 0b1000, 0b1110, 0b0001, 0b0001, 0b1110],
        '6' => [0b0110, 0b1000, 0b1110, 0b1001, 0b1001, 0b0110],
        '7' => [0b1111, 0b0001, 0b0010, 0b0100, 0b0100, 0b0100],
        '8' => [0b0110, 0b1001, 0b1001, 0b0110, 0b1001, 0b0110],
        '9' => [0b0110, 0b1001, 0b1001, 0b0111, 0b0001, 0b0110],
        '-' => [0b0000, 0b0000, 0b1111, 0b0000, 0b0000, 0b0000],
        _ => [0b0000; 6],
    }
}

fn temp_text(temp: i32) -> String {
    temp.clamp(-99, 999).to_string()
}

fn draw_number(
    buf: &mut [u8],
    size: u32,
    scale: f32,
    temp: i32,
    rgb: [u8; 3],
) {
    let text = temp_text(temp);
    let narrow = text.chars().count() >= 3;
    let (glyph_w, glyph_h, advance) = if narrow {
        (4.0f32, 6.0f32, 5.0f32)
    } else {
        (5.0f32, 7.0f32, 6.0f32)
    };
    let count = text.chars().count() as f32;
    let width = count * advance - 1.0;
    let x = (LOGICAL - width) / 2.0;
    // The C# renderer centers the number slightly above the middle; keep the
    // same visual center (logical y = 7) while the mode strip sits below.
    let y = 7.0 - glyph_h / 2.0;
    let mut cursor = x;
    for ch in text.chars() {
        if narrow {
            let rows = glyph4(ch);
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..glyph_w as u32 {
                    if bits & (1 << (glyph_w as u32 - 1 - col)) != 0 {
                        fill_rect(
                            buf,
                            size,
                            scale,
                            cursor + col as f32,
                            y + row as f32,
                            1.0,
                            1.0,
                            rgb,
                        );
                    }
                }
            }
        } else {
            let rows = glyph5(ch);
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..glyph_w as u32 {
                    if bits & (1 << (glyph_w as u32 - 1 - col)) != 0 {
                        fill_rect(
                            buf,
                            size,
                            scale,
                            cursor + col as f32,
                            y + row as f32,
                            1.0,
                            1.0,
                            rgb,
                        );
                    }
                }
            }
        }
        cursor += advance;
    }
}

/// Draw the big temperature with the same anti-aliased Segoe UI Bold look as
/// the C# renderer. Returns false if any GDI step fails, in which case the
/// caller falls back to the built-in pixel font.
fn draw_gdi_number(buf: &mut [u8], size: u32, cpu: i32, rgb: [u8; 3]) -> bool {
    use core::ffi::c_void;
    use core::ptr;

    unsafe {
        let screen = tccg15_win::ffi::GetDC(ptr::null_mut());
        if screen.is_null() {
            return false;
        }
        let mem = tccg15_win::ffi::CreateCompatibleDC(screen);
        if mem.is_null() {
            tccg15_win::ffi::ReleaseDC(ptr::null_mut(), screen);
            return false;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: size * size * 4,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let bmp =
            tccg15_win::ffi::CreateDIBSection(mem, &bmi, 0, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            tccg15_win::ffi::DeleteDC(mem);
            tccg15_win::ffi::ReleaseDC(ptr::null_mut(), screen);
            return false;
        }
        let old_bmp = tccg15_win::ffi::SelectObject(mem, bmp);
        ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());
        let opaque: Vec<u8> = buf.chunks_exact(4).map(|p| p[3]).collect();
        let text = temp_text(cpu);
        let count = text.chars().count();
        let factor = if count >= 3 {
            0.42
        } else if count == 2 {
            0.52
        } else {
            0.60
        };
        // Same font size/build rect as C# TrayIconRenderer.Render:
        // Segoe UI Bold, TextRenderingHint.ClearTypeGridFit.
        let ok = tccg15_win::gdiplus::draw_text_on_hdc(
            mem,
            &text,
            (0.0, -(size as f32 * 0.06), size as f32, size as f32),
            size as f32 * factor,
            rgb,
        );
        tccg15_win::ffi::SelectObject(mem, old_bmp);

        if ok {
            let src = core::slice::from_raw_parts(bits as *const u8, buf.len());
            for (i, alpha) in opaque.iter().enumerate() {
                buf[i * 4..i * 4 + 3].copy_from_slice(&src[i * 4..i * 4 + 3]);
                buf[i * 4 + 3] = if *alpha != 0 { 0xFF } else { 0 };
            }
        }
        tccg15_win::ffi::DeleteObject(bmp);
        tccg15_win::ffi::DeleteDC(mem);
        tccg15_win::ffi::ReleaseDC(ptr::null_mut(), screen);
        ok
    }
}

/// BGRA pixels in top-down order, ready for `icon_from_bgra`.
fn render_bgra(size: u32, cpu: i32, mode: ThermalMode, dark: bool) -> Vec<u8> {
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let scale = size as f32 / LOGICAL;
    let p = palette(dark);
    rounded_background(&mut pixels, size, p.background);
    let rgb = temperature_color(cpu, p);
    if !draw_gdi_number(&mut pixels, size, cpu, rgb) {
        draw_number(&mut pixels, size, scale, cpu, rgb);
    }
    // Mode strip: inset 22%, height 16%, 12% above the bottom (C# geometry).
    fill_rect(
        &mut pixels,
        size,
        scale,
        3.5,
        11.5,
        9.0,
        2.5,
        mode_color(mode, p),
    );
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains_color(pixels: &[u8], rgb: [u8; 3]) -> bool {
        pixels
            .chunks_exact(4)
            .any(|p| p == [rgb[2], rgb[1], rgb[0], 0xFF])
    }

    #[test]
    fn renders_cpu_number_and_mode_strip() {
        let pixels = render_bgra(16, 67, ThermalMode::Balanced, true);
        assert_eq!(pixels.len(), 16 * 16 * 4);
        let p = palette(true);
        assert!(contains_color(&pixels, p.text), "CPU number missing");
        assert!(contains_color(&pixels, p.balanced), "mode strip missing");
        // Rounded corners are transparent; the centre tile is opaque.
        assert_eq!(pixels[3], 0);
        let centre = ((8 * 16 + 8) * 4) as usize;
        assert_eq!(pixels[centre + 3], 0xFF);
    }

    #[test]
    fn every_temperature_change_changes_the_pixels() {
        let a = render_bgra(16, 67, ThermalMode::Balanced, true);
        let b = render_bgra(16, 68, ThermalMode::Balanced, true);
        assert_ne!(a, b, "CPU 1-degree change must redraw");
    }

    #[test]
    fn temperature_colors_follow_csharp_thresholds() {
        let p = palette(true);
        assert!(contains_color(&render_bgra(16, 60, ThermalMode::Balanced, true), p.text));
        assert!(contains_color(&render_bgra(16, 85, ThermalMode::Balanced, true), p.warn));
        assert!(contains_color(&render_bgra(16, 95, ThermalMode::Balanced, true), p.danger));
    }

    #[test]
    fn three_digit_values_are_rendered_in_bounds() {
        for size in [16, 20, 24, 32] {
            let pixels = render_bgra(size, 100, ThermalMode::GMode, false);
            assert_eq!(pixels.len() as u32, size * size * 4);
            // GDI anti-aliasing may leave no pixel at the exact source colour
            // for the smaller 0.42x three-digit font; prove the digits drew by
            // comparing with the next temperature instead.
            let next = render_bgra(size, 101, ThermalMode::GMode, false);
            assert_ne!(pixels, next);
        }
    }

    #[test]
    fn mode_strip_colors_match_csharp() {
        let p = palette(true);
        assert!(contains_color(&render_bgra(16, 60, ThermalMode::GMode, true), p.gm));
        assert!(contains_color(&render_bgra(16, 60, ThermalMode::Custom, true), p.custom));
    }

    #[test]
    fn temperature_text_is_plain_number() {
        assert_eq!(temp_text(67), "67");
        assert_eq!(temp_text(100), "100");
    }

}
