//! `--shot`: deterministic offscreen screenshots for visual regression.

use std::path::Path;

use tccg15_core::diagnostics::{build_report, DiagBaseline, DiagInput, DiagTrendPoint};
use tccg15_core::history::HistorySample;
use tccg15_core::model::{
    AwccDeviceStats, ChannelHealth, FailSafeState, FanDescriptor, FanRole, FanRoleSource,
    ThermalSnapshot,
};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::{AppSettings, CurvePointSetting, ThemePreference};
use tccg15_ui::render::Renderer;
use tccg15_ui::theme::resolve;
use tccg15_ui::{Page, Ui};
use tccg15_win::gdiplus::Encoder;

use crate::cli::Cli;

pub fn render(cli: &Cli, path: &Path, settings: &AppSettings) -> Result<(), String> {
    if cli.shot_page.eq_ignore_ascii_case("tray") {
        let theme_pref = match cli.shot_theme.to_ascii_lowercase().as_str() {
            "light" => ThemePreference::Light,
            _ => ThemePreference::Dark,
        };
        let encoder = Encoder::new()?;
        return render_tray(path, theme_pref, settings, &encoder);
    }
    let page = match cli.shot_page.to_ascii_lowercase().as_str() {
        "curve" => Page::Curve,
        "history" => Page::History,
        "settings" => Page::Settings,
        "diagnostics" => Page::Diagnostics,
        _ => Page::Overview,
    };
    let theme_pref = match cli.shot_theme.to_ascii_lowercase().as_str() {
        "light" => ThemePreference::Light,
        "dark" => ThemePreference::Dark,
        _ => ThemePreference::Dark,
    };
    render_page(path, page, theme_pref, settings)
}

pub fn render_page(
    path: &Path,
    page: Page,
    theme_pref: ThemePreference,
    settings: &AppSettings,
) -> Result<(), String> {
    let encoder = Encoder::new()?;
    render_page_with(path, page, theme_pref, settings, &encoder)
}

pub fn render_page_with(
    path: &Path,
    page: Page,
    theme_pref: ThemePreference,
    settings: &AppSettings,
    encoder: &Encoder,
) -> Result<(), String> {
    trace("start");
    let mut ui = build_ui(page, theme_pref, settings);

    let width = 1440u32;
    let height = 900u32;
    let dpi = 144u32;
    let mut renderer = Renderer::new_offscreen(width * dpi / 96, height * dpi / 96, dpi)?;
    trace("renderer");
    renderer.begin_frame();
    trace("begin");
    ui.render(&mut renderer);
    trace("ui rendered");
    if !renderer.end_frame() {
        return Err("离屏渲染失败".to_string());
    }
    trace("end frame");
    let (w, h, rgba) = renderer
        .capture_rgba()
        .ok_or_else(|| "读取像素失败".to_string())?;
    trace("captured");
    let result = encoder
        .save(&path.to_string_lossy(), w, h, &rgba)
        .map_err(|e| format!("写入 PNG 失败:{e}"));
    trace("written");
    result
}

