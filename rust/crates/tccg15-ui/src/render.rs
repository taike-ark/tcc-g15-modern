//! Direct2D renderer: flat cards, hairlines, gradients, tick arcs and text.
//!
//! One solid brush is reused for every shape (`SetColor` before each draw), so a
//! frame allocates nothing after warm-up apart from a few cached geometries.

use tccg15_win::com::Com;
use tccg15_win::d2d::*;
use tccg15_win::dib::Dib;
use tccg15_win::dwrite::*;
use tccg15_win::types::*;

use crate::theme::{Color, FONT_DISPLAY, FONT_MONO, FONT_TEXT};

pub type Rect = D2D1_RECT_F;

pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, x + w, y + h)
}

const D2DERR_RECREATE_TARGET: i32 = 0x8899_000C_u32 as i32;

struct FormatEntry {
    key: (u32, u32, u32, u8, u8),
    format: Com<IDWriteTextFormat>,
}

struct LinearEntry {
    key: u64,
    brush: Com<ID2D1LinearGradientBrush>,
}

pub struct Renderer {
    factory: Com<ID2D1Factory>,
    dwrite: Com<IDWriteFactory>,
    hwnd_target: Option<Com<ID2D1HwndRenderTarget>>,
    #[allow(dead_code)]
    dc_target: Option<Com<ID2D1DCRenderTarget>>,
    dib: Option<Dib>,
    target: Com<ID2D1RenderTarget>,
    brush: Com<ID2D1SolidColorBrush>,
    round_stroke: Com<ID2D1StrokeStyle>,
    dash_stroke: Com<ID2D1StrokeStyle>,
    formats: Vec<FormatEntry>,
    linear: Vec<LinearEntry>,
    scratch: Vec<u16>,
    width: f32,
    height: f32,
    dpi: f32,
}

