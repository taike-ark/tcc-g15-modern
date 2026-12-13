//! Small custom-drawn controls. Every widget registers a hit rect.

use crate::render::{r, Rect, Renderer};
use crate::theme::{Color, FS_CAPTION, FS_H2, R_CARD, R_CHIP, R_CONTROL, W_BODY, W_MEDIUM, W_SEMI};

use super::{Action, HitKind, SliderField, Ui};

impl Ui {
    pub(crate) fn card(&self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        out.fill_rr(rect, R_CARD, p.card);
        out.stroke_rr(rect, R_CARD, 1.0, p.stroke);
    }

    pub(crate) fn card_title(&self, out: &mut Renderer, rect: Rect, title: &str) {
        let p = self.theme.palette;
        out.text_left(
            title,
            rect.left + 18.0,
            rect.top + 12.0,
            rect.width() - 36.0,
            24.0,
            FS_H2,
            W_SEMI,
            p.text,
        );
    }

    pub(crate) fn chip(
        &mut self,
        out: &mut Renderer,
        rect: Rect,
        label: &str,
        selected: bool,
        action: Action,
    ) {
        let p = self.theme.palette;
        let id = self.hit(rect, HitKind::Action(action));
        let hovered = self.is_hover(id);
        if selected {
            out.fill_rr(rect, R_CHIP, p.accent_soft);
            out.stroke_rr(rect, R_CHIP, 1.0, p.accent.with_alpha(0.55));
        } else if hovered {
            out.fill_rr(rect, R_CHIP, p.hover);
            out.stroke_rr(rect, R_CHIP, 1.0, p.stroke);
        } else {
            out.fill_rr(rect, R_CHIP, p.card_alt);
            out.stroke_rr(rect, R_CHIP, 1.0, p.stroke);
        }
        let color = if selected {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_secondary
        };
        out.text(label, rect, 11.0, if selected { W_SEMI } else { W_BODY }, color, 2, false);
    }

    pub(crate) fn button(
        &mut self,
        out: &mut Renderer,
        rect: Rect,
        label: &str,
        primary: bool,
        action: Action,
    ) {
        let p = self.theme.palette;
        let id = self.hit(rect, HitKind::Action(action));
        let hovered = self.is_hover(id);
        let accent = self.theme.mode_color(self.snapshot.mode);
        if primary {
            let color = if hovered {
                accent.mix(crate::theme::rgb(0xFFFFFF), 0.10)
            } else {
                accent
            };
            out.fill_rr(rect, R_CONTROL, color);
            out.text(label, rect, 12.0, W_SEMI, p.on_accent, 2, false);
        } else {
            out.fill_rr(rect, R_CONTROL, if hovered { p.card_alt } else { p.card });
            out.stroke_rr(rect, R_CONTROL, 1.0, if hovered { accent.with_alpha(0.6) } else { p.stroke });
            out.text(
                label,
                rect,
                12.0,
                W_MEDIUM,
                if hovered { p.text } else { p.text_secondary },
                2,
                false,
            );
        }
    }

    pub(crate) fn toggle(&mut self, out: &mut Renderer, rect: Rect, on: bool, action: Action) {
        let p = self.theme.palette;
        let id = self.hit(rect, HitKind::Action(action));
        let accent = self.theme.mode_color(self.snapshot.mode);
        let hovered = self.is_hover(id);
        let track = r(rect.left, rect.top + (rect.height() - 22.0) * 0.5, 40.0, 22.0);
        out.fill_rr(
            track,
            11.0,
            if on {
                accent
            } else {
                p.track
            },
        );
        if hovered {
            out.stroke_rr(track, 11.0, 1.0, accent.with_alpha(0.5));
        }
        let knob_x = if on {
            track.right - 11.0
        } else {
            track.left + 11.0
        };
        out.fill_circle(knob_x, track.top + 11.0, 8.0, if on { p.on_accent } else { p.text_secondary });
    }

