//! Tray icon rasteriser (software, supersampled 4x) and HICON cache.
//!
//! Rendering the icon ourselves avoids GDI+/WIC and gives a crisp, consistent
//! look at every DPI. Icons are cached by (size, temperature bucket, mode, theme).

use tccg15_core::protocol::ThermalMode;
use tccg15_win::shell;

const FONT: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b010, 0b010, 0b010], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
    [0b000, 0b000, 0b111, 0b000, 0b000], // '-'
];

fn digit_row(ch: char) -> Option<[u8; 5]> {
    let index = match ch {
        '0'..='9' => (ch as u8 - b'0') as usize,
        '-' => 10,
        _ => return None,
    };
    Some(FONT[index])
}

/// Returns top-down BGRA (premultiplied) pixels.
fn raster(size: u32, temp: Option<i32>, mode: ThermalMode, dark: bool) -> Vec<u8> {
    let ss = 4u32;
    let canvas = (size * ss) as usize;
    let mut hi = vec![0u8; canvas * canvas * 4];

    let bg = if dark {
        [0x0F, 0x13, 0x18, 0xFF]
    } else {
        [0xFA, 0xFB, 0xFC, 0xFF]
    };
    let fg = if dark {
        [0xEA, 0xF0, 0xF6, 0xFF]
    } else {
        [0x12, 0x17, 0x1D, 0xFF]
    };
    let accent = match mode {
        ThermalMode::Custom => [0xFF, 0x9E, 0x7C, 0xFF],
        ThermalMode::GMode => [0x4C, 0x8A, 0xFF, 0xFF],
        _ => [0xC6, 0xD8, 0x64, 0xFF],
    };
    let radius = canvas as f32 * 0.24;
    let inset = canvas as f32 * 0.03;
    let left = inset;
    let top = inset;
    let right = canvas as f32 - inset;
    let bottom = canvas as f32 - inset;

    let inside_round = |px: f32, py: f32| -> bool {
        if px < left || px > right || py < top || py > bottom {
            return false;
        }
        let cx = px.clamp(left + radius, right - radius);
        let cy = py.clamp(top + radius, bottom - radius);
        let dx = px - cx;
        let dy = py - cy;
        dx * dx + dy * dy <= radius * radius
    };
    for y in 0..canvas {
        for x in 0..canvas {
            if inside_round(x as f32 + 0.5, y as f32 + 0.5) {
                let i = (y * canvas + x) * 4;
                hi[i..i + 4].copy_from_slice(&bg);
            }
        }
    }

    // Accent bar at the bottom.
    let bar_top = canvas as f32 - canvas as f32 * 0.20;
    for y in 0..canvas {
        if (y as f32) < bar_top {
            continue;
        }
        for x in 0..canvas {
            if inside_round(x as f32 + 0.5, y as f32 + 0.5) {
                let i = (y * canvas + x) * 4;
                hi[i..i + 4].copy_from_slice(&accent);
            }
        }
    }

    // Temperature digits.
    let text = temp
        .map(|t| t.clamp(-9, 99).to_string())
        .unwrap_or_else(|| "--".to_string());
    let scale = ((canvas as f32 * 0.50) / 5.0).floor().max(1.0) as usize;
    let glyph_w = 3 * scale;
    let gap = scale;
    let total_w = text.len() * glyph_w + text.len().saturating_sub(1) * gap;
    let total_h = 5 * scale;
    let start_x = ((canvas as usize).saturating_sub(total_w)) / 2;
    let start_y = ((canvas as usize).saturating_sub(total_h)) / 2 - (canvas as usize / 14);
    for (n, ch) in text.chars().enumerate() {
        let Some(rows) = digit_row(ch) else { continue };
        let gx = start_x + n * (glyph_w + gap);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) == 0 {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let x = gx + col * scale + sx;
                        let y = start_y + row * scale + sy;
                        if x < canvas && y < canvas {
                            let i = (y * canvas + x) * 4;
                            hi[i..i + 4].copy_from_slice(&fg);
                        }
                    }
                }
            }
        }
    }

    // Box downsample (premultiplied alpha).
    let out_size = size as usize;
    let mut out = vec![0u8; out_size * out_size * 4];
    let factor = ss as usize;
    for oy in 0..out_size {
        for ox in 0..out_size {
            let mut acc = [0u32; 4];
            for sy in 0..factor {
                for sx in 0..factor {
                    let x = ox * factor + sx;
                    let y = oy * factor + sy;
                    let i = (y * canvas + x) * 4;
                    for c in 0..4 {
                        acc[c] += hi[i + c] as u32;
                    }
                }
            }
            let n = (factor * factor) as u32;
            let i = (oy * out_size + ox) * 4;
            let a = acc[3] / n;
            for c in 0..3 {
                let premul = acc[c] / n;
                out[i + c] = premul.min(a) as u8;
            }
            out[i + 3] = a as u8;
        }
    }
    out
}

pub struct TrayIcons {
    cache: Vec<(u64, tccg15_win::types::HICON)>,
}

impl TrayIcons {
    pub fn new() -> Self {
        Self { cache: Vec::new() }
    }

    pub fn icon(
        &mut self,
        size: u32,
        temp: Option<i32>,
        mode: ThermalMode,
        dark: bool,
    ) -> Option<tccg15_win::types::HICON> {
        let bucket = temp.unwrap_or(-1).clamp(-1, 120) as u64;
        let key = (size as u64)
            | (bucket << 8)
            | ((mode as u64) << 16)
            | ((dark as u64) << 24);
        if let Some((_, icon)) = self.cache.iter().find(|(k, _)| *k == key) {
            return Some(*icon);
        }
        let pixels = raster(size.max(8), temp, mode, dark);
        let icon = shell::icon_from_bgra(size.max(8), size.max(8), &pixels)?;
        if self.cache.len() > 32 {
            if let Some((_, old)) = self.cache.first() {
                shell::destroy_icon(*old);
            }
            self.cache.remove(0);
        }
        self.cache.push((key, icon));
        Some(icon)
    }
}

impl Drop for TrayIcons {
    fn drop(&mut self) {
        for (_, icon) in &self.cache {
            shell::destroy_icon(*icon);
        }
    }
}
