//! Custom tray flyout: a small themed popup, not a native popup menu.

use tccg15_core::protocol::ThermalMode;
use tccg15_ui::render::{r, Rect, Renderer};
use tccg15_ui::theme::{self, W_BODY, W_MEDIUM, W_SEMI};
use tccg15_ui::{Page, Ui};

pub const FLYOUT_W: f32 = 300.0;
pub const FLYOUT_H: f32 = 396.0;

#[derive(Clone, Debug)]
pub enum FlyoutAction {
    Navigate(Page),
    SetMode(ThermalMode),
    ToggleAutostart(bool),
    Quit,
}

pub struct Flyout {
    hits: Vec<(Rect, FlyoutAction)>,
    pub open: bool,
}

impl Flyout {
    pub fn new() -> Self {
        Self {
            hits: Vec::new(),
            open: false,
        }
    }

    pub fn paint(&mut self, out: &mut Renderer, ui: &Ui) {
        self.hits.clear();
        let t = &ui.theme;
        let p = t.palette;
        let w = out.width();
        let h = out.height();
        out.clear(p.field_bottom);
        out.fill_rr(r(0.0, 0.0, w, h), 14.0, p.card);
        out.stroke_rr(r(0.5, 0.5, w - 1.0, h - 1.0), 14.0, 1.0, p.stroke);

        // Header
        out.fill_circle(22.0, 24.0, 5.0, t.mode_color(ui.snapshot.mode));
        out.text_left("TCC-G15", 34.0, 12.0, 120.0, 24.0, 13.0, W_SEMI, p.text);
        out.text_right(
            t.health_text(ui.snapshot.health),
            w - 140.0,
            12.0,
            124.0,
            24.0,
            10.0,
            W_BODY,
            t.health_color(ui.snapshot.health),
        );

        // Temperature tiles
        let tile_w = (w - 42.0) / 2.0;
        for (i, (label, temp, cpu)) in [
            ("CPU", ui.snapshot.cpu_c, true),
            ("GPU", ui.snapshot.gpu_c, false),
        ]
        .iter()
        .enumerate()
        {
            let rect = r(14.0 + i as f32 * (tile_w + 14.0), 46.0, tile_w, 64.0);
            out.fill_rr(rect, 10.0, p.card_alt);
            out.text_left(label, rect.left + 12.0, rect.top + 6.0, 50.0, 18.0, 10.0, W_SEMI, p.text_secondary);
            let color = t.temp_color(*cpu, *temp);
            out.number(
                &temp.map(|v| v.to_string()).unwrap_or_else(|| "--".into()),
                rect.left + 10.0,
                rect.top + 22.0,
                90.0,
                36.0,
                28.0,
                p.text,
                0,
            );
            out.text_left("°C", rect.left + 74.0, rect.top + 32.0, 24.0, 20.0, 11.0, W_MEDIUM, color);
            out.text_right(
                t.temp_role(*cpu, *temp).1,
                rect.right - 52.0,
                rect.top + 8.0,
                42.0,
                18.0,
                9.0,
                W_BODY,
                color,
            );
        }

        // Mode segment
        let seg = r(14.0, 122.0, w - 28.0, 32.0);
        out.fill_rr(seg, 9.0, p.card_alt);
        out.stroke_rr(seg, 9.0, 1.0, p.stroke);
        let inner = (seg.width() - 4.0) / 3.0;
        for (i, mode) in [ThermalMode::Custom, ThermalMode::Balanced, ThermalMode::GMode]
            .iter()
            .enumerate()
        {
            let item = r(seg.left + 2.0 + i as f32 * inner, seg.top + 2.0, inner, seg.height() - 4.0);
            let selected = ui.snapshot.mode == *mode;
            if selected {
                out.fill_rr(item, 7.0, t.mode_color(*mode));
            }
            let label = match mode {
                ThermalMode::Custom => "自定义",
                ThermalMode::Balanced => "均衡",
                _ => "G 模式",
            };
            out.text(
                label,
                item,
                11.0,
                if selected { W_SEMI } else { W_BODY },
                if selected { p.on_accent } else { p.text_secondary },
                2,
                false,
            );
            self.hits.push((item, FlyoutAction::SetMode(*mode)));
        }

        // Navigation
        let pages = [
            (Page::Overview, "打开概览"),
            (Page::Curve, "风扇曲线"),
            (Page::History, "温度历史"),
            (Page::Settings, "设置"),
        ];
        for (i, (page, label)) in pages.iter().enumerate() {
            let row = r(14.0, 166.0 + i as f32 * 30.0, w - 28.0, 28.0);
            out.text_left(label, row.left + 8.0, row.top, row.width() - 40.0, row.height(), 11.5, W_BODY, p.text);
            out.text_right("›", row.right - 20.0, row.top, 20.0, row.height(), 14.0, W_BODY, p.text_tertiary);
            self.hits.push((row, FlyoutAction::Navigate(*page)));
        }

        out.line(14.0, 292.0, w - 14.0, 292.0, 1.0, p.stroke);

        // Autostart row
        let row = r(14.0, 302.0, w - 28.0, 30.0);
        out.text_left("开机自启", row.left + 8.0, row.top, 100.0, row.height(), 11.0, W_BODY, p.text);
        let track = r(row.right - 52.0, row.top + 4.0, 40.0, 22.0);
        out.fill_rr(track, 11.0, if ui.diag.autostart { t.mode_color(ui.snapshot.mode) } else { p.track });
        let knob = if ui.diag.autostart { track.right - 11.0 } else { track.left + 11.0 };
        out.fill_circle(knob, track.top + 11.0, 8.0, if ui.diag.autostart { p.on_accent } else { p.text_secondary });
        self.hits.push((row, FlyoutAction::ToggleAutostart(!ui.diag.autostart)));

        // Quit row
        let row = r(14.0, 338.0, w - 28.0, 30.0);
        out.text_left("退出 TCC-G15", row.left + 8.0, row.top, 120.0, row.height(), 11.0, W_MEDIUM, p.danger);
        self.hits.push((row, FlyoutAction::Quit));

        out.text_center(
            "Esc 或点击别处关闭",
            w * 0.5 - 80.0,
            h - 24.0,
            160.0,
            18.0,
            9.0,
            W_BODY,
            p.text_tertiary,
        );
    }

    pub fn click(&self, x: f32, y: f32) -> Option<FlyoutAction> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom)
            .map(|(_, action)| action.clone())
    }
}

impl Default for Flyout {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
fn dummy(_: theme::Color) {}
