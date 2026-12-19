//! Composition root: window, UI, engine, tray, hotkeys and persistence.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tccg15_app::autostart;
use tccg15_app::engine::{spawn, Backend, EngineHandle, EngineOptions};
use tccg15_app::fans_cache;
use tccg15_app::hotkey::HotkeyService;
use tccg15_app::log::Log;
use tccg15_app::paths::DataPaths;
use tccg15_app::perf::PerfMeter;
use tccg15_app::session_marker::SessionMarker;
use tccg15_app::store::SettingsStore;
use tccg15_core::diagnostics::{
    build_report, DiagBaseline, DiagInput, BASELINE_FILE_NAME, BASELINE_MIN_SAMPLES,
};
use tccg15_core::history::{take_window, HistoryBuffer, HistorySample};
use tccg15_core::model::ChannelHealth;
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::{AppSettings, ThemePreference};
use tccg15_ui::render::Renderer;
use tccg15_ui::{title_bar_hit, Action, Page, TitleHit, Ui};
use tccg15_win::gui;
use tccg15_win::input::hotkey_label;
use tccg15_win::shell::TrayIcon;
use tccg15_win::sys;
use tccg15_win::types::*;

use crate::cli::Cli;
use crate::device_info::DeviceInfo;
use crate::elevate;
use crate::flyout::{Flyout, FLYOUT_H, FLYOUT_W};
use crate::tray_icon::TrayIcons;

pub const WM_SNAPSHOT: u32 = WM_APP + 1;
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 2;
pub const WM_SMOKE_QUIT: u32 = WM_APP + 3;
pub const FLYOUT_CLASS: &str = "TccG15Flyout";
const TRAY_ID: u32 = 1;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_SHOWWINDOW: u32 = 0x0040;
const NIN_SELECT: u32 = 0x0400;
const NIN_KEYSELECT: u32 = 0x0401;
const WM_CONTEXTMENU: u32 = 0x007B;

pub fn time_label() -> String {
    tccg15_app::log::timestamp()
}