    pub(crate) fn slider(
        &mut self,
        out: &mut Renderer,
        rect: Rect,
        field: SliderField,
        value: i32,
        label: &str,
        suffix: &str,
    ) {
        let p = self.theme.palette;
        let (min, max, _step) = super::slider_spec(field);
        let id = self.hit(rect, HitKind::Slider(field));
        let hovered = self.is_hover(id);
        let accent = self.theme.mode_color(self.snapshot.mode);
        out.text_left(
            label,
            rect.left,
            rect.top,
            rect.width() * 0.7,
            16.0,
            FS_CAPTION,
            W_BODY,
            p.text_secondary,
        );
        out.text_right(
            &format!("{value}{suffix}"),
            rect.left + rect.width() * 0.3,
            rect.top,
            rect.width() * 0.7,
            16.0,
            11.0,
            W_SEMI,
            p.text,
        );
        let track = r(rect.left, rect.top + 24.0, rect.width(), 6.0);
        out.fill_rr(track, 3.0, p.track);
        let t = ((value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0);
        let filled = r(track.left, track.top, track.width() * t, 6.0);
        if t > 0.01 {
            out.fill_rr(filled, 3.0, accent);
        }
        let knob_x = track.left + track.width() * t;
        let knob_r = if hovered || self.is_active(id) { 7.0 } else { 6.0 };
        out.fill_circle(knob_x, track.top + 3.0, knob_r, p.text);
        out.fill_circle(knob_x, track.top + 3.0, (knob_r - 2.5).max(1.0), accent);
    }

    pub(crate) fn bar(&self, out: &mut Renderer, rect: Rect, fraction: f32, color: Color) {
        let p = self.theme.palette;
        out.fill_rr(rect, rect.height() * 0.5, p.track);
        let t = fraction.clamp(0.0, 1.0);
        if t > 0.01 {
            let w = (rect.width() * t).max(rect.height());
            out.fill_rr(r(rect.left, rect.top, w, rect.height()), rect.height() * 0.5, color);
        }
    }

    /// Segmented arc gauge. `fraction` 0..1. The signature visual element.
    pub(crate) fn gauge(
        &self,
        out: &mut Renderer,
        cx: f32,
        cy: f32,
        radius: f32,
        fraction: f32,
        color: Color,
    ) {
        let p = self.theme.palette;
        let start = 150.0;
        let sweep = 240.0;
        // Base arc
        out.arc(cx, cy, radius, start, sweep, 2.0, p.divider);
        // Ticks
        let ticks = 48;
        for i in 0..ticks {
            let t = i as f32 / (ticks - 1) as f32;
            let angle = (start + sweep * t).to_radians();
            let active = t <= fraction;
            let inner = radius - if active { 14.0 } else { 8.0 };
            let outer = radius - 3.0;
            let c = if active { color } else { p.text_tertiary.with_alpha(0.35) };
            out.line(
                cx + inner * angle.cos(),
                cy + inner * angle.sin(),
                cx + outer * angle.cos(),
                cy + outer * angle.sin(),
                if active { 2.4 } else { 1.2 },
                c,
            );
        }
        // Value arc
        let value_sweep = sweep * fraction.clamp(0.0, 1.0);
        if value_sweep > 0.5 {
            out.arc(cx, cy, radius - 22.0, start, value_sweep, 6.0, color);
        }
        // Small centre marker instead of a filled hub (keeps the card clean).
        out.fill_circle(cx, cy, 3.0, color.with_alpha(0.55));
    }

    pub(crate) fn sparkline(
        &self,
        out: &mut Renderer,
        rect: Rect,
        values: &[f32],
        color: Color,
        fill: bool,
    ) {
        let p = self.theme.palette;
        if values.len() < 2 || rect.width() < 8.0 {
            return;
        }
        let (mut min, mut max) = (f32::MAX, f32::MIN);
        for v in values {
            min = min.min(*v);
            max = max.max(*v);
        }
        if (max - min).abs() < 1.0 {
            max += 1.0;
            min -= 1.0;
        }
        let pad = (max - min) * 0.15;
        min -= pad;
        max += pad;
        let mut pts = Vec::with_capacity(values.len());
        for (i, v) in values.iter().enumerate() {
            let x = rect.left + (i as f32 / (values.len() - 1) as f32) * rect.width();
            let y = rect.bottom - ((v - min) / (max - min)) * rect.height();
            pts.push((x, y));
        }
        if fill {
            let mut polygon = pts.clone();
            polygon.push((rect.right, rect.bottom));
            polygon.push((rect.left, rect.bottom));
            out.filled_polygon(&polygon, color.with_alpha(0.10));
        }
        out.polyline(&pts, 1.8, color);
        let _ = p;
    }

}