fn build_ui(page: Page, theme_pref: ThemePreference, settings: &AppSettings) -> Ui {
    let mut demo = settings.clone();
    demo.theme = theme_pref;
    demo.cpu_threshold_c = 95;
    demo.gpu_threshold_c = 85;
    demo.curve_enabled = true;
    demo.fan_placeholder();
    let mut ui = Ui::new(demo.clone(), false);
    ui.page = page;
    ui.theme_pref = theme_pref;
    ui.theme = resolve(theme_pref, false);
    ui.snapshot = demo_snapshot();
    if page == Page::Curve {
        // The curve screenshot documents the editable custom curve; other
        // pages keep the Balanced demo snapshot.
        ui.snapshot.mode = ThermalMode::Custom;
    }
    ui.diag = demo_diag();
    ui.settings = demo.clone();
    ui.history = demo_history(320);
    ui.range = tccg15_ui::HistoryRange::FiveMinutes;
    ui.status_left = "设备就绪 · 1 Hz · 已采样 300 次".to_string();
    ui.status_right = format!("{} · 失效保护:正常", ui.snapshot.mode.display_name());
    ui.curve_points = demo.cpu_curve.clone();
    ui.curve_role = FanRole::Cpu;
    ui.curve_enabled = true;
    // Demo diagnostics report so `--shot-page diagnostics` renders the real page.
    // A demo baseline + two trend points are attached so the screenshot shows
    // the populated baseline card; everything here is synthetic.
    let report = {
        let input = DiagInput {
            generated_at: "2026-12-19 15:00:00.000",
            app_version: env!("CARGO_PKG_VERSION"),
            eval_ms: 2,
            device_name: &ui.diag.device_name,
            bios: &ui.diag.bios,
            backend: &ui.diag.backend,
            gpu_source: ui.diag.gpu_source.as_deref(),
            admin: ui.diag.admin,
            simulated: ui.diag.simulated,
            safe_mode: ui.diag.safe_mode,
            hidden: false,
            sample_period_ms: ui.settings.sample_period_ms.max(1) as u64,
            stalled: ui.diag.stalled,
            channel_error: ui.diag.channel_error.as_deref(),
            stats: &ui.diag.stats,
            fans: &ui.diag.fans,
            settings: &ui.settings,
            snapshot: ui.snapshot,
            samples: &ui.history,
            window: ui.diag_window,
            baseline: None,
        };
        let plain = build_report(&input);
        let mut baseline = DiagBaseline::from_report(&plain, "2026-12-19 14:30:00.000");
        baseline.trend.push(DiagTrendPoint {
            at: "2026-12-19 14:35:00.000".to_string(),
            verdict: plain.verdict,
            cpu_avg: plain.metrics.cpu_avg.map(|v| v - 3),
            gpu_avg: plain.metrics.gpu_avg.map(|v| v - 2),
            cpu_peak: plain.metrics.cpu_max.map(|v| v - 3),
            gpu_peak: plain.metrics.gpu_max.map(|v| v - 2),
            cpu_rpm_avg: plain.metrics.cpu_rpm_avg.map(|v| v.saturating_sub(120)),
            gpu_rpm_avg: plain.metrics.gpu_rpm_avg.map(|v| v.saturating_sub(90)),
        });
        baseline.record_trend_point(&plain);
        build_report(&DiagInput {
            baseline: Some(&baseline),
            ..input
        })
    };
    ui.diag_report = Some(report);
    ui
}

pub fn render_tray(
    path: &Path,
    theme_pref: ThemePreference,
    settings: &AppSettings,
    encoder: &Encoder,
) -> Result<(), String> {
    let ui = build_ui(Page::Overview, theme_pref, settings);
    let width = crate::flyout::FLYOUT_W;
    let height = crate::flyout::FLYOUT_H;
    let dpi = 144u32;
    let mut renderer =
        Renderer::new_offscreen((width as u32) * dpi / 96, (height as u32) * dpi / 96, dpi)?;
    let mut flyout = crate::flyout::Flyout::new();
    renderer.begin_frame();
    flyout.paint(&mut renderer, &ui);
    if !renderer.end_frame() {
        return Err("托盘弹层渲染失败".to_string());
    }
    let (w, h, rgba) = renderer
        .capture_rgba()
        .ok_or_else(|| "读取像素失败".to_string())?;
    encoder
        .save(&path.to_string_lossy(), w, h, &rgba)
        .map_err(|e| format!("写入 PNG 失败:{e}"))
}

pub fn render_all(dir: &Path, settings: &AppSettings) -> Result<u32, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败:{e}"))?;
    let encoder = Encoder::new()?;
    let mut count = 0;
    for theme in [ThemePreference::Dark, ThemePreference::Light] {
        for page in Page::all() {
            let name = match page {
                Page::Overview => "overview",
                Page::Curve => "curve",
                Page::History => "history",
                Page::Settings => "settings",
                Page::Diagnostics => "diagnostics",
            };
            let theme_name = match theme {
                ThemePreference::Dark => "dark",
                _ => "light",
            };
            let path = dir.join(format!("shot-{name}-{theme_name}.png"));
            render_page_with(&path, page, theme, settings, &encoder)?;
            count += 1;
        }
        let theme_name = match theme {
            ThemePreference::Dark => "dark",
            _ => "light",
        };
        render_tray(
            &dir.join(format!("shot-tray-{theme_name}.png")),
            theme,
            settings,
            &encoder,
        )?;
        count += 1;
    }
    Ok(count)
}