pub fn stamp_for_file() -> String {
    let st = sys::local_time();
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

pub struct Host {
    pub hwnd: HWND,
    pub cli: Cli,
    pub ui: Ui,
    pub renderer: Option<Renderer>,
    engine: Option<EngineHandle>,
    settings: AppSettings,
    store: SettingsStore,
    paths: DataPaths,
    log: Arc<Log>,
    history: Arc<Mutex<HistoryBuffer>>,
    tray: Option<TrayIcon>,
    tray_icons: TrayIcons,
    last_tip: String,
    last_icon_key: (u32, Option<i32>, u8, bool),
    hotkey: HotkeyService,
    marker: SessionMarker,
    perf: PerfMeter,
    ui_micros: u64,
    ui_sum_us: u64,
    ui_frames: u64,
    recording: bool,
    flyout: Flyout,
    pub flyout_hwnd: HWND,
    flyout_renderer: Option<Renderer>,
    pub quitting: bool,
    geometry_saved: bool,
    last_dpi: u32,
    boot_at: Instant,
    first_frame_logged: bool,
    hidden_state: bool,
    pending_mode: Option<ThermalMode>,
    mode_result_seq: u64,
    /// Persistent diagnostics baseline + trend (diagnostics-baseline.json).
    diag_baseline: Option<DiagBaseline>,
}

impl Host {
    pub fn new(
        hwnd: HWND,
        cli: Cli,
        paths: DataPaths,
        log: Arc<Log>,
        settings: AppSettings,
        store: SettingsStore,
    ) -> Self {
        let history = Arc::new(Mutex::new(HistoryBuffer::new(7200)));
        let cached_fans = fans_cache::load(&paths.fans_cache);
        let hwnd_value = hwnd as usize;
        let on_update: Box<dyn Fn() + Send> = Box::new(move || unsafe {
            tccg15_win::ffi::PostMessageW(hwnd_value as HWND, WM_SNAPSHOT, 0, 0);
        });
        let engine = spawn(EngineOptions {
            backend: if cli.simulate {
                Backend::Simulated { sine: true }
            } else {
                Backend::Real
            },
            settings: settings.clone(),
            history: history.clone(),
            cached_fans,
            fans_cache_path: Some(paths.fans_cache.clone()),
            safe_mode: cli.safe_mode,
            log: log.clone(),
            on_update,
        });

        let system_light = sys::system_prefers_light();
        let mut ui = Ui::new(settings.clone(), system_light);
        let device = DeviceInfo::read();
        ui.diag.device_name = device.display_name();
        ui.diag.bios = device.bios_label();
        ui.diag.version = env!("CARGO_PKG_VERSION").to_string();
        ui.diag.admin = sys::is_admin();
        ui.diag.simulated = cli.simulate;
        ui.diag.safe_mode = cli.safe_mode;
        ui.diag.backend = if cli.simulate { "模拟".into() } else { "WMI".into() };
        ui.diag.data_dir = paths.dir.display().to_string();
        ui.diag.log_dir = paths.log_dir.display().to_string();
        ui.diag.autostart = autostart::is_enabled();
        ui.diag.hotkey_label = if settings.hot_key_enabled {
            hotkey_label(settings.hot_key_vk as u32, settings.hot_key_modifiers as u32)
        } else {
            "已关闭".to_string()
        };

        let mut hotkey = HotkeyService::new(hwnd);
        if settings.hot_key_enabled {
            if let Err(error) = hotkey.register(settings.hot_key_vk as u32, settings.hot_key_modifiers as u32) {
                log.info(&format!("热键注册失败:{error}"));
                ui.set_toast(error.clone());
                ui.diag.hotkey_label = format!("不可用({error})");
            } else {
                log.info(&format!("热键已注册:{}", ui.diag.hotkey_label));
            }
        }

        let mut tray = TrayIcon::new(hwnd, TRAY_ID, WM_TRAY_CALLBACK);
        let icons = TrayIcons::new();
        let added = tray.add();
        if !added {
            log.info("托盘图标创建失败(Shell_NotifyIcon)。");
        } else {
            log.info("托盘图标已创建。");
        }

        let marker = SessionMarker::new(paths.session_marker.clone());
        marker.write(settings.mode);

        let diag_baseline = {
            let path = paths.dir.join(BASELINE_FILE_NAME);
            match std::fs::read_to_string(&path) {
                Ok(text) => match DiagBaseline::from_json(&text) {
                    Ok(baseline) => Some(baseline),
                    Err(error) => {
                        log.info(&format!("诊断基线文件无法读取({}):{}", path.display(), error));
                        None
                    }
                },
                Err(_) => None,
            }
        };

        let mut host = Self {
            hwnd,
            cli,
            ui,
            renderer: None,
            engine: Some(engine),
            settings,
            store,
            paths,
            log,
            history,
            tray: if added { Some(tray) } else { None },
            tray_icons: icons,
            last_tip: String::new(),
            last_icon_key: (0, None, 0, false),
            hotkey,
            marker,
            perf: PerfMeter::new(false, None),
            ui_micros: 0,
            ui_sum_us: 0,
            ui_frames: 0,
            recording: false,
            flyout: Flyout::new(),
            flyout_hwnd: core::ptr::null_mut(),
            flyout_renderer: None,
            quitting: false,
            geometry_saved: false,
            last_dpi: 96,
            boot_at: Instant::now(),
            first_frame_logged: false,
            hidden_state: false,
            pending_mode: None,
            mode_result_seq: 0,
            diag_baseline,
        };
        host.perf = PerfMeter::new(host.cli.perf, Some(host.log.clone()));
        host.renderer = Self::create_renderer(hwnd);
        host.sync();
        host.sync_tray_icon(true);
        host.log.info("Host 初始化完成(渲染器就绪)。");
        host
    }

    fn create_renderer(hwnd: HWND) -> Option<Renderer> {
        let mut rc = RECT::default();
        unsafe { tccg15_win::ffi::GetClientRect(hwnd, &mut rc) };
        let dpi = gui::dpi_of(hwnd);
        match Renderer::new(hwnd, rc.width().max(1) as u32, rc.height().max(1) as u32, dpi) {
            Ok(renderer) => Some(renderer),
            Err(error) => {
                let _ = &error;
                None
            }
        }
    }

    pub fn set_dark_chrome(&self) {
        let dark = self.ui.theme.palette.dark;
        gui::set_dark_mode(self.hwnd, dark);
        gui::set_border_color(self.hwnd, if dark { 0x00202020 } else { 0x00F0F0F0 });
        gui::set_round_corners(self.hwnd, !self.ui.maximized);
        if !self.flyout_hwnd.is_null() {
            gui::set_dark_mode(self.flyout_hwnd, dark);
            gui::set_border_color(self.flyout_hwnd, if dark { 0x00202020 } else { 0x00F0F0F0 });
            gui::set_round_corners(self.flyout_hwnd, true);
        }
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------
    pub fn paint(&mut self) {
        if self.renderer.is_none() {
            self.renderer = Self::create_renderer(self.hwnd);
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let start = Instant::now();
        renderer.begin_frame();
        self.ui.render(renderer);
        let ok = renderer.end_frame();
        self.ui_micros = start.elapsed().as_micros() as u64;
        if std::env::var_os("TCCG15_PERF_TRACE").is_some() {
            self.ui_sum_us += self.ui_micros;
            self.ui_frames += 1;
            if self.ui_frames % 10 == 0 {
                self.log.info(&format!(
                    "[trace] ui avg={:.2}ms frames={}",
                    self.ui_sum_us as f64 / 1000.0 / self.ui_frames as f64,
                    self.ui_frames
                ));
                self.ui_sum_us = 0;
                self.ui_frames = 0;
            }
        }
        if !ok {
            self.renderer = None;
            unsafe { tccg15_win::ffi::InvalidateRect(self.hwnd, core::ptr::null(), 0) };
        } else if !self.first_frame_logged {
            self.first_frame_logged = true;
            self.log.info(&format!(
                "首帧渲染完成:{} ms",
                self.boot_at.elapsed().as_millis()
            ));
        }
        self.perf.tick(
            self.ui_micros,
            self.ui.snapshot.sequence,
            self.ui.diag.history_len,
        );
    }

    pub fn resize(&mut self) {
        let mut rc = RECT::default();
        unsafe { tccg15_win::ffi::GetClientRect(self.hwnd, &mut rc) };
        let dpi = gui::dpi_of(self.hwnd);
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.resize(rc.width().max(1) as u32, rc.height().max(1) as u32, dpi);
        }
        self.last_dpi = dpi;
        unsafe { tccg15_win::ffi::InvalidateRect(self.hwnd, core::ptr::null(), 0) };
    }

    pub fn invalidate(&self) {
        unsafe { tccg15_win::ffi::InvalidateRect(self.hwnd, core::ptr::null(), 0) };
    }

    // ------------------------------------------------------------------
    // Engine sync
    // ------------------------------------------------------------------
    pub fn on_snapshot(&mut self) {
        self.sync();
        self.invalidate();
        if self.flyout.open && !self.flyout_hwnd.is_null() {
            unsafe { tccg15_win::ffi::InvalidateRect(self.flyout_hwnd, core::ptr::null(), 0) };
        }
    }

    pub fn sync(&mut self) {
        let (snapshot, diag) = {
            let Some(engine) = &self.engine else {
                return;
            };
            (engine.snapshot(), engine.diag())
        };

        // Mode commands are asynchronous. Persist only after the hardware
        // worker confirms the write; otherwise a failed switch would be
        // saved and re-applied on the next start.
        if diag.mode_write_seq != self.mode_result_seq {
            self.mode_result_seq = diag.mode_write_seq;
            if let (Some(mode), Some(ok)) = (diag.mode_write_mode, diag.mode_write_ok) {
                if self.pending_mode == Some(mode) {
                    self.pending_mode = None;
                    if ok {
                        self.settings.mode = mode;
                        self.ui.settings = self.settings.clone();
                        self.save_settings();
                        self.ui.set_toast(format!("已切换到 {}", mode.display_name()));
                    } else {
                        self.ui.settings = self.settings.clone();
                        self.ui.set_toast(format!(
                            "切换到 {} 失败:配置未保存",
                            mode.display_name()
                        ));
                    }
                }
            }
        }

        self.ui.snapshot = snapshot;
        self.ui.diag.backend = diag.backend.clone();
        self.ui.diag.channel_error = diag.channel_error.clone();
        self.ui.diag.gpu_source = diag.gpu_source.clone();
        self.ui.diag.gpu_error = diag.gpu_error.clone();
        self.ui.diag.fans = diag.fans.clone();
        self.ui.diag.stats = diag.stats.clone();
        self.ui.diag.ustt = diag.ustt_balanced_works;
        self.ui.diag.last_error = diag.last_error.clone();
        self.ui.diag.tick_count = diag.tick_count;
        self.ui.diag.stalled = diag.stalled;
        self.ui.diag.history_len = diag.history_len;
        self.ui.diag.safe_mode = diag.safe_mode;
        let health = snapshot.health;
        let period = self.settings.sample_period_ms.max(1) as f32 / 1000.0;
        self.ui.status_left = format!(
            "{} · {:.0} Hz · 已采样 {} 次",
            self.ui.theme.health_text(health),
            1.0 / period,
            diag.tick_count
        );
        self.ui.status_right = format!(
            "{} · {}",
            snapshot.mode.display_name(),
            self.ui.theme.fail_safe_text(snapshot.fail_safe)
        );

        self.refresh_history();
        if self.ui.page == Page::Diagnostics {
            self.refresh_diag_report();
        }
        self.sync_tray_icon(false);
    }

    fn refresh_history(&mut self) {
        let need = self.ui.history_need();
        if need == 0 {
            return;
        }
        let page = self.ui.page;
        let range = self.ui.range;
        let raw = match self.history.lock() {
            Ok(buffer) => buffer.recent(need.max(range.required_samples().min(need))),
            Err(poison) => poison.into_inner().recent(need),
        };
        let windowed: Vec<HistorySample> = match page {
            Page::Overview => take_window(&raw, 300_000, 320),
            Page::History => take_window(&raw, range.window_ms(), 320),
            // Diagnostics keeps raw samples (no peak downsampling): checks count
            // missing readings and events, so every sample in the window matters.
            Page::Diagnostics => {
                take_window(&raw, self.ui.diag_window.window_ms(), 2400)
            }
            _ => Vec::new(),
        };
        self.ui.history = windowed;
    }

    /// Build the read-only diagnostics report from the current snapshot and
    /// history window. Pure computation: no hardware writes, no config writes.
    fn refresh_diag_report(&mut self) {
        let started = Instant::now();
        let generated_at = time_label();
        let mut report = self.build_diag_report(&generated_at);
        // First diagnostics run with enough evidence: freeze a baseline.
        if self.diag_baseline.is_none() && report.metrics.sample_count >= BASELINE_MIN_SAMPLES {
            let mut baseline = DiagBaseline::from_report(&report, &generated_at);
            baseline.record_trend_point(&report);
            if self.persist_baseline(&baseline) {
                self.diag_baseline = Some(baseline);
                report = self.build_diag_report(&generated_at);
                self.log.info(&format!(
                    "已自动建立诊断基线（{} 个样本，窗口 {} 分钟）",
                    report.metrics.sample_count,
                    report.window.window_ms() / 60_000
                ));
            }
        }
        report.eval_ms = started.elapsed().as_millis() as u64;
        self.ui.diag_report = Some(report);
    }

    fn build_diag_report(&self, generated_at: &str) -> tccg15_core::diagnostics::DiagReport {
        let ui = &self.ui;
        let input = DiagInput {
            generated_at,
            app_version: env!("CARGO_PKG_VERSION"),
            eval_ms: 0,
            device_name: &ui.diag.device_name,
            bios: &ui.diag.bios,
            backend: &ui.diag.backend,
            gpu_source: ui.diag.gpu_source.as_deref(),
            admin: ui.diag.admin,
            simulated: ui.diag.simulated,
            safe_mode: ui.diag.safe_mode,
            hidden: self.hidden_state,
            sample_period_ms: ui.settings.sample_period_ms.max(1) as u64,
            stalled: ui.diag.stalled,
            channel_error: ui.diag.channel_error.as_deref(),
            stats: &ui.diag.stats,
            fans: &ui.diag.fans,
            settings: &ui.settings,
            snapshot: ui.snapshot,
            samples: &ui.history,
            window: ui.diag_window,
            baseline: self.diag_baseline.as_ref(),
        };
        build_report(&input)
    }

    /// Atomically write the baseline/trend file next to settings.json.
    fn persist_baseline(&self, baseline: &DiagBaseline) -> bool {
        let path = self.paths.dir.join(BASELINE_FILE_NAME);
        let tmp = path.with_extension("json.tmp");
        let result = std::fs::write(&tmp, baseline.to_json()).and_then(|_| std::fs::rename(&tmp, &path));
        match result {
            Ok(()) => true,
            Err(error) => {
                self.log
                    .info(&format!("保存诊断基线失败:{}", error));
                false
            }
        }
    }

    /// Save the self-contained diagnostics report as JSON. The report holds no
    /// user paths or user names.
    fn export_diagnostics(&mut self) {
        let Some(report) = self.ui.diag_report.clone() else {
            self.ui.set_toast("诊断报告尚未生成");
            return;
        };
        let default_name = format!("tccg15-diagnostics-{}.json", stamp_for_file());
        let Some(path) = sys::save_file_dialog(
            self.hwnd,
            "导出诊断报告",
            &[("JSON 报告", "*.json"), ("所有文件", "*.*")],
            "json",
            &default_name,
        ) else {
            return;
        };
        match std::fs::write(&path, report.to_json()) {
            Ok(()) => self.ui.set_toast(format!("已导出诊断报告 {}", path.display())),
            Err(error) => self.ui.set_toast(format!("导出失败:{error}")),
        }
    }

    fn sync_tray_icon(&mut self, force: bool) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        let snap = self.ui.snapshot;
        let tip = format!(
            "CPU {}°C {} RPM\nGPU {}°C {} RPM\n{}{}",
            fmt_temp(snap.cpu_c),
            snap.cpu_rpm.map(|v| v.to_string()).unwrap_or_else(|| "--".into()),
            fmt_temp(snap.gpu_c),
            snap.gpu_rpm.map(|v| v.to_string()).unwrap_or_else(|| "--".into()),
            snap.mode.display_name(),
            if snap.fail_safe != tccg15_core::model::FailSafeState::Idle {
                " · 失效保护"
            } else {
                ""
            }
        );
        if force || tip != self.last_tip {
            tray.set_tip(&tip);
            self.last_tip = tip;
        }
        let size = unsafe { tccg15_win::ffi::GetSystemMetrics(49) }.max(16) as u32;
        let dark = self.ui.theme.palette.dark;
        // Match the C# tray: the tile shows the exact CPU temperature (redraw
        // on every 1-degree change, snapshot arrives at 1 Hz). Mode, theme and
        // size changes redraw too. GPU/RPM stay in the independent tooltip.
        let cache_key = (size, snap.cpu_c, snap.mode as u8, dark);
        let changed = force || cache_key != self.last_icon_key;
        if changed {
            if let Some(icon) = self.tray_icons.icon(size, snap.cpu_c, snap.mode, dark) {
                if tray.set_icon(icon) {
                    self.last_icon_key = cache_key;
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Input / actions
    // ------------------------------------------------------------------
    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        let before = self.ui.hover;
        // These pages draw a live crosshair/tooltip that follows the pointer.
        let live_hover = matches!(self.ui.page, Page::History | Page::Diagnostics);
        let actions = self.ui.on_mouse_move(x, y);
        let changed = self.ui.hover != before
            || !actions.is_empty()
            || self.ui.is_dragging()
            || live_hover;
        self.handle_actions(actions);
        if changed {
            self.invalidate();
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32, right: bool) {
        let actions = self.ui.on_mouse_down(x, y, right);
        self.handle_actions(actions);
        self.invalidate();
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) {
        let actions = self.ui.on_mouse_up(x, y);
        self.handle_actions(actions);
        self.invalidate();
    }

    pub fn on_mouse_leave(&mut self) {
        self.ui.on_mouse_leave();
        self.invalidate();
    }

    pub fn on_wheel(&mut self, delta: f32) {
        if self.ui.on_wheel(delta) {
            self.invalidate();
        }
    }

    pub fn on_key(&mut self, vk: i32, ctrl: bool) {
        if self.recording {
            if vk == VK_ESCAPE {
                self.recording = false;
                self.ui.recording_hotkey = false;
                self.ui.set_toast("已取消录制");
                self.invalidate();
                return;
            }
            if matches!(
                vk,
                VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN
            ) {
                return;
            }
            let modifiers = tccg15_win::input::modifiers_from_state();
            self.settings.hot_key_vk = vk;
            self.settings.hot_key_modifiers = modifiers as i32;
            self.settings.hot_key_enabled = true;
            match self.hotkey.register(vk as u32, modifiers) {
                Ok(()) => {
                    self.ui.diag.hotkey_label = hotkey_label(vk as u32, modifiers);
                    self.ui.set_toast(format!("热键已设为 {}", self.ui.diag.hotkey_label));
                    self.save_settings();
                }
                Err(error) => {
                    self.ui.set_toast(error);
                }
            }
            self.recording = false;
            self.ui.recording_hotkey = false;
            self.invalidate();
            return;
        }
        let actions = self.ui.on_key(vk, ctrl);
        self.handle_actions(actions);
        self.invalidate();
    }

    pub fn on_hotkey(&mut self) {
        let current = self.ui.snapshot.mode;
        let next = if current == ThermalMode::GMode {
            ThermalMode::Balanced
        } else {
            ThermalMode::GMode
        };
        if let Some(engine) = &self.engine {
            engine.set_mode(next);
            self.pending_mode = Some(next);
            self.ui
                .set_toast(format!("正在切换到 {}", next.display_name()));
        } else {
            self.settings.mode = next;
            self.save_settings();
        }
        self.invalidate();
    }

    pub fn handle_actions(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Navigate(_) => {
                    self.refresh_history();
                    if self.ui.page == Page::Diagnostics {
                        self.refresh_diag_report();
                    }
                    self.invalidate();
                }
                Action::SetMode(mode) => {
                    if let Some(engine) = &self.engine {
                        engine.set_mode(mode);
                        self.pending_mode = Some(mode);
                        self.ui
                            .set_toast(format!("正在切换到 {}", mode.display_name()));
                    } else {
                        self.settings.mode = mode;
                        self.save_settings();
                    }
                }
                Action::OpenCustomCurve => {
                    self.ui.show_custom_hint = false;
                    // Clicking "自定义" is a complete action: switch to Custom,
                    // enable the curve, and seed the settings with the editor
                    // draft so the engine starts following it immediately.
                    self.ui.curve_enabled = true;
                    self.settings.curve_enabled = true;
                    let points = self.ui.curve_points.clone();
                    match self.ui.curve_role {
                        tccg15_core::model::FanRole::Gpu => self.settings.gpu_curve = points,
                        _ => self.settings.cpu_curve = points,
                    }
                    self.apply_settings_to_engine();
                    self.save_settings();
                    if self.settings.mode != ThermalMode::Custom {
                        self.handle_actions(vec![Action::SetMode(ThermalMode::Custom)]);
                    }
                }
                Action::SetTheme(pref) => {
                    self.settings.theme = pref;
                    self.ui.set_system_light(sys::system_prefers_light());
                    self.set_dark_chrome();
                }
                Action::SettingsLive(settings) => {
                    self.settings = *settings;
                    self.apply_settings_to_engine();
                    self.ui.refresh_theme();
                }
                Action::SettingsCommit(settings) => {
                    self.settings = *settings;
                    self.apply_settings_to_engine();
                    self.ui.refresh_theme();
                    self.save_settings();
                    self.set_dark_chrome();
                }
                Action::ToggleAutostart(value) => {
                    match autostart::set_enabled(&sys::exe_path(), value) {
                        Ok(()) => {
                            self.ui.diag.autostart = value;
                            self.ui.set_toast(if value {
                                "已创建开机自启任务"
                            } else {
                                "已关闭开机自启"
                            });
                        }
                        Err(error) => {
                            self.ui.set_toast(error);
                        }
                    }
                }
                Action::RecordHotkey => {
                    if self.recording {
                        self.recording = false;
                        self.ui.recording_hotkey = false;
                    } else {
                        self.recording = true;
                        self.ui.recording_hotkey = true;
                        self.ui.set_toast("请按下新的热键(Esc 取消)");
                    }
                }
                Action::ClearHotkey => {
                    self.settings.hot_key_enabled = false;
                    self.hotkey.unregister();
                    self.ui.diag.hotkey_label = "已关闭".to_string();
                    self.save_settings();
                }
                Action::SetCurveRole(role) => {
                    self.ui.curve_role = role;
                }
                Action::SetCurveEnabled(value) => {
                    self.ui.curve_enabled = value;
                    self.settings.curve_enabled = value;
                    self.apply_settings_to_engine();
                    self.save_settings();
                }
                Action::SetFailSafeEnabled(value) => {
                    self.settings.fail_safe_enabled = value;
                    self.apply_settings_to_engine();
                    self.save_settings();
                }
                Action::SetTripOnSensorFailure(value) => {
                    self.settings.trip_on_sensor_failure = value;
                    self.apply_settings_to_engine();
                    self.save_settings();
                }
                Action::SetMotion(value) => {
                    self.settings.motion_enabled = value;
                    self.save_settings();
                }
                Action::ApplyCurve {
                    role,
                    points,
                    enabled,
                } => {
                    match role {
                        tccg15_core::model::FanRole::Gpu => self.settings.gpu_curve = points,
                        _ => self.settings.cpu_curve = points,
                    }
                    self.settings.curve_enabled = enabled;
                    self.ui.settings = self.settings.clone();
                    self.apply_settings_to_engine();
                    self.save_settings();
                    self.ui.set_toast("曲线已应用");
                }
                Action::LoadPreset { .. } => {}
                Action::SetRange(range) => {
                    self.ui.range = range;
                    self.refresh_history();
                }
                Action::ExportCsv => self.export_csv(),
                Action::ExportSettings => self.export_settings(),
                Action::ImportSettings => self.import_settings(),
                Action::OpenDataDir => self.open_data_dir(),
                Action::RestartAsAdmin => {
                    if sys::is_admin() {
                        self.ui.set_toast("当前已是管理员");
                    } else {
                        if elevate::relaunch(&self.cli) {
                            self.quitting = true;
                        } else {
                            // 用户可能在 UAC 点取消:失败时保持当前实例继续运行。
                            self.ui.set_toast("提权已取消或失败,程序继续运行");
                        }
                    }
                }
                Action::SetDiagWindow(window) => {
                    self.ui.diag_window = window;
                    self.refresh_history();
                    self.refresh_diag_report();
                    self.invalidate();
                }
                Action::RunDiagnostics => {
                    self.refresh_history();
                    self.refresh_diag_report();
                    // Append a trend record when a baseline exists. Identical
                    // back-to-back runs only refresh the timestamp.
                    if let Some(mut baseline) = self.diag_baseline.clone() {
                        if let Some(report) = self.ui.diag_report.clone() {
                            baseline.record_trend_point(&report);
                            if self.persist_baseline(&baseline) {
                                self.diag_baseline = Some(baseline);
                                self.refresh_diag_report();
                            }
                        }
                    }
                    let toast = self.ui.diag_report.as_ref().map(|report| {
                        format!(
                            "诊断已更新:{} · {} 通过 / {} 警告 / {} 异常",
                            report.verdict.label(),
                            report.pass_count(),
                            report.warn_count(),
                            report.fail_count()
                        )
                    });
                    if let Some(toast) = toast {
                        self.ui.set_toast(toast);
                    }
                    self.invalidate();
                }
                Action::SetDiagBaseline => {
                    self.refresh_history();
                    self.refresh_diag_report();
                    if let Some(report) = self.ui.diag_report.clone() {
                        let created_at = time_label();
                        let mut baseline = DiagBaseline::from_report(&report, &created_at);
                        if let Some(old) = &self.diag_baseline {
                            // Keep the historical trend; only the reference
                            // measurement changes.
                            baseline.trend = old.trend.clone();
                        }
                        baseline.record_trend_point(&report);
                        if self.persist_baseline(&baseline) {
                            self.diag_baseline = Some(baseline);
                            self.refresh_diag_report();
                            self.log.info(&format!("诊断基线已手动更新:{created_at}"));
                            self.ui.set_toast(format!("诊断基线已更新（{created_at}）"));
                        } else {
                            self.ui.set_toast("基线保存失败，详见日志");
                        }
                    }
                    self.invalidate();
                }
                Action::ExportDiagnostics => self.export_diagnostics(),
                Action::Minimize => unsafe {
                    tccg15_win::ffi::ShowWindow(self.hwnd, SW_MINIMIZE);
                },
                Action::Maximize => unsafe {
                    if self.ui.maximized {
                        tccg15_win::ffi::ShowWindow(self.hwnd, SW_RESTORE);
                    } else {
                        tccg15_win::ffi::ShowWindow(self.hwnd, SW_SHOWMAXIMIZED);
                    }
                },
                Action::Close => {
                    if self.on_close() {
                        self.quitting = true;
                    }
                }
                Action::Quit => {
                    self.quitting = true;
                }
            }
        }
        if self.quitting {
            unsafe { tccg15_win::ffi::DestroyWindow(self.hwnd) };
        }
    }

    fn apply_settings_to_engine(&mut self) {
        if let Some(engine) = &self.engine {
            engine.apply_settings(self.settings.clone());
        }
    }

    fn save_settings(&mut self) {
        if let Err(error) = self.store.save(&self.settings) {
            self.log.info(&format!("保存配置失败:{error}"));
            self.ui.set_toast(format!("保存配置失败:{error}"));
        }
    }

    // ------------------------------------------------------------------
    // Window lifecycle
    // ------------------------------------------------------------------
    pub fn show_window(&mut self, page: Option<Page>) {
        let hwnd = self.hwnd;
        unsafe {
            tccg15_win::ffi::ShowWindow(hwnd, SW_RESTORE);
            // The shell owns the foreground when a tray icon is clicked, so
            // SetForegroundWindow alone can be denied. A short topmost flip
            // brings the restored window to the front reliably.
            tccg15_win::ffi::SetWindowPos(
                hwnd,
                (-1isize) as HWND,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW,
            );
            tccg15_win::ffi::SetWindowPos(
                hwnd,
                (-2isize) as HWND,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE,
            );
            tccg15_win::ffi::SetForegroundWindow(hwnd);
        }
        self.hide_flyout();
        if let Some(engine) = &self.engine {
            engine.set_hidden(false);
        }
        self.hidden_state = false;
        if let Some(page) = page {
            if self.ui.page != page {
                self.ui.page = page;
                self.ui.scroll = 0.0;
            }
            if page == Page::Curve {
                // Re-seed the draft from settings when entering the page.
                let empty = self.ui.curve_points.is_empty();
                if empty {
                    self.ui.enter_page(Page::Curve);
                }
            }
        }
        self.refresh_history();
        self.invalidate();
    }

    pub fn hide_to_tray(&mut self) {
        unsafe { tccg15_win::ffi::ShowWindow(self.hwnd, SW_HIDE) };
        self.save_geometry();
        if let Some(engine) = &self.engine {
            engine.set_hidden(true);
        }
        self.hidden_state = true;
        self.log.info("主窗口已隐藏到托盘,采样放宽到 3 s。");
    }

    pub fn on_close(&mut self) -> bool {
        let minimize = self.settings.minimize_on_close.unwrap_or(true);
        if minimize {
            self.hide_to_tray();
            false
        } else {
            true
        }
    }

    pub fn save_geometry(&mut self) {
        // Ask the window itself rather than trusting the cached UI flag: WM_MOVE
        // can arrive for the maximize transition before WM_SIZE updates it.
        if self.ui.maximized || unsafe { tccg15_win::ffi::IsZoomed(self.hwnd) } != 0 {
            return;
        }
        // A minimized window is parked at the iconic position (-32000-ish, or
        // -25600 at 125% DPI). `WM_MOVE` fires for that move and `shutdown`
        // saves again, so without this guard the bogus rectangle is persisted
        // and the next launch has to throw it away and fall back to centered.
        if unsafe { tccg15_win::ffi::IsIconic(self.hwnd) } != 0 {
            return;
        }
        let mut rect = RECT::default();
        if unsafe { tccg15_win::ffi::GetWindowRect(self.hwnd, &mut rect) } == 0 {
            return;
        }
        if !plausible_geometry(rect.left, rect.top, rect.width(), rect.height()) {
            return;
        }
        let scale = gui::dpi_of(self.hwnd) as f32 / 96.0;
        self.settings.window_x = Some((rect.left as f32 / scale).round() as i32);
        self.settings.window_y = Some((rect.top as f32 / scale).round() as i32);
        self.settings.window_width = Some(((rect.width() as f32 / scale).round() as i32).max(960));
        self.settings.window_height = Some(((rect.height() as f32 / scale).round() as i32).max(640));
        self.geometry_saved = true;
    }

    pub fn shutdown(&mut self) {
        self.save_geometry();
        let restore_ok = match self.engine.take() {
            Some(engine) => engine.shutdown(),
            None => true,
        } || self.cli.safe_mode;
        self.hotkey.unregister();
        if let Some(mut tray) = self.tray.take() {
            tray.remove();
        }
        if restore_ok {
            self.marker.clear();
        } else {
            // 超时/驱动拒绝时不能清掉脏标记:下次启动要靠它重试 Balanced。
            self.log
                .info("退出恢复未确认,保留运行标记(session.marker)供下次启动重试。");
        }
        let _ = self.store.save(&self.settings);
        self.log.info("退出流程完成。");
    }

    pub fn apply_initial_window_geometry(&mut self) {
        let dpi = gui::dpi_of(self.hwnd);
        let scale = dpi as f32 / 96.0;
        let w = self
            .settings
            .window_width
            .filter(|w| *w >= 960)
            .unwrap_or(1120);
        let h = self
            .settings
            .window_height
            .filter(|h| *h >= 640)
            .unwrap_or(720);
        let work = gui::work_area(self.hwnd);
        let w_phys = ((w as f32 * scale) as i32).min(work.width());
        let h_phys = ((h as f32 * scale) as i32).min(work.height());
        let rect = match (self.settings.window_x, self.settings.window_y) {
            (Some(x), Some(y)) => {
                let x = (x as f32 * scale) as i32;
                let y = (y as f32 * scale) as i32;
                RECT::new(x, y, x + w_phys, y + h_phys)
            }
            _ => gui::center_in_work(RECT::new(0, 0, w_phys, h_phys), work),
        };
        let rect = gui::clamp_rect(rect, work);
        unsafe {
            tccg15_win::ffi::SetWindowPos(
                self.hwnd,
                core::ptr::null_mut(),
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    // ------------------------------------------------------------------
    // Tray
    // ------------------------------------------------------------------
    pub fn on_tray_event(&mut self, event: u32, x: i32, y: i32) {
        match event {
            WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => {
                // A tray click is a show/activate request, never a hide. This
                // also makes the trailing WM_LBUTTONUP of a double-click safe.
                self.show_window(None);
            }
            WM_LBUTTONDBLCLK => {
                self.show_window(Some(Page::Overview));
            }
            WM_MBUTTONUP => {
                let current = self.ui.snapshot.mode;
                let next = match current {
                    ThermalMode::Custom => ThermalMode::Balanced,
                    ThermalMode::Balanced => ThermalMode::GMode,
                    _ => ThermalMode::Custom,
                };
                self.handle_actions(vec![Action::SetMode(next)]);
                self.ui.set_toast(format!("已切换到 {}", next.display_name()));
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                self.show_flyout(x, y);
            }
            _ => {}
        }
    }

    pub fn ensure_flyout(&mut self) -> Option<HWND> {
        if !self.flyout_hwnd.is_null() {
            return Some(self.flyout_hwnd);
        }
        let hwnd = gui::create_window(
            FLYOUT_CLASS,
            "TCC-G15",
            WS_POPUP,
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            0,
            0,
            1,
            1,
            self as *mut Host as *mut core::ffi::c_void,
        )?;
        unsafe {
            tccg15_win::ffi::SetWindowLongPtrW(hwnd, GWLP_USERDATA, self as *mut Host as isize);
        }
        self.flyout_hwnd = hwnd;
        Some(hwnd)
    }

    pub fn show_flyout(&mut self, cursor_x: i32, cursor_y: i32) {
        let Some(hwnd) = self.ensure_flyout() else {
            return;
        };
        let dpi = gui::dpi_of(hwnd);
        let scale = dpi as f32 / 96.0;
        let w = (FLYOUT_W * scale) as i32;
        let h = (FLYOUT_H * scale) as i32;
        let mut x = cursor_x - w + 12;
        let mut y = cursor_y - h - 12;
        let work = gui::work_area(hwnd);
        if x < work.left {
            x = work.left;
        }
        if x + w > work.right {
            x = work.right - w;
        }
        if y < work.top {
            y = cursor_y + 12;
        }
        if y + h > work.bottom {
            y = work.bottom - h;
        }
        unsafe {
            tccg15_win::ffi::SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
            tccg15_win::ffi::SetForegroundWindow(hwnd);
        }
        self.flyout.open = true;
        self.set_dark_chrome();
        unsafe { tccg15_win::ffi::InvalidateRect(hwnd, core::ptr::null(), 0) };
        self.log.info("托盘菜单已打开。");
    }

    pub fn hide_flyout(&mut self) {
        if !self.flyout_hwnd.is_null() {
            unsafe { tccg15_win::ffi::ShowWindow(self.flyout_hwnd, SW_HIDE) };
        }
        self.flyout.open = false;
    }

    pub fn flyout_paint(&mut self) {
        if self.flyout_hwnd.is_null() {
            return;
        }
        if self.flyout_renderer.is_none() {
            let mut rc = RECT::default();
            unsafe { tccg15_win::ffi::GetClientRect(self.flyout_hwnd, &mut rc) };
            let dpi = gui::dpi_of(self.flyout_hwnd);
            self.flyout_renderer = Renderer::new(
                self.flyout_hwnd,
                rc.width().max(1) as u32,
                rc.height().max(1) as u32,
                dpi,
            )
            .ok();
        }
        let Some(renderer) = self.flyout_renderer.as_mut() else {
            return;
        };
        renderer.begin_frame();
        self.flyout.paint(renderer, &self.ui);
        let ok = renderer.end_frame();
        if !ok {
            self.flyout_renderer = None;
        }
    }

    pub fn flyout_click(&mut self, px: i32, py: i32) {
        let dpi = gui::dpi_of(self.flyout_hwnd);
        let x = px as f32 * 96.0 / dpi as f32;
        let y = py as f32 * 96.0 / dpi as f32;
        let Some(action) = self.flyout.click(x, y) else {
            return;
        };
        match action {
            crate::flyout::FlyoutAction::Navigate(page) => {
                self.hide_flyout();
                self.show_window(Some(page));
            }
            crate::flyout::FlyoutAction::SetMode(mode) => {
                self.handle_actions(vec![Action::SetMode(mode)]);
                self.hide_flyout();
            }
            crate::flyout::FlyoutAction::ToggleAutostart(value) => {
                self.handle_actions(vec![Action::ToggleAutostart(value)]);
                self.invalidate();
                unsafe { tccg15_win::ffi::InvalidateRect(self.flyout_hwnd, core::ptr::null(), 0) };
            }
            crate::flyout::FlyoutAction::Quit => {
                self.hide_flyout();
                self.handle_actions(vec![Action::Quit]);
            }
        }
    }

    // ------------------------------------------------------------------
    // Dialogs / reports
    // ------------------------------------------------------------------
    fn export_csv(&mut self) {
        let Some(path) = sys::save_file_dialog(
            self.hwnd,
            "导出温度历史",
            &[("CSV 文件", "*.csv"), ("所有文件", "*.*")],
            "csv",
            "tccg15-history.csv",
        ) else {
            return;
        };
        let samples = match self.history.lock() {
            Ok(buffer) => buffer.recent(7300),
            Err(poison) => poison.into_inner().recent(7300),
        };
        let mut text = String::from("seconds,cpu_c,gpu_c,cpu_rpm,gpu_rpm,mode\n");
        let first = samples.first().map(|s| s.at_ms).unwrap_or(0);
        for s in &samples {
            text.push_str(&format!(
                "{},{},{},{},{},{}\n",
                (s.at_ms.saturating_sub(first)) / 1000,
                s.cpu_c.map(|v| v.to_string()).unwrap_or_default(),
                s.gpu_c.map(|v| v.to_string()).unwrap_or_default(),
                s.cpu_rpm.map(|v| v.to_string()).unwrap_or_default(),
                s.gpu_rpm.map(|v| v.to_string()).unwrap_or_default(),
                s.mode.name()
            ));
        }
        match std::fs::write(&path, text) {
            Ok(()) => self.ui.set_toast(format!("已导出 {}", path.display())),
            Err(error) => self.ui.set_toast(format!("导出失败:{error}")),
        }
    }

    fn export_settings(&mut self) {
        let Some(path) = sys::save_file_dialog(
            self.hwnd,
            "导出配置",
            &[("JSON 配置", "*.json"), ("所有文件", "*.*")],
            "json",
            "tccg15-settings.json",
        ) else {
            return;
        };
        match self.store.save_to(&path, &self.settings) {
            Ok(()) => self.ui.set_toast(format!("已导出 {}", path.display())),
            Err(error) => self.ui.set_toast(format!("导出失败:{error}")),
        }
    }

    fn import_settings(&mut self) {
        let Some(path) = sys::open_file_dialog(
            self.hwnd,
            "导入配置",
            &[("JSON 配置", "*.json"), ("所有文件", "*.*")],
            "json",
            false,
        ) else {
            return;
        };
        match SettingsStore::load_from(&path) {
            Ok(settings) => {
                self.settings = settings.clone();
                self.ui.settings = settings;
                self.ui.refresh_theme();
                self.apply_settings_to_engine();
                self.save_settings();
                self.ui.set_toast("配置已导入");
                self.invalidate();
            }
            Err(error) => self.ui.set_toast(format!("导入失败:{error}")),
        }
    }

    fn open_data_dir(&mut self) {
        let dir = self.paths.dir.to_string_lossy().to_string();
        let op = tccg15_win::com::wide("open");
        let path = tccg15_win::com::wide(&dir);
        unsafe {
            tccg15_win::ffi::ShellExecuteW(
                self.hwnd,
                op.as_ptr(),
                path.as_ptr(),
                core::ptr::null(),
                core::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    // ------------------------------------------------------------------
    // Window messages
    // ------------------------------------------------------------------
    pub fn handle_message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = unsafe { core::mem::zeroed() };
                unsafe { tccg15_win::ffi::BeginPaint(self.hwnd, &mut ps) };
                self.paint();
                unsafe { tccg15_win::ffi::EndPaint(self.hwnd, &ps) };
                0
            }
            WM_ERASEBKGND => 1,
            WM_SIZE => {
                let size_kind = w as u32;
                self.ui.maximized = unsafe { tccg15_win::ffi::IsZoomed(self.hwnd) } != 0;
                if size_kind == SIZE_MINIMIZED {
                    if !self.hidden_state {
                        self.hidden_state = true;
                        if let Some(engine) = &self.engine {
                            engine.set_hidden(true);
                        }
                    }
                } else {
                    if self.hidden_state {
                        self.hidden_state = false;
                        if let Some(engine) = &self.engine {
                            engine.set_hidden(false);
                        }
                    }
                    self.resize();
                    self.set_dark_chrome();
                }
                0
            }
            WM_MOVE => {
                self.save_geometry();
                0
            }
            WM_DPICHANGED => {
                let suggested = l as *const RECT;
                if !suggested.is_null() {
                    let rc = unsafe { *suggested };
                    unsafe {
                        tccg15_win::ffi::SetWindowPos(
                            self.hwnd,
                            core::ptr::null_mut(),
                            rc.left,
                            rc.top,
                            rc.width(),
                            rc.height(),
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                self.resize();
                0
            }
            WM_MOUSEMOVE => {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: core::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                unsafe { tccg15_win::ffi::TrackMouseEvent(&mut tme) };
                let (x, y) = self.dip_from_lparam(l);
                self.on_mouse_move(x, y);
                0
            }
            WM_MOUSELEAVE => {
                self.on_mouse_leave();
                0
            }
            WM_LBUTTONDOWN => {
                self.ui.maximized = unsafe { tccg15_win::ffi::IsZoomed(self.hwnd) } != 0;
                let (x, y) = self.dip_from_lparam(l);
                unsafe { tccg15_win::ffi::SetCapture(self.hwnd) };
                self.on_mouse_down(x, y, false);
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = self.dip_from_lparam(l);
                self.on_mouse_up(x, y);
                unsafe { tccg15_win::ffi::ReleaseCapture() };
                0
            }
            WM_RBUTTONDOWN => {
                let (x, y) = self.dip_from_lparam(l);
                self.on_mouse_down(x, y, true);
                0
            }
            WM_MOUSEWHEEL => {
                let delta = (((w >> 16) & 0xFFFF) as i16) as f32 / 120.0;
                self.on_wheel(delta);
                0
            }
            WM_KEYDOWN => {
                let vk = w as i32;
                let ctrl = unsafe { tccg15_win::ffi::GetKeyState(VK_CONTROL) as u16 & 0x8000 } != 0;
                self.on_key(vk, ctrl);
                0
            }
            WM_HOTKEY => {
                self.on_hotkey();
                0
            }
            WM_SNAPSHOT => {
                self.on_snapshot();
                0
            }
            WM_TRAY_CALLBACK => {
                let event = (l & 0xFFFF) as u32;
                let x = (w & 0xFFFF) as u16 as i16 as i32;
                let y = ((w >> 16) & 0xFFFF) as u16 as i16 as i32;
                self.on_tray_event(event, x, y);
                0
            }
            WM_SMOKE_QUIT => {
                let ticks = self
                    .engine
                    .as_ref()
                    .map(|e| e.diag().tick_count)
                    .unwrap_or(0);
                self.log.info(&format!(
                    "冒烟测试结束:tick={ticks} 渲染器={} 页面={:?} ws={}MB cpu={}ms 运行={}ms",
                    self.renderer.is_some(),
                    self.ui.page,
                    sys::process_memory_bytes() / (1024 * 1024),
                    sys::process_cpu_time_100ns() / 10_000,
                    self.boot_at.elapsed().as_millis()
                ));
                unsafe { tccg15_win::ffi::DestroyWindow(self.hwnd) };
                0
            }
            WM_ACTIVATE => {
                let inactive = (w & 0xFFFF) == 0;
                if inactive {
                    // Opening the flyout also deactivates the main window; keep
                    // it open when the flyout itself is the foreground window.
                    let foreground = unsafe { tccg15_win::ffi::GetForegroundWindow() };
                    if foreground != self.flyout_hwnd {
                        self.hide_flyout();
                    }
                }
                0
            }
            WM_NCACTIVATE => 1,
            WM_NCCALCSIZE => {
                if w == 0 {
                    return unsafe { tccg15_win::ffi::DefWindowProcW(self.hwnd, msg, w, l) };
                }
                let params = l as *mut NCCALCSIZE_PARAMS;
                if params.is_null() {
                    return 0;
                }
                if unsafe { tccg15_win::ffi::IsZoomed(self.hwnd) } != 0 {
                    let proposed = unsafe { (*params).rgrc[0] };
                    let monitor = unsafe {
                        tccg15_win::ffi::MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)
                    };
                    let mut info = MONITORINFO {
                        cbSize: core::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if unsafe { tccg15_win::ffi::GetMonitorInfoW(monitor, &mut info) } != 0
                        && covers_work_area(proposed, info.rcWork)
                    {
                        // Use the work area for a really maximized window (also
                        // compensates a taskbar on a non-bottom edge). Do NOT do
                        // this just because IsZoomed is still set: while the user
                        // drags the top border of a maximized window to restore
                        // it, Windows can ask for the restored rectangle while
                        // the window is still reported as zoomed. Overriding the
                        // client rect with the work area then puts the top of the
                        // UI outside the window (half the interface disappears).
                        unsafe { (*params).rgrc[0] = info.rcWork };
                    }
                }
                0
            }
            WM_NCHITTEST => {
                let sx = (l & 0xFFFF) as u16 as i16 as i32;
                let sy = ((l >> 16) & 0xFFFF) as u16 as i16 as i32;
                let mut point = POINT { x: sx, y: sy };
                unsafe { tccg15_win::ffi::ScreenToClient(self.hwnd, &mut point) };
                let mut rc = RECT::default();
                unsafe { tccg15_win::ffi::GetClientRect(self.hwnd, &mut rc) };
                window_hit_test(point, rc, gui::dpi_of(self.hwnd))
            }
            WM_GETMINMAXINFO => {
                let info = l as *mut MINMAXINFO;
                if !info.is_null() {
                    let dpi = gui::dpi_of(self.hwnd) as f32 / 96.0;
                    unsafe {
                        (*info).ptMinTrackSize = POINT {
                            x: (960.0 * dpi) as i32,
                            y: (640.0 * dpi) as i32,
                        };
                    }
                    // Pin the MAXIMIZED WINDOW RECT to the work area explicitly.
                    // The default maximized rect of a WS_THICKFRAME window is the
                    // monitor grown by the invisible resize border. Our borderless
                    // client fills the whole window rect, so that overhang puts
                    // content past the screen edges; worse, when the top border of
                    // the maximized window is dragged, Windows un-maximizes into
                    // that oversized rect, leaving a partly off-screen window whose
                    // top/left UI is clipped away. With an explicit work-area max
                    // rect, both the maximized window and the drag-restored one
                    // stay inside the visible work area.
                    let monitor = unsafe {
                        tccg15_win::ffi::MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)
                    };
                    let mut mi = MONITORINFO {
                        cbSize: core::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if unsafe { tccg15_win::ffi::GetMonitorInfoW(monitor, &mut mi) } != 0 {
                        let (pos, size) = maximized_bounds(mi.rcMonitor, mi.rcWork);
                        unsafe {
                            (*info).ptMaxPosition = pos;
                            (*info).ptMaxSize = size;
                        }
                    }
                }
                0
            }
            WM_CLOSE => {
                self.log.info("收到 WM_CLOSE。");
                if self.on_close() {
                    unsafe { tccg15_win::ffi::DestroyWindow(self.hwnd) };
                }
                0
            }
            WM_SETTINGCHANGE => {
                self.ui.set_system_light(sys::system_prefers_light());
                self.set_dark_chrome();
                self.invalidate();
                0
            }
            WM_DESTROY => {
                self.log.info("收到 WM_DESTROY,开始退出。");
                self.shutdown();
                unsafe { tccg15_win::ffi::PostQuitMessage(0) };
                0
            }
            _ => unsafe { tccg15_win::ffi::DefWindowProcW(self.hwnd, msg, w, l) },
        }
    }

    fn dip_from_lparam(&self, l: LPARAM) -> (f32, f32) {
        let x = (l & 0xFFFF) as u16 as i16 as i32;
        let y = ((l >> 16) & 0xFFFF) as u16 as i16 as i32;
        let dpi = self.last_dpi.max(96) as f32;
        (x as f32 * 96.0 / dpi, y as f32 * 96.0 / dpi)
    }

    pub fn flyout_message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = unsafe { core::mem::zeroed() };
                unsafe { tccg15_win::ffi::BeginPaint(self.flyout_hwnd, &mut ps) };
                self.flyout_paint();
                unsafe { tccg15_win::ffi::EndPaint(self.flyout_hwnd, &ps) };
                0
            }
            WM_ERASEBKGND => 1,
            WM_LBUTTONDOWN => {
                let x = (l & 0xFFFF) as u16 as i16 as i32;
                let y = ((l >> 16) & 0xFFFF) as u16 as i16 as i32;
                self.flyout_click(x, y);
                0
            }
            WM_KEYDOWN => {
                if w as i32 == VK_ESCAPE {
                    self.hide_flyout();
                }
                0
            }
            WM_ACTIVATE => {
                if (w & 0xFFFF) == 0 {
                    self.hide_flyout();
                }
                0
            }
            WM_NCHITTEST => HTCLIENT,
            WM_CLOSE => {
                self.hide_flyout();
                0
            }
            WM_DESTROY => 0,
            _ => unsafe { tccg15_win::ffi::DefWindowProcW(self.flyout_hwnd, msg, w, l) },
        }
    }
}

/// Reject iconic / off-screen / collapsed rectangles before they reach
/// `settings.json`. Real windows are at most a few thousand pixels wide.
fn plausible_geometry(left: i32, top: i32, width: i32, height: i32) -> bool {
    (-20_000..20_000).contains(&left)
        && (-20_000..20_000).contains(&top)
        && (200..=10_000).contains(&width)
        && (200..=10_000).contains(&height)
}

/// True when `proposed` (a proposed window rectangle, screen coordinates)
/// really occupies the whole work area — i.e. the window is maximized and not
/// in the middle of being restored/resized.
fn covers_work_area(proposed: RECT, work: RECT) -> bool {
    proposed.left <= work.left
        && proposed.top <= work.top
        && proposed.right >= work.right
        && proposed.bottom >= work.bottom
}

/// (ptMaxPosition, ptMaxSize) for WM_GETMINMAXINFO: the maximized window
/// rectangle is the monitor's work area (position relative to the monitor).
fn maximized_bounds(monitor: RECT, work: RECT) -> (POINT, POINT) {
    (
        POINT {
            x: work.left - monitor.left,
            y: work.top - monitor.top,
        },
        POINT {
            x: work.width(),
            y: work.height(),
        },
    )
}

/// Pure `WM_NCHITTEST` decision for the custom-chrome window.
///
/// `point` / `rc` are client coordinates and the client rectangle in physical
/// pixels; `dpi` is the window DPI (96 = 100%). The title bar geometry is
/// defined in DIP and converted here, so clicks on the window buttons are
/// always HTCLIENT at every scaling. Button zones take priority over both the
/// resize-border strips (top/right edge) and the caption drag zone; previously
/// the physical-pixel hit test left part of each button as HTCAPTION/HTTOP/
/// HTRIGHT, so clicks there did nothing (or dragged/resized the window).
fn window_hit_test(point: POINT, rc: RECT, dpi: u32) -> LRESULT {
    let scale = dpi.max(96) as f32 / 96.0;
    let width_dip = rc.width() as f32 / scale;
    let height_dip = rc.height() as f32 / scale;
    let x_dip = point.x as f32 / scale;
    let y_dip = point.y as f32 / scale;

    // 1. Window buttons win: they are real client-area buttons.
    if let TitleHit::Button(_) = title_bar_hit(width_dip, height_dip, x_dip, y_dip) {
        return HTCLIENT;
    }

    // 2. Resize borders (6 DIP, expressed in physical pixels).
    let border = (6.0 * scale).round().max(1.0) as i32;
    let at_left = point.x < border;
    let at_right = point.x >= rc.right - border;
    let at_top = point.y < border;
    let at_bottom = point.y >= rc.bottom - border;
    let hit = match (at_left, at_right, at_top, at_bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, false, false, false) => HTLEFT,
        (false, true, false, false) => HTRIGHT,
        (false, false, true, false) => HTTOP,
        (false, false, false, true) => HTBOTTOM,
        _ => HTCLIENT,
    };
    if hit != HTCLIENT {
        return hit;
    }

    // 3. The empty part of the title bar drags the window.
    if let TitleHit::Caption = title_bar_hit(width_dip, height_dip, x_dip, y_dip) {
        return HTCAPTION;
    }
    HTCLIENT
}

fn fmt_temp(t: Option<i32>) -> String {
    t.map(|v| v.to_string()).unwrap_or_else(|| "--".into())
}

#[allow(dead_code)]
fn settings_theme_dark(pref: ThemePreference) -> bool {
    pref == ThemePreference::Dark
}

#[allow(dead_code)]
fn _unused(_: ChannelHealth) {}

#[cfg(test)]
mod geometry_tests {
    use super::{covers_work_area, maximized_bounds, plausible_geometry, RECT};
    use tccg15_win::types::POINT;

    #[test]
    fn only_snaps_client_to_work_area_when_the_proposed_rect_really_covers_it() {
        let work = RECT::new(0, 0, 1920, 1020);
        // Maximized outer rect with the invisible resize-border overhang.
        assert!(covers_work_area(RECT::new(-8, -8, 1928, 1088), work));
        // The plain work-area rect (what the pinned maximized rect is) counts.
        assert!(covers_work_area(work, work));
        // Restored/normal proposals are smaller: never override the client
        // rect there (this is the drag-top-border-from-maximized transition).
        assert!(!covers_work_area(RECT::new(360, 110, 1560, 910), work));
        assert!(!covers_work_area(RECT::new(0, 200, 1920, 1020), work));
        assert!(!covers_work_area(RECT::new(0, 0, 1920, 800), work));
        assert!(!covers_work_area(RECT::new(0, 0, 1000, 1020), work));
    }

    #[test]
    fn maximized_bounds_pin_the_window_rect_to_the_work_area() {
        let monitor = RECT::new(-1920, 0, 0, 1080);
        let (pos, size) = maximized_bounds(monitor, RECT::new(-1920, 0, 0, 1040));
        assert_eq!((pos.x, pos.y), (0, 0));
        assert_eq!((size.x, size.y), (1920, 1040));
        // A top taskbar: the work area starts 40 px below the monitor top.
        let monitor = RECT::new(0, 0, 1920, 1080);
        let (pos, size) = maximized_bounds(monitor, RECT::new(0, 40, 1920, 1080));
        assert_eq!((pos.x, pos.y), (0, 40));
        assert_eq!((size.x, size.y), (1920, 1040));
    }

    #[test]
    fn window_buttons_are_clickable_at_125_percent_dpi() {
        use super::window_hit_test;
        use tccg15_win::types::{HTCAPTION, HTCLIENT, HTLEFT, HTTOP};
        // 960×640 DIP client at 125% → 1200×800 physical pixels.
        let rc = RECT::new(0, 0, 1200, 800);
        let dpi = 120u32;
        // Old code computed buttons_left = 1200 - 3*44 = 1068 physical, so this
        // point in the left half of the Minimize button became HTCAPTION.
        let x = (830.0f32 * 1.25) as i32;
        assert_eq!(window_hit_test(POINT { x, y: 12 }, rc, dpi), HTCLIENT);
        // The top few physical pixels of a button used to be HTTOP.
        assert_eq!(window_hit_test(POINT { x: 1150, y: 2 }, rc, dpi), HTCLIENT);
        // The right few physical pixels of Close used to be HTRIGHT.
        assert_eq!(window_hit_test(POINT { x: 1197, y: 30 }, rc, dpi), HTCLIENT);
        // Centers of minimize / maximize / close.
        for xdip in [845.0f32, 891.0, 937.0] {
            assert_eq!(
                window_hit_test(POINT { x: (xdip * 1.25) as i32, y: 27 }, rc, dpi),
                HTCLIENT,
                "button centre {xdip} DIP"
            );
        }
        // Caption still drags; below the title bar is normal client area.
        assert_eq!(window_hit_test(POINT { x: 150, y: 20 }, rc, dpi), HTCAPTION);
        assert_eq!(window_hit_test(POINT { x: 150, y: 70 }, rc, dpi), HTCLIENT);
        // Resize borders away from buttons still work.
        assert_eq!(window_hit_test(POINT { x: 1, y: 300 }, rc, dpi), HTLEFT);
        assert_eq!(window_hit_test(POINT { x: 150, y: 1 }, rc, dpi), HTTOP);
    }

    #[test]
    fn title_bar_geometry_is_dip_consistent_at_96_and_150_percent() {
        use super::window_hit_test;
        use tccg15_win::types::{HTCAPTION, HTCLIENT};
        // 96 DPI: 1 physical px == 1 DIP. Caption ends where buttons begin.
        let rc = RECT::new(0, 0, 960, 640);
        assert_eq!(window_hit_test(POINT { x: 821, y: 10 }, rc, 96), HTCAPTION);
        assert_eq!(window_hit_test(POINT { x: 822, y: 10 }, rc, 96), HTCLIENT);
        assert_eq!(window_hit_test(POINT { x: 900, y: 44 }, rc, 96), HTCLIENT);
        // 150 DPI: 960 DIP → 1440 physical px; title bar 44 DIP → 66 px.
        let rc = RECT::new(0, 0, 1440, 960);
        assert_eq!(window_hit_test(POINT { x: 150, y: 60 }, rc, 144), HTCAPTION);
        assert_eq!(window_hit_test(POINT { x: 150, y: 70 }, rc, 144), HTCLIENT);
        // Left half of Minimize at 150% is still a button.
        assert_eq!(window_hit_test(POINT { x: 1250, y: 30 }, rc, 144), HTCLIENT);
    }

    #[test]
    fn rejects_iconic_and_collapsed_window_rectangles() {
        assert!(plausible_geometry(100, 80, 1120, 720));
        // A monitor placed to the left of the primary is legitimate.
        assert!(plausible_geometry(-1920, 0, 1440, 900));
        // Minimized window saved at 125% DPI (iconic -32000 / 1.25).
        assert!(!plausible_geometry(-25600, -25600, 960, 640));
        assert!(!plausible_geometry(-32000, -32000, 160, 28));
        assert!(!plausible_geometry(100, 100, 160, 28));
        assert!(!plausible_geometry(100, 100, 0, 0));
    }
}