impl Renderer {
    pub fn new(hwnd: HWND, pixel_width: u32, pixel_height: u32, dpi: u32) -> Result<Self, String> {
        let factory = tccg15_win::d2d::create_factory()
            .map_err(|hr| format!("Direct2D 初始化失败:{hr:#010X}"))?;
        let dwrite = create_factory_dwrite()
            .map_err(|hr| format!("DirectWrite 初始化失败:{hr:#010X}"))?;
        let hwnd_target = factory
            .create_hwnd_render_target(hwnd, pixel_width.max(1), pixel_height.max(1))
            .map_err(|hr| format!("创建渲染目标失败:{hr:#010X}"))?;
        let target = hwnd_target
            .query::<ID2D1RenderTarget>()
            .map_err(|hr| format!("查询渲染目标失败:{hr:#010X}"))?;
        let brush = target
            .create_solid_brush(Color::from_rgb(0xFFFFFF))
            .map_err(|hr| format!("创建画刷失败:{hr:#010X}"))?;
        let round_props = D2D1_STROKE_STYLE_PROPERTIES {
            start_cap: D2D1_CAP_STYLE_ROUND,
            end_cap: D2D1_CAP_STYLE_ROUND,
            dash_cap: D2D1_CAP_STYLE_ROUND,
            line_join: D2D1_LINE_JOIN_ROUND,
            miter_limit: 1.0,
            dash_style: D2D1_DASH_STYLE_SOLID,
            dash_offset: 0.0,
        };
        let round_stroke = factory.create_stroke_style(&round_props, &[]).ok();
        let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
            dash_style: D2D1_DASH_STYLE_DASH,
            ..round_props
        };
        let dash_stroke = factory
            .create_stroke_style(&dash_props, &[])
            .ok();
        let dpi = dpi.max(96) as f32;
        target.set_dpi(dpi);
        let renderer = Self {
            factory,
            dwrite,
            hwnd_target: Some(hwnd_target),
            dc_target: None,
            dib: None,
            target,
            brush,
            round_stroke: round_stroke
                .ok_or_else(|| "创建描边样式失败".to_string())?,
            dash_stroke: dash_stroke.ok_or_else(|| "创建虚线样式失败".to_string())?,
            formats: Vec::new(),
            linear: Vec::new(),
            scratch: Vec::with_capacity(256),
            width: pixel_width as f32 * 96.0 / dpi,
            height: pixel_height as f32 * 96.0 / dpi,
            dpi,
        };
        renderer.target.set_text_antialias_mode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        Ok(renderer)
    }

    /// Offscreen renderer used by `--shot` / visual regression. Returns
    /// premultiplied BGRA pixels when captured.
    pub fn new_offscreen(
        pixel_width: u32,
        pixel_height: u32,
        dpi: u32,
    ) -> Result<Self, String> {
        let factory = tccg15_win::d2d::create_factory()
            .map_err(|hr| format!("Direct2D 初始化失败:{hr:#010X}"))?;
        let dwrite = create_factory_dwrite()
            .map_err(|hr| format!("DirectWrite 初始化失败:{hr:#010X}"))?;
        let dpi = dpi.max(96);
        let dc_target = factory
            .create_dc_render_target(dpi as f32, true)
            .map_err(|hr| format!("创建离屏渲染目标失败:{hr:#010X}"))?;
        let dib = Dib::new(pixel_width, pixel_height)
            .ok_or_else(|| "创建 DIB 失败".to_string())?;
        let rect = RECT::new(0, 0, pixel_width as i32, pixel_height as i32);
        dc_target
            .bind_dc(dib.dc, &rect)
            .map_err(|hr| format!("绑定 DC 失败:{hr:#010X}"))?;
        let target = dc_target
            .query::<ID2D1RenderTarget>()
            .map_err(|hr| format!("查询渲染目标失败:{hr:#010X}"))?;
        let brush = target
            .create_solid_brush(Color::from_rgb(0xFFFFFF))
            .map_err(|hr| format!("创建画刷失败:{hr:#010X}"))?;
        let round_props = D2D1_STROKE_STYLE_PROPERTIES {
            start_cap: D2D1_CAP_STYLE_ROUND,
            end_cap: D2D1_CAP_STYLE_ROUND,
            dash_cap: D2D1_CAP_STYLE_ROUND,
            line_join: D2D1_LINE_JOIN_ROUND,
            miter_limit: 1.0,
            dash_style: D2D1_DASH_STYLE_SOLID,
            dash_offset: 0.0,
        };
        let round_stroke = factory
            .create_stroke_style(&round_props, &[])
            .map_err(|hr| format!("创建描边样式失败:{hr:#010X}"))?;
        let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
            dash_style: D2D1_DASH_STYLE_DASH,
            ..round_props
        };
        let dash_stroke = factory
            .create_stroke_style(&dash_props, &[])
            .map_err(|hr| format!("创建虚线样式失败:{hr:#010X}"))?;
        target.set_dpi(dpi as f32);
        target.set_text_antialias_mode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        Ok(Self {
            factory,
            dwrite,
            hwnd_target: None,
            dc_target: Some(dc_target),
            dib: Some(dib),
            target,
            brush,
            round_stroke,
            dash_stroke,
            formats: Vec::new(),
            linear: Vec::new(),
            scratch: Vec::with_capacity(256),
            width: pixel_width as f32 * 96.0 / dpi as f32,
            height: pixel_height as f32 * 96.0 / dpi as f32,
            dpi: dpi as f32,
        })
    }

    pub fn width(&self) -> f32 {
        self.width
    }
    pub fn height(&self) -> f32 {
        self.height
    }
    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    pub fn resize(&mut self, pixel_width: u32, pixel_height: u32, dpi: u32) {
        if let Some(target) = &self.hwnd_target {
            let _ = target.resize(pixel_width.max(1), pixel_height.max(1));
        }
        self.dpi = dpi.max(96) as f32;
        self.target.set_dpi(self.dpi);
        self.width = pixel_width as f32 * 96.0 / self.dpi;
        self.height = pixel_height as f32 * 96.0 / self.dpi;
        // Gradient brushes are geometry-bound; rebuild them next frame.
        self.linear.clear();
    }

    pub fn begin_frame(&mut self) {
        self.target.begin_draw();
    }

    /// Returns false when the device must be recreated.
    pub fn end_frame(&mut self) -> bool {
        let hr = self.target.end_draw();
        if self.hwnd_target.is_some() {
            hr != D2DERR_RECREATE_TARGET
        } else {
            succeeded(hr)
        }
    }

    /// Copy the offscreen surface to RGBA (opaque background assumed).
    pub fn capture_rgba(&self) -> Option<(u32, u32, Vec<u8>)> {
        let dib = self.dib.as_ref()?;
        let src = dib.pixels();
        let mut out = Vec::with_capacity(src.len());
        for chunk in src.chunks_exact(4) {
            out.push(chunk[2]);
            out.push(chunk[1]);
            out.push(chunk[0]);
            out.push(255);
        }
        Some((dib.width, dib.height, out))
    }

    pub fn clear(&mut self, color: Color) {
        self.target.clear(&color);
    }

    fn set(&mut self, color: Color) {
        self.brush.set_color(color);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        self.target.fill_rect(&rect, &b);
    }

    pub fn fill_rr(&mut self, rect: Rect, radius: f32, color: Color) {
        self.set(color);
        let rr = D2D1_ROUNDED_RECT::new(rect, radius);
        let b = Brush::from_solid(&self.brush);
        self.target.fill_rounded_rect(&rr, &b);
    }

    pub fn stroke_rr(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.set(color);
        let rr = D2D1_ROUNDED_RECT::new(rect, radius);
        let b = Brush::from_solid(&self.brush);
        self.target.draw_rounded_rect(&rr, &b, width);
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        self.set(color);
        let e = D2D1_ELLIPSE::new(cx, cy, radius, radius);
        let b = Brush::from_solid(&self.brush);
        self.target.fill_ellipse(&e, &b);
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, width: f32, color: Color) {
        self.set(color);
        let e = D2D1_ELLIPSE::new(cx, cy, radius, radius);
        let b = Brush::from_solid(&self.brush);
        self.target.draw_ellipse(&e, &b, width);
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color) {
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        self.target.draw_line(
            D2D1_POINT_2F { x: x1, y: y1 },
            D2D1_POINT_2F { x: x2, y: y2 },
            &b,
            width,
        );
    }

    pub fn dashed_line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        width: f32,
        color: Color,
    ) {
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        let pt1 = D2D1_POINT_2F { x: x1, y: y1 };
        let pt2 = D2D1_POINT_2F { x: x2, y: y2 };
        // Use a 2-point geometry so the dashed stroke style applies.
        if let Ok(geometry) = self.factory.create_path_geometry() {
            if let Ok(sink) = geometry.open() {
                sink.set_fill_mode(D2D1_FILL_MODE_WINDING);
                sink.begin_figure(pt1, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.add_line(pt2);
                sink.end_figure(D2D1_FIGURE_END_OPEN);
                let _ = sink.close();
                self.target
                    .draw_geometry(&geometry, &b, width, Some(&self.dash_stroke));
            }
        }
    }

    pub fn fill_gradient(&mut self, rect: Rect, top: Color, bottom: Color) {
        let key = color_key(top) ^ color_key(bottom).rotate_left(21) ^ 0x9E37_79B9_7F4A_7C15;
        let index = if let Some(i) = self.linear.iter().position(|e| e.key == key) {
            i
        } else {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: top,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: bottom,
                },
            ];
            match self.target.create_linear_gradient_brush(
                D2D1_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                D2D1_POINT_2F {
                    x: rect.left,
                    y: rect.bottom,
                },
                &stops,
            ) {
                Ok(brush) => {
                    self.linear.push(LinearEntry { key, brush });
                    self.linear.len() - 1
                }
                Err(_) => {
                    self.fill_rect(rect, top);
                    return;
                }
            }
        };
        {
            let brush = &self.linear[index].brush;
            brush.set_start_point(D2D1_POINT_2F {
                x: rect.left,
                y: rect.top,
            });
            brush.set_end_point(D2D1_POINT_2F {
                x: rect.left,
                y: rect.bottom,
            });
            let erased = Brush::from_linear(brush);
            self.target.fill_rect(&rect, &erased);
        }
    }

    pub fn radial_glow(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        inner: Color,
        outer: Color,
    ) {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: inner,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: outer,
            },
        ];
        let Ok(brush) = self
            .target
            .create_radial_gradient_brush(D2D1_POINT_2F { x: cx, y: cy }, radius, &stops)
        else {
            return;
        };
        let rect = r(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
        let erased = Brush::from_radial(&brush);
        self.target.fill_rect(&rect, &erased);
    }

    /// Stroke an arc with round caps. Angles are degrees, 0 = +x, clockwise.
    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        width: f32,
        color: Color,
    ) {
        if sweep_deg.abs() < 0.1 {
            return;
        }
        let sweep = sweep_deg.clamp(-359.9, 359.9);
        // Polyline approximation: avoids D2D arc-segment edge cases and is
        // visually identical at 2-degree steps with round joins.
        let steps = ((sweep.abs() / 2.0).ceil() as usize).clamp(2, 240);
        let mut points = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let angle = (start_deg + sweep * t).to_radians();
            points.push((cx + radius * angle.cos(), cy + radius * angle.sin()));
        }
        self.polyline(&points, width, color);
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let Ok(geometry) = self.factory.create_path_geometry() else {
            return;
        };
        let Ok(sink) = geometry.open() else {
            return;
        };
        sink.set_fill_mode(D2D1_FILL_MODE_WINDING);
        sink.begin_figure(
            D2D1_POINT_2F {
                x: points[0].0,
                y: points[0].1,
            },
            D2D1_FIGURE_BEGIN_HOLLOW,
        );
        let rest: Vec<D2D1_POINT_2F> = points[1..]
            .iter()
            .map(|p| D2D1_POINT_2F { x: p.0, y: p.1 })
            .collect();
        sink.add_lines(&rest);
        sink.end_figure(D2D1_FIGURE_END_OPEN);
        let _ = sink.close();
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        self.target
            .draw_geometry(&geometry, &b, width, Some(&self.round_stroke));
    }

    pub fn filled_polygon(&mut self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let Ok(geometry) = self.factory.create_path_geometry() else {
            return;
        };
        let Ok(sink) = geometry.open() else {
            return;
        };
        sink.set_fill_mode(D2D1_FILL_MODE_WINDING);
        sink.begin_figure(
            D2D1_POINT_2F {
                x: points[0].0,
                y: points[0].1,
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        let rest: Vec<D2D1_POINT_2F> = points[1..]
            .iter()
            .map(|p| D2D1_POINT_2F { x: p.0, y: p.1 })
            .collect();
        sink.add_lines(&rest);
        sink.end_figure(D2D1_FIGURE_END_CLOSED);
        let _ = sink.close();
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        self.target.fill_geometry(&geometry, &b);
    }

    pub fn push_clip(&mut self, rect: Rect) {
        self.target.push_clip(&rect);
    }

    pub fn pop_clip(&mut self) {
        self.target.pop_clip();
    }

    fn format(
        &mut self,
        size: f32,
        weight: u32,
        align: u32,
        mono: bool,
    ) -> Option<&Com<IDWriteTextFormat>> {
        let key = (
            (size * 16.0) as u32,
            weight,
            align,
            if mono { 1 } else { 0 },
            if mono { 0 } else { 1 },
        );
        if let Some(i) = self.formats.iter().position(|f| f.key == key) {
            return Some(&self.formats[i].format);
        }
        let family = if mono {
            FONT_MONO
        } else {
            // Display sizes get the display face for a tighter, editorial feel.
            if size >= 20.0 {
                FONT_DISPLAY
            } else {
                FONT_TEXT
            }
        };
        let format = self.dwrite.create_text_format(family, weight, size).ok()?;
        format.set_text_alignment(align);
        format.set_paragraph_alignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        format.set_word_wrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        format.set_flow_direction(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM);
        self.formats.push(FormatEntry { key, format });
        Some(&self.formats.last().unwrap().format)
    }

    /// Draw text in `rect`. `align` 0=left, 1=right, 2=center.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        content: &str,
        rect: Rect,
        size: f32,
        weight: u32,
        color: Color,
        align: u32,
        mono: bool,
    ) {
        let Some(format) = self.format(size, weight, align, mono).cloned() else {
            return;
        };
        self.scratch.clear();
        self.scratch.extend(content.encode_utf16());
        self.set(color);
        let b = Brush::from_solid(&self.brush);
        // `format` borrows self.formats immutably; clone the brush pointer draw.
        self.target
            .draw_text_utf16(&self.scratch, &format, &rect, &b);
    }

    pub fn text_left(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        weight: u32,
        color: Color,
    ) {
        self.text(s, r(x, y, w, h), size, weight, color, 0, false);
    }

    pub fn text_right(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        weight: u32,
        color: Color,
    ) {
        self.text(s, r(x, y, w, h), size, weight, color, 1, false);
    }

    pub fn text_center(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        weight: u32,
        color: Color,
    ) {
        self.text(s, r(x, y, w, h), size, weight, color, 2, false);
    }

    pub fn number(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        color: Color,
        align: u32,
    ) {
        self.text(s, r(x, y, w, h), size, 600, color, align, true);
    }
}

fn color_key(c: Color) -> u64 {
    let pack = |v: f32| ((v.clamp(0.0, 1.0) * 255.0) as u64) & 0xFF;
    pack(c.r) | (pack(c.g) << 8) | (pack(c.b) << 16) | (pack(c.a) << 24)
}

fn create_factory_dwrite() -> Result<Com<IDWriteFactory>, HRESULT> {
    tccg15_win::dwrite::create_factory()
}
