//! The five pages. All drawing is immediate mode; layout is deterministic.

use tccg15_core::diagnostics::{
    CheckStatus, DiagVerdict, DiagWindow, EventSeverity, CPU_DANGER_C, GPU_DANGER_C,
};
use tccg15_core::history::HistorySample;
use tccg15_core::model::{ChannelHealth, FanRole};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::ThemePreference;

use crate::render::{r, Rect, Renderer};
use crate::theme::{
    Color, FS_CAPTION, FS_METRIC, W_BODY, W_MEDIUM, W_SEMI,
};

use super::{
    speed_to_y, temp_to_x, Action, HistoryRange, HitKind, SliderField, Ui, GAP,
};

fn fmt_temp(t: Option<i32>) -> String {
    t.map(|v| v.to_string()).unwrap_or_else(|| "--".to_string())
}

fn fmt_rpm(rpm: Option<u32>) -> String {
    match rpm {
        Some(v) => thousands(v),
        None => "--".to_string(),
    }
}

fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn pct(value: Option<u32>) -> String {
    value.map(|v| format!("{v}%")).unwrap_or_else(|| "--".to_string())
}

impl Ui {
    // ------------------------------------------------------------------
    // Overview
    // ------------------------------------------------------------------
    pub(crate) fn render_overview(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        let mut y = rect.top;
        let health = self.snapshot.health;
        if health == ChannelHealth::Unavailable || self.diag.stalled {
            let banner = r(rect.left, y, rect.width(), 34.0);
            out.fill_rr(banner, 9.0, p.warn.with_alpha(if p.dark { 0.12 } else { 0.10 }));
            out.stroke_rr(banner, 9.0, 1.0, p.warn.with_alpha(0.35));
            out.fill_circle(banner.left + 16.0, banner.top + 17.0, 3.5, p.warn);
            let text = if self.diag.stalled {
                "硬件通道无响应,采样已暂停;界面仍可操作。"
            } else {
                "设备不可用:请以管理员身份运行,并确认 AWCC 驱动已安装。"
            };
            out.text_left(text, banner.left + 28.0, banner.top, banner.width() - 40.0, banner.height(), 11.5, W_BODY, p.warn);
            y += 44.0;
        }

        let hero_h = 210.0_f32.min(rect.height() * 0.46).max(170.0);
        let hero_w = (rect.width() - GAP) * 0.5;
        let cpu_rect = r(rect.left, y, hero_w, hero_h);
        let gpu_rect = r(rect.left + hero_w + GAP, y, hero_w, hero_h);
        self.hero_card(out, cpu_rect, true);
        self.hero_card(out, gpu_rect, false);

        let bottom_y = y + hero_h + GAP;
        let bottom_h = (rect.bottom - bottom_y).max(120.0);
        let trend_w = (rect.width() - GAP) * 0.52;
        let side_w = (rect.width() - GAP - trend_w - GAP) * 0.5;
        let trend = r(rect.left, bottom_y, trend_w, bottom_h);
        let fans = r(rect.left + trend_w + GAP, bottom_y, side_w, bottom_h);
        let failsafe = r(
            rect.left + trend_w + GAP + side_w + GAP,
            bottom_y,
            side_w,
            bottom_h,
        );
        self.trend_card(out, trend);
        self.fans_card(out, fans);
        self.failsafe_card(out, failsafe);
    }

    fn hero_card(&mut self, out: &mut Renderer, rect: Rect, cpu: bool) {
        let p = self.theme.palette;
        self.card(out, rect);
        let temp = if cpu {
            self.snapshot.cpu_c
        } else {
            self.snapshot.gpu_c
        };
        let rpm = if cpu {
            self.snapshot.cpu_rpm
        } else {
            self.snapshot.gpu_rpm
        };
        let duty = if cpu {
            self.snapshot.cpu_fan_speed
        } else {
            self.snapshot.gpu_fan_speed
        };
        let (color, state) = self.theme.temp_role(cpu, temp);
        let accent = self.theme.mode_color(self.snapshot.mode);

        out.fill_circle(rect.left + 24.0, rect.top + 28.0, 4.0, accent);
        out.text_left(
            if cpu { "CPU" } else { "GPU" },
            rect.left + 34.0,
            rect.top + 16.0,
            120.0,
            24.0,
            12.0,
            W_SEMI,
            p.text_secondary,
        );
        out.text_right(
            if cpu { "处理器" } else { "显卡" },
            rect.right - 150.0,
            rect.top + 16.0,
            128.0,
            24.0,
            FS_CAPTION,
            W_BODY,
            p.text_tertiary,
        );

        let number_box = r(rect.left + 20.0, rect.top + 46.0, 132.0, 74.0);
        out.number(&fmt_temp(temp), number_box.left, number_box.top, number_box.width(), number_box.height(), FS_METRIC, p.text, 0);
        out.text_left(
            "°C",
            rect.left + 150.0,
            rect.top + 66.0,
            50.0,
            30.0,
            18.0,
            W_MEDIUM,
            color,
        );

        // Status pill
        let pill = r(rect.left + 22.0, rect.top + 124.0, 62.0, 22.0);
        out.fill_rr(pill, 11.0, color.with_alpha(0.14));
        out.fill_circle(pill.left + 12.0, pill.top + 11.0, 3.0, color);
        out.text_left(state, pill.left + 20.0, pill.top, 40.0, pill.height(), 10.5, W_MEDIUM, color);

        // Gauge on the right
        let gauge_cx = rect.right - 96.0;
        let gauge_cy = rect.top + 104.0;
        let gauge_r = 66.0_f32.min(rect.height() * 0.33);
        let fraction = ((temp.unwrap_or(30) - 30) as f32 / 70.0).clamp(0.0, 1.0);
        self.gauge(out, gauge_cx, gauge_cy, gauge_r, fraction, color);

        // Bottom metrics
        let row_y = rect.bottom - 42.0;
        out.line(rect.left + 18.0, row_y - 8.0, rect.right - 18.0, row_y - 8.0, 1.0, p.divider);
        out.text_left("RPM", rect.left + 20.0, row_y, 34.0, 24.0, FS_CAPTION, W_BODY, p.text_tertiary);
        out.number(&fmt_rpm(rpm), rect.left + 54.0, row_y, 80.0, 24.0, 14.0, p.text, 0);
        out.text_left("占空比", rect.left + rect.width() * 0.58, row_y, 44.0, 24.0, FS_CAPTION, W_BODY, p.text_tertiary);
        let duty_pct = duty.map(|v| v * 100 / 255).unwrap_or(0);
        out.number(
            &if duty.is_some() { format!("{duty_pct}%") } else { "--".into() },
            rect.left + rect.width() * 0.58 + 48.0,
            row_y,
            64.0,
            24.0,
            14.0,
            p.text,
            0,
        );
    }

    fn trend_card(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        self.card(out, rect);
        self.card_title(out, rect, "温度趋势");
        out.text_right(
            "最近 5 分钟",
            rect.right - 130.0,
            rect.top + 13.0,
            112.0,
            22.0,
            FS_CAPTION,
            W_BODY,
            p.text_tertiary,
        );

        let now = self.snapshot.at_ms;
        let cutoff = now.saturating_sub(300_000);
        let mut cpu_values: Vec<f32> = Vec::new();
        let mut gpu_values: Vec<f32> = Vec::new();
        for s in &self.history {
            if s.at_ms < cutoff {
                continue;
            }
            if let Some(v) = s.cpu_c {
                cpu_values.push(v as f32);
            }
            if let Some(v) = s.gpu_c {
                gpu_values.push(v as f32);
            }
        }
        let chart = r(rect.left + 18.0, rect.top + 46.0, rect.width() - 36.0, rect.height() - 92.0);
        if cpu_values.len() < 2 {
            out.text_center(
                "采样一分钟后就会出现曲线",
                chart.left,
                chart.top,
                chart.width(),
                chart.height(),
                11.5,
                W_BODY,
                p.text_tertiary,
            );
        } else {
            self.sparkline(out, chart, &cpu_values, self.theme.mode_color(ThermalMode::Balanced), true);
            if gpu_values.len() >= 2 {
                self.sparkline(out, chart, &gpu_values, p.gmode.with_alpha(0.85), false);
            }
        }
        let (min, avg, max) = summarize(&cpu_values);
        out.text_left(
            &format!("CPU {min}° · 均 {avg}° · {max}°"),
            rect.left + 18.0,
            rect.bottom - 30.0,
            200.0,
            22.0,
            FS_CAPTION,
            W_BODY,
            p.text_secondary,
        );
        out.text_right(
            "CPU",
            rect.right - 110.0,
            rect.bottom - 30.0,
            44.0,
            22.0,
            FS_CAPTION,
            W_MEDIUM,
            self.theme.mode_color(ThermalMode::Balanced),
        );
        out.text_right(
            "GPU",
            rect.right - 56.0,
            rect.bottom - 30.0,
            38.0,
            22.0,
            FS_CAPTION,
            W_MEDIUM,
            p.gmode,
        );
    }