fn trace(_message: &str) {}

trait DemoSettings {
    fn fan_placeholder(&mut self);
}

impl DemoSettings for AppSettings {
    fn fan_placeholder(&mut self) {
        if self.cpu_curve.len() < 2 {
            let preset = tccg15_core::curve::preset(&self.curve_preset);
            self.cpu_curve = preset
                .points
                .iter()
                .map(|p| CurvePointSetting {
                    temp_c: p.temp_c,
                    speed: p.speed,
                })
                .collect();
            self.gpu_curve = self.cpu_curve.clone();
        }
    }
}

fn demo_snapshot() -> ThermalSnapshot {
    ThermalSnapshot {
        sequence: 300,
        at_ms: 299_000,
        cpu_c: Some(72),
        gpu_c: Some(61),
        cpu_rpm: Some(2436),
        gpu_rpm: Some(2210),
        mode: ThermalMode::Balanced,
        health: ChannelHealth::Ok,
        fail_safe: FailSafeState::Idle,
        cpu_fan_speed: Some(120),
        gpu_fan_speed: Some(110),
        cpu_fan_percent: None,
        gpu_fan_percent: None,
    }
}

fn demo_diag() -> tccg15_ui::ui::UiDiag {
    let mut diag = tccg15_ui::ui::UiDiag::default();
    diag.backend = "WMI".to_string();
    diag.gpu_source = Some("NVIDIA GeForce RTX 3050 Ti Laptop GPU".to_string());
    diag.fans = vec![
        FanDescriptor {
            index: 0,
            fan_id: 50,
            name: "CPU".into(),
            role: FanRole::Cpu,
            role_source: FanRoleSource::Sensor,
            sensor_ids: vec![1],
        },
        FanDescriptor {
            index: 1,
            fan_id: 51,
            name: "GPU".into(),
            role: FanRole::Gpu,
            role_source: FanRoleSource::Sensor,
            sensor_ids: vec![6],
        },
    ];
    diag.stats = AwccDeviceStats {
        reads: 1840,
        writes: 12,
        failures: 0,
        health: ChannelHealth::Ok,
        ustt_balanced_works: Some(true),
    };
    diag.ustt = Some(true);
    diag.tick_count = 300;
    diag.history_len = 300;
    diag.device_name = "Dell Inc. Dell G15 5510".to_string();
    diag.bios = "BIOS 1.43.0".to_string();
    diag.version = env!("CARGO_PKG_VERSION").to_string();
    diag.admin = true;
    diag.autostart = false;
    diag.hotkey_label = "F17".to_string();
    diag.data_dir = r"C:\Users\you\AppData\Roaming\TccG15Rust".to_string();
    diag.log_dir = r"C:\Users\you\AppData\Roaming\TccG15Rust\logs".to_string();
    diag
}

fn demo_history(points: usize) -> Vec<HistorySample> {
    let mut out = Vec::with_capacity(points);
    for i in 0..points {
        let phase = i as f32 / 26.0;
        let cpu = (70.0 + (phase).sin() * 5.0 + (phase * 0.37).cos() * 2.0) as i16;
        let gpu = (59.0 + (phase * 0.7 + 1.0).sin() * 3.5) as i16;
        out.push(HistorySample {
            at_ms: (i * 1000) as u64,
            cpu_c: Some(cpu),
            gpu_c: Some(gpu),
            cpu_rpm: Some((1800.0 + (phase).sin() * 500.0) as u16),
            gpu_rpm: Some((1700.0 + (phase * 0.8).sin() * 400.0) as u16),
            mode: if i > points * 3 / 4 {
                ThermalMode::GMode
            } else {
                ThermalMode::Balanced
            },
        });
    }
    out
}
