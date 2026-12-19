//! The five pages. All drawing is immediate mode; layout is deterministic.

use tccg15_core::model::{ChannelHealth, FanRole};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::ThemePreference;

use crate::render::{r, Rect, Renderer};
use crate::theme::{
    FS_CAPTION, FS_METRIC, W_BODY, W_MEDIUM, W_SEMI,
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
        self.scroll_max = (y_left.max(y_right) - rect.bottom).max(0.0);
    }

    // ------------------------------------------------------------------
    // Diagnostics
    // ------------------------------------------------------------------
    pub(crate) fn render_diagnostics(&mut self, out: &mut Renderer, rect: Rect) {
        let p = self.theme.palette;
        out.push_clip(rect);
        let top = rect.top - self.scroll;
        let col_w = (rect.width() - GAP) * 0.55;
        let right_x = rect.left + col_w + GAP;

        // Device card
        let card = r(rect.left, top, col_w, 250.0);
        self.card(out, card);
        self.card_title(out, card, "设备与通道");
        let rows = [
            ("设备", self.diag.device_name.clone()),
            ("BIOS", self.diag.bios.clone()),
            ("后端", self.diag.backend.clone()),
            ("GPU 温度源", self.diag.gpu_source.clone().unwrap_or_else(|| "AWCC".into())),
            ("通道", self.theme.health_text(self.snapshot.health).to_string()),
            ("USTT 平衡补丁", match self.diag.ustt { Some(true) => "可用(160)", Some(false) => "不可用(退回 151)", None => "未探测" }.to_string()),
            ("读取 / 写入 / 失败", format!("{} / {} / {}", self.diag.stats.reads, self.diag.stats.writes, self.diag.stats.failures)),
            ("已采样", format!("{} 次", self.diag.tick_count)),
        ];
        for (i, (label, value)) in rows.iter().enumerate() {
            let y = card.top + 48.0 + i as f32 * 24.0;
            out.text_left(label, card.left + 18.0, y, 130.0, 20.0, 10.5, W_BODY, p.text_tertiary);
            out.text_right(value, card.left + 130.0, y, card.width() - 148.0, 20.0, 10.5, W_MEDIUM, p.text);
        }
        if let Some(error) = &self.diag.channel_error {
            out.text_left(
                &format!("通道错误:{error}"),
                card.left + 18.0,
                card.bottom - 42.0,
                card.width() - 36.0,
                30.0,
                10.0,
                W_BODY,
                p.danger,
            );
        } else if let Some(error) = &self.diag.last_error {
            out.text_left(
                &format!("最后错误:{error}"),
                card.left + 18.0,
                card.bottom - 42.0,
                card.width() - 36.0,
                30.0,
                10.0,
                W_BODY,
                p.warn,
            );
        }

        // Fan table card
        let table = r(rect.left, card.bottom + GAP, col_w, 230.0);
        self.card(out, table);
        self.card_title(out, table, "风扇拓扑");
        out.text_left("#   fanId   角色    依据     传感器        RPM", table.left + 18.0, table.top + 46.0, table.width() - 36.0, 20.0, 9.5, W_MEDIUM, p.text_tertiary);
        if self.diag.fans.is_empty() {
            out.text_left(
                "未发现风扇(非 Dell 机型或非管理员)。",
                table.left + 18.0,
                table.top + 76.0,
                table.width() - 36.0,
                20.0,
                10.5,
                W_BODY,
                p.text_secondary,
            );
        } else {
            for (i, fan) in self.diag.fans.iter().enumerate() {
                let y = table.top + 72.0 + i as f32 * 26.0;
                let rpm = if fan.role == FanRole::Cpu { self.snapshot.cpu_rpm } else if fan.role == FanRole::Gpu { self.snapshot.gpu_rpm } else { None };
                out.text_left(
                    &format!(
                        "{}   {}(0x{:X})   {}   {}   [{}]   {}",
                        i + 1,
                        fan.fan_id,
                        fan.fan_id,
                        fan.role.name(),
                        fan.role_source.name(),
                        fan.sensor_ids.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", "),
                        fmt_rpm(rpm)
                    ),
                    table.left + 18.0,
                    y,
                    table.width() - 36.0,
                    22.0,
                    10.0,
                    W_BODY,
                    p.text_secondary,
                );
            }
        }
        self.button(out, r(table.left + 18.0, table.bottom - 48.0, 112.0, 30.0), "复制报告", true, Action::CopyReport);
        self.button(out, r(table.left + 140.0, table.bottom - 48.0, 90.0, 30.0), "刷新", false, Action::Refresh);

        // Right column: health explanation
        let right = r(right_x, top, rect.width() - col_w - GAP, rect.height() - 8.0);
        self.card(out, right);
        self.card_title(out, right, "架构说明");
        let notes = [
            "采样线程独占 COM;界面从不调用 WMI,驱动挂起也不会冻结窗口。",
            "快照通过 seqlock 发布,1 Hz 读取零分配。",
            "隐藏到托盘后采样放宽到 3 s;重新显示立即恢复。",
            "曲线、失效保护与模式写入都在硬件线程串行执行。",
            "风扇拓扑缓存使二次启动跳过 51 次扫描。",
            "所有渲染按需触发,静止时不产生帧。",
        ];
        for (i, note) in notes.iter().enumerate() {
            let y = right.top + 52.0 + i as f32 * 44.0;
            out.fill_circle(right.left + 22.0, y + 8.0, 3.0, self.theme.mode_color(self.snapshot.mode));
            out.text_left(
                note,
                right.left + 34.0,
                y,
                right.width() - 50.0,
                34.0,
                10.5,
                W_BODY,
                p.text_secondary,
            );
        }
        out.text_left(
            if self.diag.safe_mode { "安全模式:不会写硬件。" } else { "" },
            right.left + 18.0,
            right.bottom - 44.0,
            right.width() - 36.0,
            24.0,
            10.5,
            W_MEDIUM,
            p.warn,
        );
        out.pop_clip();
        self.scroll_max = 480.0_f32.max(0.0);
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