    fn fans_card(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        self.card(out, rect);
        self.card_title(out, rect, "风扇");
        let rows = [
            ("CPU", self.snapshot.cpu_rpm, self.snapshot.cpu_fan_percent, self.snapshot.cpu_fan_speed),
            ("GPU", self.snapshot.gpu_rpm, self.snapshot.gpu_fan_percent, self.snapshot.gpu_fan_speed),
        ];
        let row_h = ((rect.height() - 58.0) / 2.0).min(64.0);
        for (i, (label, rpm, percent, duty)) in rows.iter().enumerate() {
            let y = rect.top + 48.0 + i as f32 * row_h;
            out.text_left(label, rect.left + 18.0, y, 36.0, 18.0, 11.0, W_SEMI, p.text_secondary);
            out.number(&fmt_rpm(*rpm), rect.left + 54.0, y - 2.0, 70.0, 20.0, 13.0, p.text, 0);
            out.text_right(
                &pct(*percent),
                rect.right - 42.0,
                y - 2.0,
                34.0,
                20.0,
                10.5,
                W_BODY,
                p.text_tertiary,
            );
            let bar = r(rect.left + 18.0, y + 22.0, rect.width() - 36.0, 6.0);
            let fraction = rpm.map(|v| (v as f32 / 5200.0).clamp(0.0, 1.0)).unwrap_or(0.0);
            self.bar(
                out,
                bar,
                fraction,
                if i == 0 {
                    self.theme.mode_color(self.snapshot.mode)
                } else {
                    p.gmode
                },
            );
            let duty_txt = duty.map(|v| format!("{}%", v * 100 / 255)).unwrap_or_else(|| "--".into());
            out.text_left(
                &format!("目标占空比 {duty_txt}"),
                rect.left + 18.0,
                y + 30.0,
                140.0,
                18.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
        }
    }

    fn failsafe_card(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        self.card(out, rect);
        self.card_title(out, rect, "失效保护");
        let state = self.snapshot.fail_safe;
        let color = self.theme.fail_safe_color(state);
        let pill = r(rect.left + 18.0, rect.top + 46.0, 84.0, 26.0);
        out.fill_rr(pill, 13.0, color.with_alpha(0.14));
        out.fill_circle(pill.left + 14.0, pill.top + 13.0, 4.0, color);
        out.text_left(
            state.label(),
            pill.left + 24.0,
            pill.top,
            56.0,
            pill.height(),
            11.0,
            W_SEMI,
            color,
        );
        let enabled = self.settings.fail_safe_enabled;
        out.text_right(
            if enabled { "已启用" } else { "已关闭" },
            rect.right - 72.0,
            rect.top + 46.0,
            54.0,
            26.0,
            10.5,
            W_BODY,
            if enabled { p.text_secondary } else { p.text_tertiary },
        );
        let rows = [
            format!(
                "CPU 阈值 {} ℃ · GPU 阈值 {} ℃",
                self.settings.cpu_threshold_c, self.settings.gpu_threshold_c
            ),
            format!(
                "持续 {} s 触发 · {} s 复位",
                self.settings.trigger_delay_seconds, self.settings.reset_delay_seconds
            ),
            format!(
                "传感器失败{}",
                if self.settings.trip_on_sensor_failure { "也触发" } else { "不触发" }
            ),
        ];
        for (i, text) in rows.iter().enumerate() {
            out.text_left(
                text,
                rect.left + 18.0,
                rect.top + 84.0 + i as f32 * 22.0,
                rect.width() - 36.0,
                20.0,
                FS_CAPTION,
                W_BODY,
                p.text_secondary,
            );
        }
        out.text_left(
            "阈值下方 3 ℃ 进入预警",
            rect.left + 18.0,
            rect.bottom - 28.0,
            rect.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );

        // Threshold scale with live markers.
        let scale = r(rect.left + 18.0, rect.bottom - 76.0, rect.width() - 36.0, 8.0);
        out.fill_rr(scale, 4.0, p.track);
        let x_of = |temp: i32| scale.left + ((temp.clamp(40, 100) - 40) as f32 / 60.0) * scale.width();
        for (temp, color) in [
            (self.settings.cpu_threshold_c, p.warn),
            (self.settings.gpu_threshold_c, self.theme.mode_color(ThermalMode::GMode)),
        ] {
            let x = x_of(temp);
            out.line(x, scale.top - 3.0, x, scale.bottom + 3.0, 2.0, color);
        }
        if let Some(temp) = self.snapshot.cpu_c {
            let x = x_of(temp);
            out.fill_circle(x, scale.top + 4.0, 4.0, self.theme.temp_color(true, Some(temp)));
        }
        if let Some(temp) = self.snapshot.gpu_c {
            let x = x_of(temp);
            out.fill_circle(x, scale.top + 4.0, 4.0, self.theme.temp_color(false, Some(temp)));
        }
        out.text_left("40°", scale.left, scale.bottom + 8.0, 30.0, 16.0, 9.0, W_BODY, p.text_tertiary);
        out.text_right("100°", scale.right - 30.0, scale.bottom + 8.0, 30.0, 16.0, 9.0, W_BODY, p.text_tertiary);
    }

    // ------------------------------------------------------------------
    // Curve
    // ------------------------------------------------------------------
    pub(crate) fn render_curve(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        let left_w = (rect.width() - GAP) * 0.62;
        let left = r(rect.left, rect.top, left_w, rect.height());
        let right = r(rect.left + left_w + GAP, rect.top, rect.width() - left_w - GAP, rect.height());
        self.card(out, left);
        self.card(out, right);

        // The editor only ever drives the fans in Custom mode. Balanced and
        // G mode are run by the Dell firmware, which exposes no curve to the
        // app, so showing the editable custom curve there would be misleading.
        let custom_active = self.snapshot.mode == ThermalMode::Custom;
        let mode = self.snapshot.mode;

        // Role + enable
        let cpu = self.curve_role == FanRole::Cpu;
        let chip_w = 64.0;
        self.chip(out, r(left.left + 18.0, left.top + 14.0, chip_w, 26.0), "CPU", cpu, Action::SetCurveRole(FanRole::Cpu));
        self.chip(out, r(left.left + 18.0 + chip_w + 6.0, left.top + 14.0, chip_w, 26.0), "GPU", !cpu, Action::SetCurveRole(FanRole::Gpu));
        if custom_active {
            let enable_rect = r(left.right - 140.0, left.top + 14.0, 120.0, 26.0);
            out.text_right("启用曲线", enable_rect.left - 4.0, enable_rect.top, 74.0, 26.0, FS_CAPTION, W_BODY, p.text_secondary);
            let toggle_rect = r(enable_rect.right - 44.0, enable_rect.top + 2.0, 44.0, 22.0);
            self.toggle(out, toggle_rect, self.curve_enabled, Action::SetCurveEnabled(!self.curve_enabled));
            let _ = enable_rect;
        } else {
            out.text_right(
                &format!("{} · 固件控制", mode.display_name()),
                left.left + 170.0,
                left.top + 14.0,
                left.width() - 188.0,
                26.0,
                FS_CAPTION,
                W_BODY,
                self.theme.mode_color(mode),
            );
        }

        let plot = r(left.left + 18.0, left.top + 56.0, left.width() - 36.0, left.height() - 156.0);
        if custom_active {
            self.draw_curve_editor(out, plot);
        } else {
            self.draw_firmware_curve_state(out, plot);
        }

        let preset_y = left.bottom - 88.0;
        if custom_active {
            // Presets
            out.text_left("预设", left.left + 18.0, preset_y, 32.0, 24.0, FS_CAPTION, W_BODY, p.text_tertiary);
            let names = ["静音", "均衡", "性能"];
            for (i, name) in names.iter().enumerate() {
                let chip = r(left.left + 54.0 + i as f32 * 60.0, preset_y, 54.0, 24.0);
                self.chip(out, chip, name, false, Action::LoadPreset { role: self.curve_role, name: name.to_string() });
            }
            // Actions
            let apply = r(left.right - 116.0, left.bottom - 90.0, 98.0, 32.0);
            self.button(out, apply, "应用曲线", true, Action::ApplyCurve { role: self.curve_role, points: self.curve_points.clone(), enabled: self.curve_enabled });
            let reset = r(left.right - 236.0, left.bottom - 90.0, 112.0, 32.0);
            self.button(out, reset, "重置为预设", false, Action::LoadPreset { role: self.curve_role, name: self.settings.curve_preset.clone() });

            out.text_left(
                "拖动节点调整;空白处单击加点;右键删除节点(至少保留 2 个)。吸附 5 ℃ / 5%。",
                left.left + 18.0,
                left.bottom - 44.0,
                left.width() - 36.0,
                18.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
        } else {
            out.text_left(
                "自定义曲线编辑仅在「自定义」模式下可用。",
                left.left + 18.0,
                preset_y,
                left.width() - 220.0,
                24.0,
                FS_CAPTION,
                W_BODY,
                p.text_tertiary,
            );
            let cta = r(left.right - 184.0, left.bottom - 90.0, 166.0, 32.0);
            self.button(out, cta, "切到自定义并编辑", true, Action::OpenCustomCurve);
            out.text_left(
                "切回自定义后，曲线页恢复显示并可继续编辑你的自定义曲线，曲线不会丢失。",
                left.left + 18.0,
                left.bottom - 44.0,
                left.width() - 36.0,
                18.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
        }

        // Right panel
        let temp = if cpu { self.snapshot.cpu_c } else { self.snapshot.gpu_c };
        let duty = if cpu { self.snapshot.cpu_fan_speed } else { self.snapshot.gpu_fan_speed };
        let rpm = if cpu { self.snapshot.cpu_rpm } else { self.snapshot.gpu_rpm };
        self.card_title(out, right, "当前状态");
        let color = self.theme.temp_color(cpu, temp);
        out.text_left("温度", right.left + 18.0, right.top + 54.0, 60.0, 22.0, FS_CAPTION, W_BODY, p.text_tertiary);
        out.number(
            &fmt_temp(temp),
            right.left + 18.0,
            right.top + 76.0,
            120.0,
            48.0,
            42.0,
            p.text,
            0,
        );
        out.text_left("°C", right.left + 104.0, right.top + 96.0, 40.0, 24.0, 14.0, W_MEDIUM, color);
        if custom_active {
            out.line(right.left + 18.0, right.top + 158.0, right.right - 18.0, right.top + 158.0, 1.0, p.divider);
            let target = evaluate_draft(&self.curve_points, temp);
            out.text_left(
                &format!("曲线目标占空比 {}%", target.map(|v| v * 100 / 255).unwrap_or(0)),
                right.left + 18.0,
                right.top + 128.0,
                right.width() - 36.0,
                20.0,
                11.0,
                W_BODY,
                p.text_secondary,
            );
            out.text_left(
                &format!("当前写入 {}", duty.map(|v| format!("{}%", v * 100 / 255)).unwrap_or_else(|| "--".into())),
                right.left + 18.0,
                right.top + 148.0,
                right.width() - 36.0,
                18.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
            out.text_left("节点", right.left + 18.0, right.top + 172.0, 60.0, 20.0, FS_CAPTION, W_BODY, p.text_tertiary);
            out.text_right(
                &format!("{} 个", self.curve_points.len()),
                right.left + 54.0,
                right.top + 172.0,
                right.width() - 72.0,
                20.0,
                FS_CAPTION,
                W_MEDIUM,
                p.text,
            );
            let list_top = right.top + 200.0;
            let max_rows = ((right.height() - 300.0) / 22.0).max(2.0) as usize;
            for (i, point) in self.curve_points.iter().take(max_rows).enumerate() {
                let y = list_top + i as f32 * 22.0;
                out.text_left(
                    &format!("{} ℃", point.temp_c),
                    right.left + 18.0,
                    y,
                    60.0,
                    20.0,
                    10.5,
                    W_BODY,
                    p.text_secondary,
                );
                out.text_right(
                    &format!("{}%", point.speed * 100 / 255),
                    right.left + 78.0,
                    y,
                    right.width() - 96.0,
                    20.0,
                    10.5,
                    W_MEDIUM,
                    p.text,
                );
            }
            if let Some(error) = curve_error(&self.curve_points) {
                out.text_left(
                    &error,
                    right.left + 18.0,
                    right.bottom - 70.0,
                    right.width() - 36.0,
                    18.0,
                    10.5,
                    W_BODY,
                    p.danger,
                );
            } else if !self.curve_enabled {
                out.text_left(
                    "曲线未启用,自定义模式下使用固定占空比。",
                    right.left + 18.0,
                    right.bottom - 48.0,
                    right.width() - 36.0,
                    18.0,
                    10.5,
                    W_BODY,
                    p.text_tertiary,
                );
            }
        } else {
            out.text_left(
                &format!("{}模式", mode.display_name()),
                right.left + 18.0,
                right.top + 128.0,
                right.width() - 36.0,
                20.0,
                11.0,
                W_BODY,
                p.text_secondary,
            );
            out.text_left(
                "软件曲线 未生效（固件自动控制）",
                right.left + 18.0,
                right.top + 148.0,
                right.width() - 36.0,
                18.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
            out.line(right.left + 18.0, right.top + 172.0, right.right - 18.0, right.top + 172.0, 1.0, p.divider);
            let rows: [(&str, String); 4] = [
                ("当前模式", mode.display_name().to_string()),
                ("风扇控制", "Dell 固件自动".to_string()),
                ("软件曲线", "未生效".to_string()),
                ("当前转速", format!("{} RPM", fmt_rpm(rpm))),
            ];
            for (i, (label, value)) in rows.iter().enumerate() {
                let y = right.top + 184.0 + i as f32 * 24.0;
                out.text_left(label, right.left + 18.0, y, 90.0, 20.0, FS_CAPTION, W_BODY, p.text_tertiary);
                out.text_right(value, right.left + 96.0, y, right.width() - 114.0, 20.0, FS_CAPTION, W_MEDIUM, p.text);
            }
            out.text_left(
                "此模式下不使用自定义曲线，应用也不向风扇写入占空比。",
                right.left + 18.0,
                right.bottom - 64.0,
                right.width() - 36.0,
                36.0,
                10.5,
                W_BODY,
                p.text_tertiary,
            );
        }
    }

    /// Read-only placeholder shown on the curve page while Balanced / G mode
    /// is active. The firmware owns fan control in those modes and its curve
    /// cannot be read over WMI, so no curve is drawn rather than a made-up one.
    fn draw_firmware_curve_state(&mut self, out: &mut Renderer, plot: Rect) {
        let p = self.theme.palette;
        let mode = self.snapshot.mode;
        out.fill_rr(plot, 10.0, p.card_alt);
        out.stroke_rr(plot, 10.0, 1.0, p.stroke);
        let accent = self.theme.mode_color(mode);
        let title_y = plot.top + (plot.height() * 0.5 - 66.0).max(16.0);
        let w = plot.width() - 48.0;
        out.text_center(
            &format!("{} · 固件自动控制", mode.display_name()),
            plot.left + 24.0,
            title_y,
            w,
            30.0,
            15.0,
            W_SEMI,
            accent,
        );
        out.text_center(
            "此模式下风扇由 Dell 固件按内置曲线调节。",
            plot.left + 24.0,
            title_y + 38.0,
            w,
            22.0,
            11.5,
            W_BODY,
            p.text_secondary,
        );
        out.text_center(
            "应用不下发软件曲线，也无法从固件读取曲线数据。",
            plot.left + 24.0,
            title_y + 62.0,
            w,
            22.0,
            11.5,
            W_BODY,
            p.text_secondary,
        );
        out.text_center(
            "切回「自定义」可查看并继续编辑你的自定义曲线（曲线不会丢失）。",
            plot.left + 24.0,
            title_y + 94.0,
            w,
            22.0,
            10.5,
            W_BODY,
            p.text_tertiary,
        );
    }

    fn draw_curve_editor(&mut self, out: &mut Renderer, plot: Rect) {
        let p = self.theme.palette;
        out.fill_rr(plot, 10.0, p.card_alt);
        out.stroke_rr(plot, 10.0, 1.0, p.stroke);
        // Grid
        for t in (40..=100).step_by(10) {
            let x = temp_to_x(plot, t);
            out.line(x, plot.top + 8.0, x, plot.bottom - 8.0, 1.0, p.divider);
            out.text_center(
                &format!("{t}"),
                x - 16.0,
                plot.bottom - 4.0,
                32.0,
                18.0,
                9.0,
                W_BODY,
                p.text_tertiary,
            );
        }
        for s in [0, 25, 50, 75, 100] {
            let y = plot.bottom - s as f32 / 100.0 * plot.height();
            out.line(plot.left + 8.0, y, plot.right - 8.0, y, 1.0, p.divider);
            out.text_right(
                &format!("{s}%"),
                plot.left - 2.0,
                y - 9.0,
                40.0,
                18.0,
                9.0,
                W_BODY,
                p.text_tertiary,
            );
        }
        // Area + curve
        if self.curve_points.len() >= 2 {
            let mut pts: Vec<(f32, f32)> = Vec::with_capacity(self.curve_points.len());
            for point in &self.curve_points {
                pts.push((temp_to_x(plot, point.temp_c), speed_to_y(plot, point.speed)));
            }
            let mut polygon = pts.clone();
            polygon.push((pts[pts.len() - 1].0, plot.bottom - 8.0));
            polygon.push((pts[0].0, plot.bottom - 8.0));
            out.filled_polygon(&polygon, self.theme.mode_color(self.snapshot.mode).with_alpha(0.10));
            out.polyline(&pts, 2.2, self.theme.mode_color(self.snapshot.mode));
        }
        // Current temperature marker
        let current = if self.curve_role == FanRole::Cpu {
            self.snapshot.cpu_c
        } else {
            self.snapshot.gpu_c
        };
        if let Some(temp) = current {
            if (35..=100).contains(&temp) {
                let x = temp_to_x(plot, temp);
                out.dashed_line(x, plot.top + 8.0, x, plot.bottom - 8.0, 1.2, p.warn.with_alpha(0.8));
            }
        }
        // Nodes
        for point in &self.curve_points {
            let x = temp_to_x(plot, point.temp_c);
            let y = speed_to_y(plot, point.speed);
            out.fill_circle(x, y, 7.0, p.card);
            out.fill_circle(x, y, 5.0, self.theme.mode_color(self.snapshot.mode));
        }
        // Editor hit area. Nodes sit on the plot edge at 0/100% speed, and
        // their circles extend outside the plot; include that overhang so the
        // top/bottom nodes are as easy to grab as nodes in the middle.
        self.hit(curve_hit_rect(plot), HitKind::Curve);
    }

    // ------------------------------------------------------------------
    // History
    // ------------------------------------------------------------------
    pub(crate) fn render_history(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        // Range chips + export on the header line
        let mut x = rect.left;
        let y = rect.top;
        for range in [
            HistoryRange::FiveMinutes,
            HistoryRange::ThirtyMinutes,
            HistoryRange::TwoHours,
        ] {
            let chip = r(x, y, 70.0, 28.0);
            self.chip(out, chip, range.label(), self.range == range, Action::SetRange(range));
            x += 76.0;
        }
        let export = r(rect.right - 96.0, y, 96.0, 28.0);
        self.button(out, export, "导出 CSV", false, Action::ExportCsv);

        let card = r(rect.left, y + 40.0, rect.width(), rect.height() - 40.0);
        self.card(out, card);
        // Legend
        out.fill_circle(card.right - 96.0, card.top + 26.0, 3.5, self.theme.mode_color(ThermalMode::Balanced));
        out.text_left("CPU", card.right - 88.0, card.top + 16.0, 30.0, 20.0, 10.0, W_MEDIUM, p.text_secondary);
        out.fill_circle(card.right - 52.0, card.top + 26.0, 3.5, p.gmode);
        out.text_left("GPU", card.right - 44.0, card.top + 16.0, 30.0, 20.0, 10.0, W_MEDIUM, p.text_secondary);
        let plot = r(card.left + 64.0, card.top + 44.0, card.width() - 86.0, card.height() - 104.0);
        if plot.height() < 40.0 {
            return;
        }
        // grid
        for t in (20..=100).step_by(20) {
            let y = plot.bottom - (t - 20) as f32 / 80.0 * plot.height();
            out.line(plot.left, y, plot.right, y, 1.0, p.divider);
            out.text_right(&format!("{t}°"), plot.left - 46.0, y - 9.0, 38.0, 18.0, 9.0, W_BODY, p.text_tertiary);
        }
        let samples = &self.history;
        if samples.len() < 2 {
            out.text_center(
                "还没有足够的采样点。",
                plot.left,
                plot.top,
                plot.width(),
                plot.height(),
                12.0,
                W_BODY,
                p.text_tertiary,
            );
            return;
        }
        let first = samples[0].at_ms;
        let last = samples[samples.len() - 1].at_ms;
        let span = (last - first).max(1) as f32;
        let x_of = |t: u64| plot.left + ((t - first) as f32 / span) * plot.width();
        let y_of = |temp: i16| plot.bottom - ((temp as f32 - 20.0) / 80.0) * plot.height();
        // mode markers
        let mut previous_mode = samples[0].mode;
        for s in samples.iter().skip(1) {
            if s.mode != previous_mode {
                let x = x_of(s.at_ms);
                out.dashed_line(x, plot.top, x, plot.bottom, 1.0, p.accent.with_alpha(0.35));
                previous_mode = s.mode;
            }
        }
        // lines
        let mut cpu_pts = Vec::with_capacity(samples.len());
        let mut gpu_pts = Vec::with_capacity(samples.len());
        for s in samples {
            if let Some(t) = s.cpu_c {
                cpu_pts.push((x_of(s.at_ms), y_of(t)));
            }
            if let Some(t) = s.gpu_c {
                gpu_pts.push((x_of(s.at_ms), y_of(t)));
            }
        }
        if cpu_pts.len() >= 3 {
            let mut area = cpu_pts.clone();
            area.push((cpu_pts[cpu_pts.len() - 1].0, plot.bottom));
            area.push((cpu_pts[0].0, plot.bottom));
            out.filled_polygon(&area, self.theme.mode_color(ThermalMode::Balanced).with_alpha(0.07));
        }
        out.polyline(&gpu_pts, 1.6, p.gmode);
        out.polyline(&cpu_pts, 2.0, self.theme.mode_color(ThermalMode::Balanced));
        // axis labels
        out.text_left(
            &format!("-{}", self.range.label()),
            plot.left,
            plot.bottom + 6.0,
            90.0,
            18.0,
            9.0,
            W_BODY,
            p.text_tertiary,
        );
        out.text_right("现在", plot.right - 40.0, plot.bottom + 6.0, 40.0, 18.0, 9.0, W_BODY, p.text_tertiary);

        // crosshair
        let mouse_in = self.mouse.0 >= plot.left
            && self.mouse.0 <= plot.right
            && self.mouse.1 >= plot.top
            && self.mouse.1 <= plot.bottom;
        if mouse_in {
            let target = first as f32 + ((self.mouse.0 - plot.left) / plot.width()) * span;
            let mut best = 0usize;
            let mut best_d = f32::MAX;
            for (i, s) in samples.iter().enumerate() {
                let d = (s.at_ms as f32 - target).abs();
                if d < best_d {
                    best_d = d;
                    best = i;
                }
            }
            let s = samples[best];
            let x = x_of(s.at_ms);
            out.line(x, plot.top, x, plot.bottom, 1.0, p.text_tertiary.with_alpha(0.7));
            if let Some(t) = s.cpu_c {
                out.fill_circle(x, y_of(t), 3.5, self.theme.mode_color(ThermalMode::Balanced));
            }
            if let Some(t) = s.gpu_c {
                out.fill_circle(x, y_of(t), 3.5, p.gmode);
            }
            let tooltip = r(
                (x + 12.0).min(plot.right - 150.0),
                plot.top + 8.0,
                142.0,
                54.0,
            );
            out.fill_rr(tooltip, 8.0, p.card_alt);
            out.stroke_rr(tooltip, 8.0, 1.0, p.stroke);
            out.text_left(
                &format!("CPU {}° · GPU {}°", fmt_temp(s.cpu_c.map(i32::from)), fmt_temp(s.gpu_c.map(i32::from))),
                tooltip.left + 10.0,
                tooltip.top + 4.0,
                tooltip.width() - 16.0,
                20.0,
                10.5,
                W_MEDIUM,
                p.text,
            );
            out.text_left(
                &format!("{}", s.mode.display_name()),
                tooltip.left + 10.0,
                tooltip.top + 26.0,
                tooltip.width() - 16.0,
                20.0,
                10.0,
                W_BODY,
                p.text_tertiary,
            );
        }
        // summary
        let cpu_values: Vec<f32> = samples.iter().filter_map(|s| s.cpu_c.map(|v| v as f32)).collect();
        let gpu_values: Vec<f32> = samples.iter().filter_map(|s| s.gpu_c.map(|v| v as f32)).collect();
        let (cmin, cavg, cmax) = summarize(&cpu_values);
        let (gmin, gavg, gmax) = summarize(&gpu_values);
        out.text_left(
            &format!("CPU {cmin}° · 均 {cavg}° · {cmax}°     GPU {gmin}° · 均 {gavg}° · {gmax}°"),
            card.left + 20.0,
            card.bottom - 30.0,
            card.width() - 40.0,
            20.0,
            10.5,
            W_BODY,
            p.text_secondary,
        );
    }

    // ------------------------------------------------------------------
    // Settings
    // ------------------------------------------------------------------
    pub(crate) fn render_settings(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        let col_w = (rect.width() - GAP) * 0.5;
        let left_x = rect.left;
        let right_x = rect.left + col_w + GAP;
        let top = rect.top - self.scroll;
        let mut y_left = top;
        let mut y_right = top;
        // clip
        out.push_clip(rect);

        // 热控
        let h = 190.0;
        let card = r(left_x, y_left, col_w, h);
        self.card(out, card);
        self.card_title(out, card, "热控");
        self.slider(out, r(card.left + 18.0, card.top + 50.0, card.width() - 36.0, 40.0), SliderField::CpuSpeed, self.settings.cpu_fan_speed, "CPU 固定占空比", " / 255");
        self.slider(out, r(card.left + 18.0, card.top + 104.0, card.width() - 36.0, 40.0), SliderField::GpuSpeed, self.settings.gpu_fan_speed, "GPU 固定占空比", " / 255");
        out.text_left(
            "仅在自定义模式且曲线未启用时生效。",
            card.left + 18.0,
            card.bottom - 30.0,
            card.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        y_left += h + GAP;

        // 失效保护
        let h = 380.0;
        let card = r(left_x, y_left, col_w, h);
        self.card(out, card);
        self.card_title(out, card, "失效保护");
        out.text_left("启用", card.left + 18.0, card.top + 54.0, 80.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        self.toggle(out, r(card.right - 58.0, card.top + 52.0, 40.0, 24.0), self.settings.fail_safe_enabled, Action::SetFailSafeEnabled(!self.settings.fail_safe_enabled));
        self.slider(out, r(card.left + 18.0, card.top + 86.0, card.width() - 36.0, 40.0), SliderField::CpuThreshold, self.settings.cpu_threshold_c, "CPU 温度阈值", " ℃");
        self.slider(out, r(card.left + 18.0, card.top + 140.0, card.width() - 36.0, 40.0), SliderField::GpuThreshold, self.settings.gpu_threshold_c, "GPU 温度阈值", " ℃");
        self.slider(out, r(card.left + 18.0, card.top + 194.0, card.width() - 36.0, 40.0), SliderField::TriggerDelay, self.settings.trigger_delay_seconds, "持续触发延迟", " s");
        self.slider(out, r(card.left + 18.0, card.top + 248.0, card.width() - 36.0, 40.0), SliderField::ResetDelay, self.settings.reset_delay_seconds, "复位延迟", " s");
        out.text_left("传感器连续失败也触发", card.left + 18.0, card.top + 306.0, card.width() - 80.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        self.toggle(out, r(card.right - 58.0, card.top + 304.0, 40.0, 24.0), self.settings.trip_on_sensor_failure, Action::SetTripOnSensorFailure(!self.settings.trip_on_sensor_failure));
        out.text_left(
            "命中后强制 G 模式,降温后恢复触发前模式。",
            card.left + 18.0,
            card.bottom - 34.0,
            card.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        y_left += h + GAP;

        // 外观
        let h = 168.0;
        let card = r(right_x, y_right, col_w, h);
        self.card(out, card);
        self.card_title(out, card, "外观");
        out.text_left("主题", card.left + 18.0, card.top + 52.0, 70.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        let themes = [
            (ThemePreference::System, "跟随系统"),
            (ThemePreference::Light, "浅色"),
            (ThemePreference::Dark, "深色"),
        ];
        let mut tx = card.left + 78.0;
        for (pref, label) in themes {
            let chip = r(tx, card.top + 50.0, 78.0, 26.0);
            self.chip(out, chip, label, self.theme_pref == pref, Action::SetTheme(pref));
            tx += 84.0;
        }
        out.text_left("动态效果", card.left + 18.0, card.top + 98.0, 90.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        self.toggle(out, r(card.right - 58.0, card.top + 96.0, 40.0, 24.0), self.settings.motion_enabled, Action::SetMotion(!self.settings.motion_enabled));
        out.text_left(
            "无边框圆角窗口 · 按需重绘 · 不使用模糊位图",
            card.left + 18.0,
            card.bottom - 34.0,
            card.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        y_right += h + GAP;

        // 采样与存储
        let h = 210.0;
        let card = r(right_x, y_right, col_w, h);
        self.card(out, card);
        self.card_title(out, card, "采样与存储");
        self.slider(out, r(card.left + 18.0, card.top + 50.0, card.width() - 36.0, 40.0), SliderField::SamplePeriod, self.settings.sample_period_ms, "采样周期", " ms");
        out.text_left("隐藏到托盘后自动放宽到 3 s,降低 WMI 调用。", card.left + 18.0, card.top + 98.0, card.width() - 36.0, 18.0, 10.0, W_BODY, p.text_tertiary);
        let bw = (card.width() - 54.0) / 3.0;
        self.button(out, r(card.left + 18.0, card.bottom - 52.0, bw, 30.0), "导出配置", false, Action::ExportSettings);
        self.button(out, r(card.left + 18.0 + bw + 9.0, card.bottom - 52.0, bw, 30.0), "导入配置", false, Action::ImportSettings);
        self.button(out, r(card.left + 18.0 + (bw + 9.0) * 2.0, card.bottom - 52.0, bw, 30.0), "数据目录", false, Action::OpenDataDir);
        y_right += h + GAP;

        // 系统集成
        let h = 250.0;
        let card = r(right_x, y_right, col_w, h);
        self.card(out, card);
        self.card_title(out, card, "系统集成");
        out.text_left("开机自启", card.left + 18.0, card.top + 52.0, 90.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        self.toggle(out, r(card.right - 58.0, card.top + 50.0, 40.0, 24.0), self.diag.autostart, Action::ToggleAutostart(!self.diag.autostart));
        out.text_left("全局热键", card.left + 18.0, card.top + 92.0, 90.0, 24.0, FS_CAPTION, W_BODY, p.text_secondary);
        out.text_right(
            if self.recording_hotkey { "按下新热键…" } else { &self.diag.hotkey_label },
            card.left + 70.0,
            card.top + 92.0,
            card.width() - 190.0,
            24.0,
            11.0,
            W_MEDIUM,
            if self.recording_hotkey { p.warn } else { p.text },
        );
        self.button(out, r(card.right - 108.0, card.top + 90.0, 90.0, 26.0), if self.recording_hotkey { "取消" } else { "修改" }, false, Action::RecordHotkey);
        out.text_left(
            &format!("管理员权限:{}", if self.diag.admin { "是" } else { "否" }),
            card.left + 18.0,
            card.top + 132.0,
            card.width() - 36.0,
            20.0,
            FS_CAPTION,
            W_BODY,
            if self.diag.admin { p.ok } else { p.warn },
        );
        self.button(out, r(card.left + 18.0, card.bottom - 52.0, 132.0, 30.0), "以管理员重启", false, Action::RestartAsAdmin);
        out.text_left(
            &format!("版本 {}", self.diag.version),
            card.left + 162.0,
            card.bottom - 52.0,
            card.width() - 180.0,
            30.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        out.text_left(
            &format!("数据:{}\n日志:{}", self.diag.data_dir, self.diag.log_dir),
            card.left + 18.0,
            card.top + 158.0,
            card.width() - 36.0,
            38.0,
            9.5,
            W_BODY,
            p.text_tertiary,
        );
        y_right += h + GAP;

        out.pop_clip();
        // Content height must NOT include the current scroll offset: deriving the limit from y_left/y_right (which start at `top = rect.top - scroll`) made scroll_max shrink as you scrolled; scrolling past the bottom then bounced back and forth (jitter).
        self.scroll_max = (y_left.max(y_right) - top - rect.height()).max(0.0);
        if self.scroll > self.scroll_max { self.scroll = self.scroll_max; }
    }

    // ------------------------------------------------------------------
    // Diagnostics
    // ------------------------------------------------------------------
    pub(crate) fn render_diagnostics(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        out.push_clip(rect);
        let top = rect.top - self.scroll;
        let full_w = rect.width();
        let Some(report) = self.diag_report.clone() else {
            let card = r(rect.left, top, full_w, 136.0);
            self.card(out, card);
            self.card_title(out, card, "诊断");
            out.text_left(
                "正在收集只读遥测…",
                card.left + 18.0,
                card.top + 52.0,
                card.width() - 36.0,
                24.0,
                12.0,
                W_BODY,
                p.text_secondary,
            );
            out.pop_clip();
            self.scroll_max = 0.0;
            return;
        };

        // ---- conclusion + metadata -------------------------------------
        let mut y = top;
        let card = r(rect.left, y, full_w, 112.0);
        self.card(out, card);
        let vcolor = match report.verdict {
            DiagVerdict::Ok => p.ok,
            DiagVerdict::Warning => p.warn,
            DiagVerdict::Critical => p.danger,
        };
        out.fill_circle(card.left + 30.0, card.top + 31.0, 6.5, vcolor);
        out.text_left(
            report.verdict.label(),
            card.left + 46.0,
            card.top + 14.0,
            92.0,
            36.0,
            24.0,
            W_SEMI,
            vcolor,
        );
        out.text_left(
            &report.summary,
            card.left + 152.0,
            card.top + 21.0,
            card.width() - 152.0 - 238.0,
            24.0,
            12.0,
            W_MEDIUM,
            p.text,
        );
        let export = r(card.right - 18.0 - 96.0, card.top + 16.0, 96.0, 30.0);
        self.button(out, export, "导出报告", true, Action::ExportDiagnostics);
        let rerun = r(export.left - 8.0 - 108.0, card.top + 16.0, 108.0, 30.0);
        self.button(out, rerun, "重新运行诊断", false, Action::RunDiagnostics);
        let median = if report.metrics.median_interval_ms > 0 {
            report.metrics.median_interval_ms.to_string()
        } else {
            "—".to_string()
        };
        out.text_left(
            &format!(
                "只读 · 窗口 {} · {} 个样本 · 配置周期 {} ms（中位 {} ms）· 计算耗时 {} ms · 生成于 {}",
                report.window.label(),
                report.metrics.sample_count,
                report.sample_period_ms,
                median,
                report.eval_ms,
                report.generated_at
            ),
            card.left + 18.0,
            card.top + 76.0,
            card.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        out.text_left(
            &format!(
                "{} · {} · 管理员 {} · 后端 {}{} · 当前 {} · 失效保护 {}",
                report.device_name,
                report.bios,
                if report.admin { "是" } else { "否" },
                report.backend,
                if report.simulated { "（模拟）" } else { "" },
                report.mode.display_name(),
                report.fail_safe.label()
            ),
            card.left + 18.0,
            card.top + 93.0,
            card.width() - 36.0,
            18.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        y = card.bottom + 12.0;

        // ---- telemetry snapshot cards ----------------------------------
        let gap = 12.0;
        let cw = (full_w - gap * 3.0) / 4.0;
        let ch = 96.0;
        let m = &report.metrics;
        let snap = &report.snapshot;
        let cards = [
            r(rect.left, y, cw, ch),
            r(rect.left + (cw + gap), y, cw, ch),
            r(rect.left + (cw + gap) * 2.0, y, cw, ch),
            r(rect.left + (cw + gap) * 3.0, y, cw, ch),
        ];
        for c in &cards {
            self.card(out, *c);
        }
        let peak_lbl = |peak: Option<i32>, avg: Option<i32>, danger: i32| match (peak, avg) {
            (Some(a), Some(b)) => format!("峰值 {a}℃ · 均 {b}℃ · 危险 {danger}℃"),
            (Some(a), None) => format!("峰值 {a}℃ · 危险 {danger}℃"),
            _ => "N/A（无读数）".to_string(),
        };
        out.text_left("CPU 封装温度", cards[0].left + 14.0, cards[0].top + 12.0, cw - 28.0, 18.0, 10.5, W_BODY, p.text_tertiary);
        if let Some(t) = snap.cpu_c {
            out.number(&t.to_string(), cards[0].left + 14.0, cards[0].top + 28.0, 92.0, 38.0, 28.0, p.text, 0);
            out.text_left("°C", cards[0].left + 92.0, cards[0].top + 42.0, 34.0, 22.0, 11.0, W_MEDIUM, p.text_secondary);
        } else {
            out.number("N/A", cards[0].left + 14.0, cards[0].top + 28.0, 150.0, 38.0, 24.0, p.text_secondary, 0);
        }
        out.text_left(&peak_lbl(m.cpu_max, m.cpu_avg, CPU_DANGER_C), cards[0].left + 14.0, cards[0].top + 72.0, cw - 28.0, 18.0, 9.5, W_BODY, p.text_tertiary);

        out.text_left("GPU 温度", cards[1].left + 14.0, cards[1].top + 12.0, cw - 28.0, 18.0, 10.5, W_BODY, p.text_tertiary);
        if let Some(t) = snap.gpu_c {
            out.number(&t.to_string(), cards[1].left + 14.0, cards[1].top + 28.0, 92.0, 38.0, 28.0, p.text, 0);
            out.text_left("°C", cards[1].left + 92.0, cards[1].top + 42.0, 34.0, 22.0, 11.0, W_MEDIUM, p.text_secondary);
        } else {
            out.number("N/A", cards[1].left + 14.0, cards[1].top + 28.0, 150.0, 38.0, 24.0, p.text_secondary, 0);
        }
        out.text_left(&peak_lbl(m.gpu_max, m.gpu_avg, GPU_DANGER_C), cards[1].left + 14.0, cards[1].top + 72.0, cw - 28.0, 18.0, 9.5, W_BODY, p.text_tertiary);

        let rpm_txt = |v: Option<u32>| v.map(|x| thousands(x)).unwrap_or_else(|| "N/A".into());
        out.text_left("风扇实测转速 RPM · CPU / GPU", cards[2].left + 14.0, cards[2].top + 12.0, cw - 28.0, 18.0, 10.5, W_BODY, p.text_tertiary);
        out.number(&format!("{} / {}", rpm_txt(snap.cpu_rpm), rpm_txt(snap.gpu_rpm)), cards[2].left + 14.0, cards[2].top + 32.0, cw - 28.0, 34.0, 21.0, p.text, 0);
        out.text_left(&format!("均 {} / {} · 缺失 {} / {}", rpm_txt(m.cpu_rpm_avg), rpm_txt(m.gpu_rpm_avg), m.cpu_rpm_missing, m.gpu_rpm_missing), cards[2].left + 14.0, cards[2].top + 72.0, cw - 28.0, 18.0, 9.5, W_BODY, p.text_tertiary);

        out.text_left("PWM 占空比（CPU / GPU）", cards[3].left + 14.0, cards[3].top + 12.0, cw - 28.0, 18.0, 10.5, W_BODY, p.text_tertiary);
        if report.mode == ThermalMode::Custom {
            let duty = |v: Option<u32>| {
                v.map(|x| format!("{}%", (x.min(255) * 100 + 127) / 255))
                    .unwrap_or_else(|| "N/A".into())
            };
            out.number(&format!("{} / {}", duty(snap.cpu_fan_speed), duty(snap.gpu_fan_speed)), cards[3].left + 14.0, cards[3].top + 32.0, cw - 28.0, 34.0, 21.0, p.text, 0);
            out.text_left("软件写入值 · 反馈占空比 N/A", cards[3].left + 14.0, cards[3].top + 72.0, cw - 28.0, 18.0, 9.0, W_BODY, p.text_tertiary);
        } else {
            out.text_left("固件控制", cards[3].left + 14.0, cards[3].top + 32.0, cw - 28.0, 34.0, 20.0, W_SEMI, p.text);
            out.text_left("软件未下发 · 反馈占空比 N/A", cards[3].left + 14.0, cards[3].top + 72.0, cw - 28.0, 18.0, 9.0, W_BODY, p.text_tertiary);
        }
        y += ch + 12.0;

        // ---- telemetry chart -------------------------------------------
        let chart_h = 300.0;
        let chart = r(rect.left, y, full_w, chart_h);
        self.card(out, chart);
        self.card_title(out, chart, "遥测曲线（温度 + 实测转速）");
        let mut wx = chart.right - 18.0 - (3.0 * 58.0 + 2.0 * 5.0);
        for w in DiagWindow::ALL {
            let chip = r(wx, chart.top + 12.0, 58.0, 24.0);
            self.chip(out, chip, w.label(), self.diag_window == w, Action::SetDiagWindow(w));
            wx += 63.0;
        }
        let cpu_temp_color = self.theme.mode_color(ThermalMode::Balanced);
        let gpu_temp_color = p.gmode;
        let cpu_rpm_color = p.ok;
        let gpu_rpm_color = p.custom;
        let legend = [
            ("CPU 温度", cpu_temp_color),
            ("GPU 温度", gpu_temp_color),
            ("CPU 转速", cpu_rpm_color),
            ("GPU 转速", gpu_rpm_color),
        ];
        let mut lx = chart.left + 18.0;
        for (label, color) in legend {
            out.line(lx, chart.top + 52.0, lx + 12.0, chart.top + 52.0, 2.0, color);
            out.text_left(label, lx + 16.0, chart.top + 42.0, 68.0, 18.0, 9.5, W_BODY, p.text_secondary);
            lx += 86.0;
        }
        out.text_right(
            "竖虚线 = 事件（详见下方事件日志）",
            chart.left + chart.width() * 0.45,
            chart.top + 42.0,
            chart.width() * 0.55 - 18.0,
            18.0,
            9.0,
            W_BODY,
            p.text_tertiary,
        );
        let plot = r(chart.left + 50.0, chart.top + 68.0, chart.width() - 50.0 - 56.0, chart.height() - 68.0 - 32.0);
        out.fill_rr(plot, 8.0, p.card_alt);
        let samples = &report.telemetry;
        if samples.len() < 2 {
            out.text_center(
                "窗口内采样点不足（至少需要 2 个样本）。",
                plot.left,
                plot.top,
                plot.width(),
                plot.height(),
                11.5,
                W_BODY,
                p.text_tertiary,
            );
        } else {
            let first = samples[0].at_ms;
            let last = samples[samples.len() - 1].at_ms;
            let span = last.saturating_sub(first).max(1) as f32;
            let x_of = |t: u64| plot.left + (t.saturating_sub(first) as f32 / span) * plot.width();
            let y_temp = |t: f32| plot.bottom - ((t.clamp(20.0, 100.0) - 20.0) / 80.0) * plot.height();
            let rpm_peak = m.cpu_rpm_max.unwrap_or(0).max(m.gpu_rpm_max.unwrap_or(0));
            let rpm_top = (((rpm_peak.max(1000) as f32) / 500.0).ceil() * 500.0).max(1000.0);
            let y_rpm = |v: f32| plot.bottom - (v / rpm_top).clamp(0.0, 1.0) * plot.height();
            for t in [40, 60, 80, 100] {
                let gy = y_temp(t as f32);
                out.line(plot.left + 6.0, gy, plot.right - 6.0, gy, 1.0, p.divider);
                out.text_right(&format!("{t}°"), plot.left - 40.0, gy - 9.0, 34.0, 18.0, 9.0, W_BODY, p.text_tertiary);
            }
            for frac in [0.0f32, 0.5, 1.0] {
                let gy = plot.bottom - frac * plot.height();
                out.text_left(&format!("{}", (rpm_top * frac) as i32), plot.right + 6.0, gy - 9.0, 48.0, 18.0, 9.0, W_BODY, p.text_tertiary);
            }
            out.text_left(&format!("-{}", fmt_mmss(last.saturating_sub(first))), plot.left, plot.bottom + 5.0, 60.0, 18.0, 9.0, W_BODY, p.text_tertiary);
            out.text_center(&format!("-{}", fmt_mmss(last.saturating_sub(first) / 2)), plot.left + plot.width() * 0.5 - 30.0, plot.bottom + 5.0, 60.0, 18.0, 9.0, W_BODY, p.text_tertiary);
            out.text_right("现在", plot.right - 40.0, plot.bottom + 5.0, 40.0, 18.0, 9.0, W_BODY, p.text_tertiary);
            for e in &report.events {
                if e.at_ms < first || e.at_ms > last {
                    continue;
                }
                if e.severity == EventSeverity::Info && e.kind != "mode" {
                    continue;
                }
                let ex = x_of(e.at_ms);
                let ec = match e.severity {
                    EventSeverity::Critical => p.danger,
                    EventSeverity::Warn => p.warn,
                    EventSeverity::Info => p.text_tertiary,
                };
                out.dashed_line(ex, plot.top + 2.0, ex, plot.bottom - 2.0, 1.0, ec.with_alpha(0.45));
                out.fill_circle(ex, plot.top + 5.0, 2.5, ec);
            }
            draw_diag_series(out, samples, &x_of, &y_rpm, |s| s.cpu_rpm.map(|v| v as f32), cpu_rpm_color, 1.4);
            draw_diag_series(out, samples, &x_of, &y_rpm, |s| s.gpu_rpm.map(|v| v as f32), gpu_rpm_color, 1.4);
            draw_diag_series(out, samples, &x_of, &y_temp, |s| s.cpu_c.map(|v| v as i32 as f32), cpu_temp_color, 2.2);
            draw_diag_series(out, samples, &x_of, &y_temp, |s| s.gpu_c.map(|v| v as i32 as f32), gpu_temp_color, 2.0);
            let inside = self.mouse.0 >= plot.left
                && self.mouse.0 <= plot.right
                && self.mouse.1 >= plot.top
                && self.mouse.1 <= plot.bottom;
            if inside {
                let target = first as f32 + ((self.mouse.0 - plot.left) / plot.width()) * span;
                let mut best = 0usize;
                let mut best_d = f32::MAX;
                for (i, s) in samples.iter().enumerate() {
                    let d = (s.at_ms as f32 - target).abs();
                    if d < best_d {
                        best_d = d;
                        best = i;
                    }
                }
                let s = samples[best];
                let hx = x_of(s.at_ms);
                out.line(hx, plot.top, hx, plot.bottom, 1.0, p.text_tertiary.with_alpha(0.7));
                if let Some(t) = s.cpu_c {
                    out.fill_circle(hx, y_temp(t as i32 as f32), 3.2, cpu_temp_color);
                }
                if let Some(t) = s.gpu_c {
                    out.fill_circle(hx, y_temp(t as i32 as f32), 3.2, gpu_temp_color);
                }
                if let Some(v) = s.cpu_rpm {
                    out.fill_circle(hx, y_rpm(v as f32), 3.2, cpu_rpm_color);
                }
                if let Some(v) = s.gpu_rpm {
                    out.fill_circle(hx, y_rpm(v as f32), 3.2, gpu_rpm_color);
                }
                let tw = 168.0;
                let tip = r((hx + 10.0).min(plot.right - tw), plot.top + 6.0, tw, 74.0);
                out.fill_rr(tip, 8.0, p.card);
                out.stroke_rr(tip, 8.0, 1.0, p.stroke);
                let off = s.at_ms as i64 - last as i64;
                out.text_left(
                    &format!("{} · {}", fmt_offset(off), s.mode.display_name()),
                    tip.left + 9.0,
                    tip.top + 5.0,
                    tw - 16.0,
                    18.0,
                    9.5,
                    W_MEDIUM,
                    p.text,
                );
                out.text_left(
                    &format!(
                        "CPU {}℃ · {} RPM",
                        fmt_temp(s.cpu_c.map(i32::from)),
                        rpm_txt(s.cpu_rpm.map(|v| v as u32))
                    ),
                    tip.left + 9.0,
                    tip.top + 24.0,
                    tw - 16.0,
                    18.0,
                    9.5,
                    W_BODY,
                    p.text_secondary,
                );
                out.text_left(
                    &format!(
                        "GPU {}℃ · {} RPM",
                        fmt_temp(s.gpu_c.map(i32::from)),
                        rpm_txt(s.gpu_rpm.map(|v| v as u32))
                    ),
                    tip.left + 9.0,
                    tip.top + 42.0,
                    tw - 16.0,
                    18.0,
                    9.5,
                    W_BODY,
                    p.text_secondary,
                );
            }
        }
        y = chart.bottom + 12.0;

        // ---- itemised self-checks --------------------------------------
        let row_h = 62.0;
        let checks = &report.checks;
        let checks_h = 46.0 + checks.len() as f32 * row_h + 10.0;
        let cc = r(rect.left, y, full_w, checks_h);
        self.card(out, cc);
        self.card_title(out, cc, "分项自检");
        out.text_right(
            &format!(
                "{} 通过 · {} 警告 · {} 异常 · {} 不适用",
                report.pass_count(),
                report.warn_count(),
                report.fail_count(),
                report.na_count()
            ),
            cc.right - 250.0,
            cc.top + 13.0,
            232.0,
            22.0,
            10.5,
            W_BODY,
            p.text_tertiary,
        );
        for (i, c) in checks.iter().enumerate() {
            let ry = cc.top + 46.0 + i as f32 * row_h;
            let col = diag_status_color(&self.theme, c.status);
            let pill = r(cc.left + 18.0, ry, 62.0, 22.0);
            if c.status == CheckStatus::NotApplicable {
                out.fill_rr(pill, 6.0, p.card_alt);
                out.stroke_rr(pill, 6.0, 1.0, p.stroke);
            } else {
                out.fill_rr(pill, 6.0, col.with_alpha(0.14));
                out.stroke_rr(pill, 6.0, 1.0, col.with_alpha(0.4));
            }
            out.text(c.status.label(), pill, 10.0, W_SEMI, col, 2, false);
            out.text_left(
                c.title,
                pill.right + 12.0,
                ry - 2.0,
                cc.width() - 110.0,
                24.0,
                12.0,
                W_SEMI,
                if c.status == CheckStatus::NotApplicable { p.text_secondary } else { p.text },
            );
            out.text_left(
                &c.measured,
                pill.right + 12.0,
                ry + 20.0,
                cc.width() - 110.0,
                18.0,
                10.5,
                W_BODY,
                p.text_secondary,
            );
            out.text_left(
                &format!("判据：{}", c.criterion),
                pill.right + 12.0,
                ry + 37.0,
                cc.width() - 110.0,
                18.0,
                9.5,
                W_BODY,
                p.text_tertiary,
            );
            if i + 1 < checks.len() {
                out.line(cc.left + 18.0, ry + row_h - 4.0, cc.right - 18.0, ry + row_h - 4.0, 1.0, p.divider);
            }
        }
        y = cc.bottom + 12.0;

        // ---- baseline + trend ------------------------------------------
        let base_h = 224.0;
        let bc = r(rect.left, y, full_w, base_h);
        self.card(out, bc);
        self.card_title(out, bc, "基线与诊断趋势");
        let base_label = if report.baseline.is_some() { "更新基线" } else { "设为基线" };
        let bbtn = r(bc.right - 18.0 - 86.0, bc.top + 11.0, 86.0, 26.0);
        self.button(out, bbtn, base_label, false, Action::SetDiagBaseline);
        let left_w = (bc.width() - 36.0) * 0.56;
        let lx = bc.left + 18.0;
        let rx = lx + left_w + 18.0;
        let right_w = bc.right - 18.0 - rx;
        match &report.baseline {
            None => {
                out.text_left("尚未建立基线", lx, bc.top + 48.0, left_w, 20.0, 11.5, W_SEMI, p.text_secondary);
                out.text_left(
                    "诊断页首次积累 ≥30 个样本后会自动建立基线；也可以点右上角「设为基线」立即固定当前窗口的均值/峰值。",
                    lx,
                    bc.top + 72.0,
                    left_w,
                    40.0,
                    10.0,
                    W_BODY,
                    p.text_tertiary,
                );
                out.text_left(
                    "基线文件和趋势记录保存在数据目录的 diagnostics-baseline.json。",
                    lx,
                    bc.top + 116.0,
                    left_w,
                    18.0,
                    9.5,
                    W_BODY,
                    p.text_tertiary,
                );
            }
            Some(cmp) => {
                let line = format!(
                    "基线建立于 {} · {} · 窗口 {} 分钟 · 采样 {} ms",
                    cmp.created_at,
                    cmp.mode.display_name(),
                    cmp.window_ms / 60_000,
                    cmp.sample_period_ms
                );
                out.text_left(&clip_text(&line, 62), lx, bc.top + 44.0, left_w, 18.0, 9.5, W_BODY, p.text_secondary);
                let ctx_line = if cmp.comparable {
                    "上下文一致，可直接比较".to_string()
                } else {
                    format!("上下文不一致（{}），仅供参考", cmp.mismatch)
                };
                out.text_left(
                    &clip_text(&ctx_line, 46),
                    lx,
                    bc.top + 62.0,
                    left_w,
                    18.0,
                    9.5,
                    W_BODY,
                    if cmp.comparable { p.text_tertiary } else { p.warn },
                );
                let rows = [
                    ("CPU 均温", cmp.metrics.cpu_avg.map(|v| format!("{v}℃")), report.metrics.cpu_avg.map(|v| format!("{v}℃")), cmp.cpu_avg_pct),
                    ("GPU 均温", cmp.metrics.gpu_avg.map(|v| format!("{v}℃")), report.metrics.gpu_avg.map(|v| format!("{v}℃")), cmp.gpu_avg_pct),
                    ("CPU 峰值", cmp.metrics.cpu_peak.map(|v| format!("{v}℃")), report.metrics.cpu_max.map(|v| format!("{v}℃")), cmp.cpu_peak_pct),
                    ("GPU 峰值", cmp.metrics.gpu_peak.map(|v| format!("{v}℃")), report.metrics.gpu_max.map(|v| format!("{v}℃")), cmp.gpu_peak_pct),
                    ("CPU 均转速", cmp.metrics.cpu_rpm_avg.map(|v| format!("{v} RPM")), report.metrics.cpu_rpm_avg.map(|v| format!("{v} RPM")), cmp.cpu_rpm_pct),
                    ("GPU 均转速", cmp.metrics.gpu_rpm_avg.map(|v| format!("{v} RPM")), report.metrics.gpu_rpm_avg.map(|v| format!("{v} RPM")), cmp.gpu_rpm_pct),
                ];
                let cell_w = left_w / 2.0;
                for (i, (label, base_v, cur_v, d)) in rows.iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let cx = lx + col as f32 * cell_w;
                    let cy = bc.top + 88.0 + row as f32 * 38.0;
                    out.text_left(label, cx, cy, cell_w - 8.0, 18.0, 9.5, W_BODY, p.text_tertiary);
                    let val_txt = format!(
                        "{} → {}",
                        base_v.clone().unwrap_or_else(|| "N/A".into()),
                        cur_v.clone().unwrap_or_else(|| "N/A".into())
                    );
                    out.text_left(&clip_text(&val_txt, 22), cx, cy + 15.0, cell_w - 58.0, 18.0, 10.0, W_BODY, p.text_secondary);
                    let (dtxt, dcol) = match d {
                        Some(v) => (
                            format!("{v:+.1}%"),
                            if v.abs() >= 10.0 { p.warn } else { p.text_secondary },
                        ),
                        None => ("N/A".to_string(), p.text_tertiary),
                    };
                    out.text_right(&dtxt, cx + cell_w - 56.0, cy + 15.0, 52.0, 18.0, 10.0, W_MEDIUM, dcol);
                }
            }
        }
        out.line(rx - 10.0, bc.top + 44.0, rx - 10.0, bc.bottom - 14.0, 1.0, p.divider);
        out.text_left(
            &format!("诊断趋势（最近 {} 条）", report.trend.len()),
            rx,
            bc.top + 44.0,
            right_w,
            18.0,
            10.0,
            W_SEMI,
            p.text_secondary,
        );
        if report.trend.is_empty() {
            out.text_left(
                "暂无记录：点「重新运行诊断」会追加一条带时间戳的趋势记录。",
                rx,
                bc.top + 70.0,
                right_w,
                34.0,
                9.5,
                W_BODY,
                p.text_tertiary,
            );
        } else {
            let total = report.trend.len();
            let show = total.min(5);
            let opt_i = |v: Option<i32>| v.map(|x| x.to_string()).unwrap_or_else(|| "–".into());
            let opt_u = |v: Option<u32>| v.map(|x| x.to_string()).unwrap_or_else(|| "–".into());
            for i in 0..show {
                let pt = &report.trend[total - show + i];
                let ty = bc.top + 68.0 + i as f32 * 26.0;
                let vc = match pt.verdict {
                    DiagVerdict::Ok => p.ok,
                    DiagVerdict::Warning => p.warn,
                    DiagVerdict::Critical => p.danger,
                };
                let when = pt.at.get(5..16).unwrap_or(&pt.at);
                out.text_left(when, rx, ty, 72.0, 18.0, 9.0, W_BODY, p.text_tertiary);
                out.text_left(pt.verdict.label(), rx + 74.0, ty, 30.0, 18.0, 9.0, W_SEMI, vc);
                let rtxt = format!(
                    "CPU {}/{}℃ · GPU {}/{}℃ · {}/{} RPM",
                    opt_i(pt.cpu_avg),
                    opt_i(pt.cpu_peak),
                    opt_i(pt.gpu_avg),
                    opt_i(pt.gpu_peak),
                    opt_u(pt.cpu_rpm_avg),
                    opt_u(pt.gpu_rpm_avg)
                );
                out.text_left(&clip_text(&rtxt, 42), rx + 108.0, ty, right_w - 108.0, 18.0, 9.0, W_BODY, p.text_secondary);
            }
            if total > show {
                out.text_left(
                    &format!("仅显示最近 {} 条 · 较早 {} 条见基线文件与导出报告", show, total - show),
                    rx,
                    bc.bottom - 28.0,
                    right_w,
                    18.0,
                    9.0,
                    W_BODY,
                    p.text_tertiary,
                );
            }
        }
        y = bc.bottom + 12.0;

        // ---- events + context ------------------------------------------
        let col_w = (full_w - GAP) * 0.5;
        let side_h = 272.0;
        let ev = r(rect.left, y, col_w, side_h);
        let ctx = r(rect.left + col_w + GAP, y, col_w, side_h);
        self.card(out, ev);
        self.card(out, ctx);
        self.card_title(out, ev, "事件日志");
        out.text_right(
            &format!("窗口内 {} 条", report.events.len()),
            ev.left + 110.0,
            ev.top + 13.0,
            ev.width() - 128.0,
            22.0,
            10.0,
            W_BODY,
            p.text_tertiary,
        );
        if report.events.is_empty() {
            out.text_left(
                "窗口内没有检测到事件。",
                ev.left + 18.0,
                ev.top + 54.0,
                ev.width() - 36.0,
                20.0,
                10.5,
                W_BODY,
                p.text_tertiary,
            );
        } else {
            let total = report.events.len();
            let show = total.min(8);
            for i in 0..show {
                let e = &report.events[total - show + i];
                let ry = ev.top + 46.0 + i as f32 * 24.0;
                let color = match e.severity {
                    EventSeverity::Info => p.text_secondary,
                    EventSeverity::Warn => p.warn,
                    EventSeverity::Critical => p.danger,
                };
                out.fill_circle(ev.left + 22.0, ry + 10.0, 3.0, color);
                out.text_left(&fmt_offset(e.offset_ms), ev.left + 32.0, ry, 50.0, 20.0, 9.5, W_BODY, p.text_tertiary);
                out.text_left(
                    &clip_text(&e.detail, 34),
                    ev.left + 86.0,
                    ry,
                    ev.width() - 104.0,
                    20.0,
                    10.0,
                    W_BODY,
                    if e.severity == EventSeverity::Info { p.text_secondary } else { p.text },
                );
            }
            if total > show {
                out.text_left(
                    &format!("另有 {} 条较早事件未显示，导出报告包含全部。", total - show),
                    ev.left + 18.0,
                    ev.bottom - 26.0,
                    ev.width() - 36.0,
                    18.0,
                    9.5,
                    W_BODY,
                    p.text_tertiary,
                );
            }
        }

        self.card_title(out, ctx, "上下文与可比性");
        let fan_summary = if report.fans.is_empty() {
            "未发现风扇".to_string()
        } else {
            report
                .fans
                .iter()
                .map(|f| format!("fan{}({})", f.fan_id, f.role_label()))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let ctx_rows: [(&str, String); 11] = [
            ("机型", report.device_name.clone()),
            ("BIOS / EC", format!("{} / EC N/A", report.bios)),
            ("当前模式", report.mode.display_name().to_string()),
            ("生效曲线", report.curve_source.clone()),
            ("失效保护 / 通道", format!("{} / {}", report.fail_safe.label(), report.health.label())),
            ("GPU 温度源", report.gpu_source.clone().unwrap_or_else(|| "AWCC 回退".into())),
            ("管理员 / 后端", format!("{} / {}{}", if report.admin { "是" } else { "否" }, report.backend, if report.simulated { "（模拟）" } else { "" })),
            ("风扇拓扑", fan_summary),
            ("采样", format!("配置 {} ms · 中位 {} ms · {} 样本", report.sample_period_ms, if report.metrics.median_interval_ms > 0 { report.metrics.median_interval_ms.to_string() } else { "—".into() }, report.metrics.sample_count)),
            ("电源 / 环温", "N/A（未采集）".to_string()),
            ("基线", match &report.baseline { Some(cmp) => format!("已建立（{}）", cmp.created_at), None => "尚未建立".to_string() }),
        ];
        for (i, (label, value)) in ctx_rows.iter().enumerate() {
            let ry = ctx.top + 46.0 + i as f32 * 20.0;
            out.text_left(label, ctx.left + 18.0, ry, 94.0, 18.0, 9.5, W_BODY, p.text_tertiary);
            out.text_left(&clip_text(value, 40), ctx.left + 112.0, ry, ctx.width() - 130.0, 18.0, 9.5, W_BODY, p.text_secondary);
        }
        y = ev.bottom + 12.0;

        // ---- limitations -----------------------------------------------
        let foot_h = 34.0 + report.limitations.len() as f32 * 24.0 + 12.0;
        let foot = r(rect.left, y, full_w, foot_h);
        self.card(out, foot);
        out.text_left("数据局限与可比性", foot.left + 18.0, foot.top + 10.0, foot.width() - 36.0, 20.0, 11.0, W_SEMI, p.text_secondary);
        for (i, lim) in report.limitations.iter().enumerate() {
            let ly = foot.top + 34.0 + i as f32 * 24.0;
            out.fill_circle(foot.left + 22.0, ly + 9.0, 2.2, p.text_tertiary.with_alpha(0.8));
            out.text_left(lim, foot.left + 32.0, ly, foot.width() - 50.0, 20.0, 9.5, W_BODY, p.text_tertiary);
        }
        y = foot.bottom;

        out.pop_clip();
        // Same fix as the settings page: the limit is content height minus the viewport, independent of the current scroll.
        self.scroll_max = (y - top - rect.height()).max(0.0);
        if self.scroll > self.scroll_max { self.scroll = self.scroll_max; }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn summarize(values: &[f32]) -> (i32, i32, i32) {
    if values.is_empty() {
        return (0, 0, 0);
    }
    let mut min = f32::MAX;
    let mut max = f32::MIN;
    let mut sum = 0.0;
    for v in values {
        min = min.min(*v);
        max = max.max(*v);
        sum += *v;
    }
    (
        min.round() as i32,
        (sum / values.len() as f32).round() as i32,
        max.round() as i32,
    )
}

fn evaluate_draft(points: &[tccg15_core::settings::CurvePointSetting], temp: Option<i32>) -> Option<i32> {
    let temp = temp?;
    if points.len() < 2 {
        return None;
    }
    let curve_points: Vec<tccg15_core::curve::CurvePoint> = points
        .iter()
        .map(|p| tccg15_core::curve::CurvePoint::new(p.temp_c, p.speed))
        .collect();
    let curve = tccg15_core::curve::FanCurve::new("draft", &curve_points);
    let evaluator = tccg15_core::curve::CurveEvaluator::new(curve, 0);
    Some(evaluator.interpolate(temp))
}

fn curve_error(points: &[tccg15_core::settings::CurvePointSetting]) -> Option<String> {
    if points.len() < 2 {
        return Some("曲线至少需要 2 个节点。".to_string());
    }
    // Any node order is accepted. The editor keeps the user's order; the
    // curve builder sorts/de-duplicates for interpolation.
    None
}

/// Mouse-down area for the curve editor. The top inset is 16 px so a node at
/// 100% speed (centre on `plot.top`, circle/hit radius 20 px) can be grabbed
/// above the plot without overlapping the header controls at its bottom.
pub(crate) fn curve_hit_rect(plot: Rect) -> Rect {
    r(
        plot.left - 8.0,
        plot.top - 16.0,
        plot.width() + 16.0,
        plot.height() + 24.0,
    )
}

// ---------------------------------------------------------------------------
// Diagnostics helpers
// ---------------------------------------------------------------------------

fn diag_status_color(theme: &crate::theme::Theme, status: CheckStatus) -> Color {
    let p = theme.palette;
    match status {
        CheckStatus::Pass => p.ok,
        CheckStatus::Warn => p.warn,
        CheckStatus::Fail => p.danger,
        CheckStatus::NotApplicable => p.text_tertiary,
    }
}

fn fmt_mmss(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn fmt_offset(offset_ms: i64) -> String {
    if offset_ms >= 0 {
        "现在".to_string()
    } else {
        format!("-{}", fmt_mmss((-offset_ms) as u64))
    }
}

fn clip_text(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// Draw one telemetry series, splitting the polyline at missing values so a
/// gap is shown as a gap instead of being interpolated across.
#[allow(clippy::too_many_arguments)]
fn draw_diag_series<FX, FY, FG>(
    out: &mut Renderer,
    samples: &[HistorySample],
    x_of: &FX,
    y_of: &FY,
    get: FG,
    color: Color,
    width: f32,
) where
    FX: Fn(u64) -> f32,
    FY: Fn(f32) -> f32,
    FG: Fn(&HistorySample) -> Option<f32>,
{
    let mut seg: Vec<(f32, f32)> = Vec::new();
    for s in samples {
        match get(s) {
            Some(v) => seg.push((x_of(s.at_ms), y_of(v))),
            None => flush_diag_segment(out, &mut seg, color, width),
        }
    }
    flush_diag_segment(out, &mut seg, color, width);
}

fn flush_diag_segment(
    out: &mut Renderer,
    seg: &mut Vec<(f32, f32)>,
    color: Color,
    width: f32,
) {
    if seg.len() >= 2 {
        out.polyline(seg.as_slice(), width, color);
    } else if seg.len() == 1 {
        let (x, y) = seg[0];
        // A single valid sample between two gaps is still evidence.
        out.fill_circle(x, y, 2.0, color);
    }
    seg.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tccg15_core::settings::CurvePointSetting;

    fn p(temp_c: i32, speed: i32) -> CurvePointSetting {
        CurvePointSetting { temp_c, speed }
    }

    #[test]
    fn unordered_and_duplicate_curves_are_accepted_and_evaluated_sorted() {
        let unsorted = vec![p(70, 150), p(50, 80), p(90, 200)];
        assert!(curve_error(&unsorted).is_none());
        assert_eq!(evaluate_draft(&unsorted, Some(60)), Some(115));

        // Duplicate temperatures are legal in the draft; the engine keeps the
        // later duplicate after its temperature sort.
        let duplicated = vec![p(70, 100), p(70, 200), p(90, 240)];
        assert!(curve_error(&duplicated).is_none());
        assert_eq!(evaluate_draft(&duplicated, Some(80)), Some(220));
    }

    #[test]
    fn editor_hit_rect_includes_top_node_overhang() {
        let plot = r(100.0, 100.0, 400.0, 300.0);
        let hit = curve_hit_rect(plot);
        // A click 10 px above a node at 100% speed used to miss the plot hit.
        assert!(hit.contains(300.0, 90.0));
        assert!(hit.contains(300.0, 100.0));
        assert!(hit.contains(300.0, 407.0));
        assert!(!hit.contains(300.0, 83.0));
    }
}
