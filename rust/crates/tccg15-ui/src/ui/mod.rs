//! UI state, shell chrome and event routing.

pub mod pages;
pub mod widgets;

use std::time::Instant;

use tccg15_core::curve::CurvePoint;
use tccg15_core::diagnostics::{DiagReport, DiagWindow};
use tccg15_core::history::HistorySample;
use tccg15_core::model::{
    AwccDeviceStats, FanDescriptor, FanRole, ThermalSnapshot,
};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::{AppSettings, CurvePointSetting, ThemePreference};
use tccg15_win::types::*;

use crate::render::{r, Renderer};
use crate::theme::{resolve, Theme, FS_CAPTION, FS_H1, W_BODY, W_MEDIUM, W_SEMI};

pub const RAIL_W: f32 = 78.0;
pub const TITLE_H: f32 = 44.0;
/// Width (DIP) of each of the three custom window buttons.
pub const WINDOW_BUTTON_W: f32 = 46.0;
pub const WINDOW_BUTTON_COUNT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleHit {
    Button(usize),
    Caption,
    None,
}

/// Classify a point (client coordinates, DIP) in the custom title bar.
///
/// This is the single source of truth shared by the renderer's hit rects and
/// the host's `WM_NCHITTEST`: button zones must always win over the caption
/// and resize-border zones. Otherwise a click on a window button is turned
/// into a caption drag or an edge resize and never reaches the client — the
/// "minimize/maximize/close sometimes do nothing" bug, which was worst at
/// 125% / 150% DPI because the old hit test mixed physical pixels with DIP.
pub fn title_bar_hit(width: f32, height: f32, x: f32, y: f32) -> TitleHit {
    if width <= 0.0 || height <= 0.0 || x < 0.0 || x >= width || y < 0.0 || y >= height {
        return TitleHit::None;
    }
    if y >= TITLE_H {
        return TitleHit::None;
    }
    let buttons_left = width - WINDOW_BUTTON_W * WINDOW_BUTTON_COUNT as f32;
    if x >= buttons_left {
        let index = ((x - buttons_left) / WINDOW_BUTTON_W) as usize;
        return if index < WINDOW_BUTTON_COUNT {
            TitleHit::Button(index)
        } else {
            TitleHit::None
        };
    }
    TitleHit::Caption
}

pub const STATUS_H: f32 = 28.0;
pub const PAD: f32 = 26.0;
pub const GAP: f32 = 14.0;
/// Generous hit radius for curve nodes (the drawn node is only ~7 px).
const CURVE_NODE_HIT_RADIUS: f32 = 20.0;
/// Pointer travel (px) before a node that was just added by clicking starts
/// following the cursor. Without it, ordinary click jitter would immediately
/// snap the new node to the cursor's y and throw away the interpolated value.
const CURVE_NEW_NODE_DRAG_THRESHOLD: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Curve,
    History,
    Settings,
    Diagnostics,
}

impl Page {
    pub fn index(self) -> usize {
        match self {
            Page::Overview => 0,
            Page::Curve => 1,
            Page::History => 2,
            Page::Settings => 3,
            Page::Diagnostics => 4,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "概览",
            Page::Curve => "风扇曲线",
            Page::History => "温度历史",
            Page::Settings => "设置",
            Page::Diagnostics => "诊断",
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "实时温度、转速与失效保护",
            Page::Curve => "自定义温度到占空比的映射",
            Page::History => "最近两小时的分层趋势",
            Page::Settings => "阈值、采样、外观与系统集成",
            Page::Diagnostics => "只读自检、遥测证据与报告导出",
        }
    }
    pub fn all() -> [Page; 5] {
        [
            Page::Overview,
            Page::Curve,
            Page::History,
            Page::Settings,
            Page::Diagnostics,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryRange {
    FiveMinutes,
    ThirtyMinutes,
    TwoHours,
}

impl HistoryRange {
    pub fn label(self) -> &'static str {
        match self {
            HistoryRange::FiveMinutes => "5 分钟",
            HistoryRange::ThirtyMinutes => "30 分钟",
            HistoryRange::TwoHours => "2 小时",
        }
    }
    pub fn window_ms(self) -> u64 {
        match self {
            HistoryRange::FiveMinutes => 300_000,
            HistoryRange::ThirtyMinutes => 1_800_000,
            HistoryRange::TwoHours => 7_200_000,
        }
    }
    pub fn required_samples(self) -> usize {
        match self {
            HistoryRange::FiveMinutes => 320,
            HistoryRange::ThirtyMinutes => 1900,
            HistoryRange::TwoHours => 7300,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct UiDiag {
    pub backend: String,
    pub channel_error: Option<String>,
    pub gpu_source: Option<String>,
    pub gpu_error: Option<String>,
    pub fans: Vec<FanDescriptor>,
    pub stats: AwccDeviceStats,
    pub ustt: Option<bool>,
    pub last_error: Option<String>,
    pub tick_count: u64,
    pub stalled: bool,
    pub history_len: usize,
    pub device_name: String,
    pub bios: String,
    pub version: String,
    pub admin: bool,
    pub simulated: bool,
    pub safe_mode: bool,
    pub autostart: bool,
    pub hotkey_label: String,
    pub data_dir: String,
    pub log_dir: String,
    pub uptime_ms: u64,
}

#[derive(Clone, Debug)]
pub enum Action {
    Navigate(Page),
    SetMode(ThermalMode),
    OpenCustomCurve,
    SetTheme(ThemePreference),
    SettingsLive(Box<AppSettings>),
    SettingsCommit(Box<AppSettings>),
    ToggleAutostart(bool),
    RecordHotkey,
    ClearHotkey,
    SetCurveRole(FanRole),
    SetCurveEnabled(bool),
    SetFailSafeEnabled(bool),
    SetTripOnSensorFailure(bool),
    SetMotion(bool),
    ApplyCurve {
        role: FanRole,
        points: Vec<CurvePointSetting>,
        enabled: bool,
    },
    LoadPreset {
        role: FanRole,
        name: String,
    },
    SetRange(HistoryRange),
    ExportCsv,
    ExportSettings,
    ImportSettings,
    OpenDataDir,
    RestartAsAdmin,
    RunDiagnostics,
    ExportDiagnostics,
    SetDiagBaseline,
    SetDiagWindow(DiagWindow),
    Minimize,
    Maximize,
    Close,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderField {
    CpuSpeed,
    GpuSpeed,
    CpuThreshold,
    GpuThreshold,
    TriggerDelay,
    ResetDelay,
    SamplePeriod,
}

#[derive(Clone)]
pub enum HitKind {
    Action(Action),
    Slider(SliderField),
    Curve,
}

struct Hit {
    id: u32,
    rect: crate::render::Rect,
    kind: HitKind,
}

pub struct Ui {
    pub page: Page,
    pub theme_pref: ThemePreference,
    pub system_light: bool,
    pub theme: Theme,
    pub snapshot: ThermalSnapshot,
    pub diag: UiDiag,
    pub settings: AppSettings,
    pub history: Vec<HistorySample>,
    pub range: HistoryRange,
    pub curve_role: FanRole,
    pub curve_points: Vec<CurvePointSetting>,
    pub curve_enabled: bool,
    pub recording_hotkey: bool,
    pub status_left: String,
    pub status_right: String,
    pub toast: Option<(String, Instant)>,
    pub hover: Option<u32>,
    active: Option<(u32, HitKind, f32)>,
    hits: Vec<Hit>,
    next_id: u32,
    pub scroll: f32,
    pub scroll_max: f32,
    pub mouse: (f32, f32),
    pub width: f32,
    pub height: f32,
    pub frame: u64,
    pub maximized: bool,
    pub last_ui_micros: u64,
    drag_curve_node: Option<usize>,
    /// `(index, down_x, down_y)` when the active drag is a node created by
    /// this press; the node only follows the pointer past a small dead zone.
    curve_press: Option<(usize, f32, f32)>,
    pub show_custom_hint: bool,
    /// Time window used by the read-only diagnostics page.
    pub diag_window: DiagWindow,
    /// Report produced by the host from the current snapshot/history window.
    pub diag_report: Option<DiagReport>,
}

impl Ui {
    pub fn new(settings: AppSettings, system_light: bool) -> Self {
        let theme_pref = settings.theme;
        let theme = resolve(theme_pref, system_light);
        let curve_points = settings.cpu_curve.clone();
        Self {
            page: Page::Overview,
            theme_pref,
            system_light,
            theme,
            snapshot: ThermalSnapshot::default(),
            diag: UiDiag::default(),
            curve_enabled: settings.curve_enabled,
            curve_points,
            curve_role: FanRole::Cpu,
            settings,
            history: Vec::new(),
            range: HistoryRange::FiveMinutes,
            recording_hotkey: false,
            status_left: "正在启动…".to_string(),
            status_right: String::new(),
            toast: None,
            hover: None,
            active: None,
            hits: Vec::with_capacity(128),
            next_id: 1,
            scroll: 0.0,
            scroll_max: 0.0,
            mouse: (-1.0, -1.0),
            width: 0.0,
            height: 0.0,
            frame: 0,
            maximized: false,
            last_ui_micros: 0,
            drag_curve_node: None,
            curve_press: None,
            show_custom_hint: false,
            diag_window: DiagWindow::default(),
            diag_report: None,
        }
    }

    pub fn refresh_theme(&mut self) {
        self.theme_pref = self.settings.theme;
        self.theme = resolve(self.theme_pref, self.system_light);
    }

    pub fn set_system_light(&mut self, light: bool) {
        self.system_light = light;
        if self.theme_pref == ThemePreference::System {
            self.theme = resolve(self.theme_pref, light);
        }
    }

    pub fn set_toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }

    pub fn history_need(&self) -> usize {
        match self.page {
            Page::Overview => 320,
            Page::History => self.range.required_samples(),
            Page::Diagnostics => self.diag_window.required_samples(),
            _ => 0,
        }
    }

    pub fn enter_page(&mut self, page: Page) -> Vec<Action> {
        self.page = page;
        self.scroll = 0.0;
        if page == Page::Curve {
            self.load_curve_draft();
        }
        vec![Action::Navigate(page)]
    }

    fn load_curve_draft(&mut self) {
        let points = match self.curve_role {
            FanRole::Gpu => &self.settings.gpu_curve,
            _ => &self.settings.cpu_curve,
        };
        if points.len() >= 2 {
            // Preserve the user's order: non-increasing and duplicate
            // temperatures are editable and survive reload.
            self.curve_points = points.clone();
            return;
        }
        let preset = tccg15_core::curve::preset(&self.settings.curve_preset);
        self.curve_points = preset
            .points
            .iter()
            .map(|p| CurvePointSetting {
                temp_c: p.temp_c,
                speed: p.speed,
            })
            .collect();
    }

    pub fn apply_curve_draft(&mut self) -> Vec<Action> {
        let points = self.curve_points.clone();
        let mut settings = self.settings.clone();
        match self.curve_role {
            FanRole::Gpu => settings.gpu_curve = points.clone(),
            _ => settings.cpu_curve = points.clone(),
        }
        settings.curve_enabled = self.curve_enabled;
        self.settings = settings.clone();
        vec![Action::ApplyCurve {
            role: self.curve_role,
            points,
            enabled: self.curve_enabled,
        }]
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    pub fn render(&mut self, out: &mut Renderer) {
        self.frame += 1;
        self.width = out.width();
        self.height = out.height();
        self.hits.clear();
        self.next_id = 1;

        let palette = self.theme.palette;
        out.clear(palette.field_bottom);
        out.fill_gradient(
            r(0.0, 0.0, self.width, self.height),
            palette.field_top,
            palette.field_bottom,
        );

        self.draw_rail(out);
        self.draw_title_bar(out);
        self.draw_header(out);

        let page_rect = r(PAD + RAIL_W, TITLE_H + 74.0, self.width - RAIL_W - PAD * 2.0, self.height - TITLE_H - STATUS_H - 74.0 - PAD * 0.6);
        match self.page {
            Page::Overview => self.render_overview(out, page_rect),
            Page::Curve => self.render_curve(out, page_rect),
            Page::History => self.render_history(out, page_rect),
            Page::Settings => self.render_settings(out, page_rect),
            Page::Diagnostics => self.render_diagnostics(out, page_rect),
        }

        self.draw_status_bar(out);
        self.draw_toast(out);
    }

    fn hit(&mut self, rect: crate::render::Rect, kind: HitKind) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let hovered = self.mouse.0 >= rect.left
            && self.mouse.0 < rect.right
            && self.mouse.1 >= rect.top
            && self.mouse.1 < rect.bottom;
        if hovered {
            self.hover = Some(id);
        }
        self.hits.push(Hit { id, rect, kind });
        id
    }

    fn is_hover(&self, id: u32) -> bool {
        self.hover == Some(id)
    }

    fn is_active(&self, id: u32) -> bool {
        matches!(&self.active, Some((active, _, _)) if *active == id)
    }

    fn draw_rail(&mut self, out: &mut Renderer) {
        let p = self.theme.palette;
        let rail = r(0.0, 0.0, RAIL_W, self.height);
        out.fill_rect(rail, p.rail);
        out.line(RAIL_W - 0.5, 0.0, RAIL_W - 0.5, self.height, 1.0, p.stroke);

        // Brand mark: a thermal diamond with a hot core.
        let cx = RAIL_W * 0.5;
        let cy = 24.0;
        out.fill_circle(cx, cy, 9.0, p.accent_soft);
        out.stroke_circle(cx, cy, 9.0, 1.2, p.accent);
        out.fill_circle(cx, cy, 3.0, self.theme.mode_color(self.snapshot.mode));

        for (i, page) in Page::all().iter().enumerate() {
            let y = 64.0 + i as f32 * 52.0;
            let rect = r(13.0, y, RAIL_W - 26.0, 44.0);
            let selected = self.page == *page;
            let id = self.hit(rect, HitKind::Action(Action::Navigate(*page)));
            if selected {
                out.fill_rr(rect, 10.0, p.accent_soft);
                out.fill_rr(
                    r(rect.left - 1.0, rect.top + 10.0, 2.5, rect.height() - 20.0),
                    1.2,
                    self.theme.mode_color(self.snapshot.mode),
                );
            } else if self.is_hover(id) {
                out.fill_rr(rect, 10.0, p.hover);
            }
            let color = if selected {
                self.theme.mode_color(self.snapshot.mode)
            } else if self.is_hover(id) {
                p.text
            } else {
                p.text_secondary
            };
            self.draw_nav_icon(out, i, cx, y + 22.0, color);
        }

        // Bottom: health dot.
        let bottom_y = self.height - 46.0;
        let health = self.snapshot.health;
        out.fill_circle(cx, bottom_y, 4.0, self.theme.health_color(health));
    }

    fn draw_nav_icon(&mut self, out: &mut Renderer, index: usize, cx: f32, cy: f32, color: crate::theme::Color) {
        let s = 14.0;
        match index {
            0 => {
                // four cells
                for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let x = cx + dx * 4.5 - 3.0;
                    let y = cy + dy * 4.5 - 3.0;
                    out.stroke_rr(r(x, y, 6.0, 6.0), 1.4, 1.3, color);
                }
            }
            1 => {
                let pts = [
                    (cx - 7.0, cy + 5.0),
                    (cx - 3.0, cy - 2.0),
                    (cx + 1.0, cy + 1.0),
                    (cx + 7.0, cy - 6.0),
                ];
                out.polyline(&pts, 1.5, color);
                out.fill_circle(cx + 7.0, cy - 6.0, 1.6, color);
            }
            2 => {
                let pts = [
                    (cx - 8.0, cy + 5.0),
                    (cx - 4.0, cy - 2.0),
                    (cx, cy + 1.0),
                    (cx + 4.0, cy - 6.0),
                    (cx + 8.0, cy + 4.0),
                ];
                out.polyline(&pts, 1.5, color);
            }
            3 => {
                out.line(cx - 7.0, cy - 4.0, cx + 7.0, cy - 4.0, 1.4, color);
                out.line(cx - 7.0, cy + 4.0, cx + 7.0, cy + 4.0, 1.4, color);
                out.fill_circle(cx - 2.0, cy - 4.0, 2.0, color);
                out.fill_circle(cx + 3.0, cy + 4.0, 2.0, color);
            }
            _ => {
                let pts = [
                    (cx - 8.0, cy),
                    (cx - 4.0, cy),
                    (cx - 1.5, cy - 5.0),
                    (cx + 1.5, cy + 5.0),
                    (cx + 4.0, cy),
                    (cx + 8.0, cy),
                ];
                out.polyline(&pts, 1.5, color);
            }
        }
        let _ = s;
    }

    fn draw_title_bar(&mut self, out: &mut Renderer) {
        let p = self.theme.palette;
        let y0 = 0.0;
        if self.height > TITLE_H + STATUS_H {
            out.line(RAIL_W, TITLE_H - 0.5, self.width, TITLE_H - 0.5, 1.0, p.stroke);
        }
        let x = RAIL_W + 18.0;
        out.text_left(
            "TCC-G15",
            x,
            y0,
            120.0,
            TITLE_H,
            14.0,
            W_SEMI,
            p.text,
        );
        out.text_left(
            "MODERN · RUST",
            x + 78.0,
            y0,
            140.0,
            TITLE_H,
            9.5,
            W_MEDIUM,
            p.text_tertiary,
        );

        // Device / health pill.
        let health = self.snapshot.health;
        let pill_w = 132.0;
        let pill = r(
            self.width - WINDOW_BUTTON_W * WINDOW_BUTTON_COUNT as f32 - pill_w - 18.0,
            11.0,
            pill_w,
            22.0,
        );
        out.fill_rr(pill, 11.0, p.card);
        out.stroke_rr(pill, 11.0, 1.0, p.stroke);
        out.fill_circle(pill.left + 12.0, pill.top + 11.0, 3.5, self.theme.health_color(health));
        out.text_left(
            self.theme.health_text(health),
            pill.left + 21.0,
            pill.top,
            pill_w - 28.0,
            pill.height(),
            10.5,
            W_BODY,
            p.text_secondary,
        );

        // Window buttons: three generous 46×44 DIP targets. `title_bar_hit`
        // exposes exactly the same geometry to the host's WM_NCHITTEST.
        for i in 0..WINDOW_BUTTON_COUNT {
            let bx = self.width - WINDOW_BUTTON_W * WINDOW_BUTTON_COUNT as f32
                + i as f32 * WINDOW_BUTTON_W;
            let rect = r(bx, 0.0, WINDOW_BUTTON_W, TITLE_H);
            let action = match i {
                0 => Action::Minimize,
                1 => Action::Maximize,
                _ => Action::Close,
            };
            let id = self.hit(rect, HitKind::Action(action));
            let hovered = self.is_hover(id);
            let danger_hover = i == 2 && hovered;
            let color = if danger_hover {
                out.fill_rr(rect.inflate(-2.0, -4.0), 8.0, p.danger);
                p.on_accent
            } else if hovered {
                out.fill_rr(rect.inflate(-2.0, -4.0), 8.0, p.hover);
                p.text
            } else {
                p.text_secondary
            };
            let cx = bx + WINDOW_BUTTON_W * 0.5;
            let cy = TITLE_H * 0.5;
            match i {
                0 => out.line(cx - 5.5, cy + 4.0, cx + 5.5, cy + 4.0, 1.4, color),
                1 => {
                    if self.maximized {
                        // Restore icon: two overlapping frames.
                        out.stroke_rr(r(cx - 2.0, cy - 5.5, 7.5, 7.5), 1.6, 1.2, color);
                        out.stroke_rr(r(cx - 4.5, cy - 3.0, 7.5, 7.5), 1.6, 1.2, color);
                    } else {
                        out.stroke_rr(r(cx - 5.0, cy - 5.0, 10.0, 10.0), 1.6, 1.2, color);
                    }
                }
                _ => {
                    out.line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, 1.4, color);
                    out.line(cx + 5.0, cy - 5.0, cx - 5.0, cy + 5.0, 1.4, color);
                }
            }
        }
    }

    fn draw_header(&mut self, out: &mut Renderer) {
        let p = self.theme.palette;
        let x = RAIL_W + PAD;
        let y = TITLE_H + 12.0;
        let w = self.width - RAIL_W - PAD * 2.0;
        out.text_left(
            self.page.title(),
            x,
            y,
            w * 0.55,
            34.0,
            FS_H1,
            W_SEMI,
            p.text,
        );
        out.text_left(
            self.page.subtitle(),
            x,
            y + 32.0,
            w * 0.55,
            18.0,
            FS_CAPTION,
            W_BODY,
            p.text_tertiary,
        );

        // Mode segmented control.
        self.draw_mode_segment(out, x + w - 258.0, y + 2.0, 258.0, 34.0);
    }

    pub(crate) fn draw_mode_segment(
        &mut self,
        out: &mut Renderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let p = self.theme.palette;
        let bg = r(x, y, w, h);
        out.fill_rr(bg, 10.0, p.card);
        out.stroke_rr(bg, 10.0, 1.0, p.stroke);
        let inner_w = (w - 4.0) / 3.0;
        for (i, mode) in [
            ThermalMode::Custom,
            ThermalMode::Balanced,
            ThermalMode::GMode,
        ]
        .iter()
        .enumerate()
        {
            let rect = r(x + 2.0 + i as f32 * inner_w, y + 2.0, inner_w, h - 4.0);
            let action = if *mode == ThermalMode::Custom {
                Action::OpenCustomCurve
            } else {
                Action::SetMode(*mode)
            };
            let id = self.hit(rect, HitKind::Action(action));
            let selected = self.snapshot.mode == *mode;
            if selected {
                out.fill_rr(rect, 8.0, self.theme.mode_color(*mode));
            } else if self.is_hover(id) {
                out.fill_rr(rect, 8.0, p.hover);
            }
            let color = if selected {
                p.on_accent
            } else if self.is_hover(id) {
                p.text
            } else {
                p.text_secondary
            };
            let label = match mode {
                ThermalMode::Custom => "自定义",
                ThermalMode::Balanced => "均衡",
                _ => "G 模式",
            };
            out.text(
                label,
                rect,
                12.0,
                if selected { W_SEMI } else { W_BODY },
                color,
                2,
                false,
            );
        }
    }

    fn draw_status_bar(&mut self, out: &mut Renderer) {
        let p = self.theme.palette;
        let y = self.height - STATUS_H;
        out.line(RAIL_W, y + 0.5, self.width, y + 0.5, 1.0, p.stroke);
        let x = RAIL_W + PAD;
        out.text_left(
            &self.status_left,
            x,
            y,
            self.width - RAIL_W - PAD * 2.0 - 360.0,
            STATUS_H,
            10.5,
            W_BODY,
            p.text_tertiary,
        );
        out.text_right(
            &self.status_right,
            self.width - PAD - 320.0,
            y,
            320.0,
            STATUS_H,
            10.5,
            W_BODY,
            p.text_tertiary,
        );
    }

    fn draw_toast(&mut self, out: &mut Renderer) {
        let Some((message, at)) = &self.toast else {
            return;
        };
        if at.elapsed().as_secs_f32() > 3.0 {
            self.toast = None;
            return;
        }
        let p = self.theme.palette;
        let width = (message.chars().count() as f32 * 8.0 + 32.0).clamp(160.0, 460.0);
        // Bottom-right, just above the status bar so it never covers it.
        let rect = r(
            self.width - width - PAD,
            self.height - STATUS_H - 12.0 - 34.0,
            width,
            34.0,
        );
        out.fill_rr(rect, 10.0, p.card_alt);
        out.stroke_rr(rect, 10.0, 1.0, p.stroke);
        out.fill_rr(r(rect.left, rect.top + 8.0, 3.0, 18.0), 1.5, self.theme.mode_color(self.snapshot.mode));
        out.text_left(
            message,
            rect.left + 14.0,
            rect.top,
            width - 22.0,
            rect.height(),
            11.5,
            W_BODY,
            p.text,
        );
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> Vec<Action> {
        self.mouse = (x, y);
        let mut actions = Vec::new();
        let mut hover = None;
        for hit in &self.hits {
            if x >= hit.rect.left && x < hit.rect.right && y >= hit.rect.top && y < hit.rect.bottom {
                hover = Some(hit.id);
            }
        }
        self.hover = hover;

        if let Some((_, kind, start_x)) = self.active.clone() {
            match kind {
                HitKind::Slider(field) => {
                    let rect = self
                        .hits
                        .iter()
                        .find(|h| matches!(h.kind, HitKind::Slider(f) if f == field))
                        .map(|h| h.rect);
                    if let Some(rect) = rect {
                        if let Some(value) = self.slider_value(field, rect, x) {
                            self.apply_slider(field, value);
                            actions.push(Action::SettingsLive(Box::new(self.settings.clone())));
                        }
                    }
                }
                HitKind::Curve => {
                    if let Some(index) = self.drag_curve_node {
                        let jitter = match self.curve_press {
                            Some((created, x0, y0)) if created == index => {
                                ((x - x0).powi(2) + (y - y0).powi(2)).sqrt()
                            }
                            // An existing node was grabbed: drag at once.
                            _ => f32::INFINITY,
                        };
                        if jitter >= CURVE_NEW_NODE_DRAG_THRESHOLD {
                            self.curve_press = None;
                            if self.drag_curve(index, x, y) {
                                self.sync_curve_draft();
                                actions.push(Action::SettingsLive(Box::new(self.settings.clone())));
                            }
                        }
                    }
                }
                _ => {}
            }
            let _ = start_x;
        }
        actions
    }

    pub fn on_mouse_leave(&mut self) {
        self.hover = None;
        self.mouse = (-1.0, -1.0);
    }

    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32, right: bool) -> Vec<Action> {
        let mut actions = Vec::new();
        if right {
            return self.on_right_click(x, y);
        }
        self.mouse = (x, y);
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|h| x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom)
            .map(|h| (h.id, h.kind.clone(), h.rect));
        let Some((id, kind, rect)) = hit else {
            return actions;
        };
        match kind {
            HitKind::Action(action) => {
                // Immediate actions; sliders and curve are handled below.
                actions.extend(self.run_action(action));
            }
            HitKind::Slider(field) => {
                self.active = Some((id, HitKind::Slider(field), rect.left));
                if let Some(value) = self.slider_value(field, rect, x) {
                    self.apply_slider(field, value);
                    actions.push(Action::SettingsLive(Box::new(self.settings.clone())));
                }
            }
            HitKind::Curve => {
                self.active = Some((id, HitKind::Curve, rect.left));
                let before = self.curve_points.len();
                if let Some(index) = self.curve_hit(x, y, true) {
                    self.drag_curve_node = Some(index);
                    // A click on empty plot space adds a node at the curve's
                    // interpolated value. Keep the press position so tiny
                    // pointer jitter does not drag it off that value; only a
                    // real drag lets the node follow the cursor.
                    self.curve_press = if self.curve_points.len() > before {
                        Some((index, x, y))
                    } else {
                        None
                    };
                } else {
                    self.curve_press = None;
                }
                actions.push(Action::SettingsLive(Box::new(self.settings.clone())));
            }
        }
        actions
    }

    pub fn on_mouse_up(&mut self, _x: f32, _y: f32) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some((_, kind, _)) = self.active.take() {
            match kind {
                HitKind::Slider(_) => {
                    actions.push(Action::SettingsCommit(Box::new(self.settings.clone())));
                }
                HitKind::Curve => {
                    self.drag_curve_node = None;
                    self.curve_press = None;
                    actions.push(Action::SettingsCommit(Box::new(self.settings.clone())));
                }
                _ => {}
            }
        }
        actions
    }

    fn on_right_click(&mut self, x: f32, y: f32) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.page == Page::Curve && self.snapshot.mode == ThermalMode::Custom {
            if let Some(index) = self.curve_hit(x, y, false) {
                if self.curve_points.len() > 2 {
                    self.curve_points.remove(index);
                    self.sync_curve_draft();
                    actions.push(Action::SettingsLive(Box::new(self.settings.clone())));
                }
            }
        }
        actions
    }

    pub fn on_wheel(&mut self, delta: f32) -> bool {
        if !matches!(self.page, Page::Settings | Page::Diagnostics) {
            return false;
        }
        let before = self.scroll;
        self.scroll = (self.scroll - delta * 42.0).clamp(0.0, self.scroll_max);
        (self.scroll - before).abs() > 0.01
    }

    pub fn on_key(&mut self, vk: i32, ctrl: bool) -> Vec<Action> {
        if self.recording_hotkey {
            return Vec::new();
        }
        if ctrl && (0x31..=0x35).contains(&vk) {
            let page = Page::all()[(vk - 0x31) as usize];
            return self.switch_page(page);
        }
        if vk == VK_ESCAPE {
            if self.page == Page::Curve {
                return self.switch_page(Page::Overview);
            }
        }
        Vec::new()
    }

    fn switch_page(&mut self, page: Page) -> Vec<Action> {
        if self.page == page {
            return Vec::new();
        }
        self.page = page;
        self.scroll = 0.0;
        if page == Page::Curve {
            self.load_curve_draft();
        }
        vec![Action::Navigate(page)]
    }

    fn run_action(&mut self, action: Action) -> Vec<Action> {
        match action {
            Action::Navigate(page) => {
                if self.page != page {
                    self.page = page;
                    self.scroll = 0.0;
                    if page == Page::Curve {
                        self.load_curve_draft();
                    }
                }
                vec![Action::Navigate(page)]
            }
            Action::SetMode(mode) => {
                self.settings.mode = mode;
                if mode != ThermalMode::Custom {
                    // Leaving Custom: stop any edit in progress so the
                    // read-only firmware view cannot mutate the draft.
                    self.drag_curve_node = None;
                    self.curve_press = None;
                    self.active = None;
                }
                vec![Action::SetMode(mode)]
            }
            Action::OpenCustomCurve => {
                self.page = Page::Curve;
                self.show_custom_hint = true;
                self.drag_curve_node = None;
                self.curve_press = None;
                self.active = None;
                self.load_curve_draft();
                self.curve_enabled = true;
                self.settings.curve_enabled = true;
                self.sync_curve_draft();
                vec![
                    Action::OpenCustomCurve,
                    Action::SettingsLive(Box::new(self.settings.clone())),
                ]
            }
            Action::SetTheme(pref) => {
                self.settings.theme = pref;
                self.theme_pref = pref;
                self.theme = resolve(pref, self.system_light);
                vec![
                    Action::SetTheme(pref),
                    Action::SettingsCommit(Box::new(self.settings.clone())),
                ]
            }
            Action::SetCurveRole(role) => {
                self.curve_role = role;
                self.load_curve_draft();
                vec![Action::SetCurveRole(role)]
            }
            Action::LoadPreset { role, name } => {
                self.curve_role = role;
                self.curve_points = tccg15_core::curve::preset(&name)
                    .points
                    .iter()
                    .map(|p| CurvePointSetting {
                        temp_c: p.temp_c,
                        speed: p.speed,
                    })
                    .collect();
                self.sync_curve_draft();
                vec![
                    Action::LoadPreset { role, name },
                    Action::SettingsLive(Box::new(self.settings.clone())),
                ]
            }
            Action::SetRange(range) => {
                self.range = range;
                vec![Action::SetRange(range)]
            }
            Action::SetDiagWindow(window) => {
                self.diag_window = window;
                self.scroll = 0.0;
                vec![Action::SetDiagWindow(window)]
            }
            Action::SetCurveEnabled(value) => {
                self.curve_enabled = value;
                self.settings.curve_enabled = value;
                vec![
                    Action::SetCurveEnabled(value),
                    Action::SettingsLive(Box::new(self.settings.clone())),
                ]
            }
            Action::SetFailSafeEnabled(value) => {
                self.settings.fail_safe_enabled = value;
                vec![
                    Action::SetFailSafeEnabled(value),
                    Action::SettingsCommit(Box::new(self.settings.clone())),
                ]
            }
            Action::SetTripOnSensorFailure(value) => {
                self.settings.trip_on_sensor_failure = value;
                vec![
                    Action::SetTripOnSensorFailure(value),
                    Action::SettingsCommit(Box::new(self.settings.clone())),
                ]
            }
            Action::SetMotion(value) => {
                self.settings.motion_enabled = value;
                vec![
                    Action::SetMotion(value),
                    Action::SettingsCommit(Box::new(self.settings.clone())),
                ]
            }
            Action::ToggleAutostart(value) => {
                self.diag.autostart = value;
                vec![Action::ToggleAutostart(value)]
            }
            other => vec![other],
        }
    }

    // ------------------------------------------------------------------
    // Curve editing helpers
    // ------------------------------------------------------------------

    /// Copy the editable draft into the settings object immediately. The host
    /// forwards SettingsLive to the engine, so the fan follows the edited curve
    /// without waiting for the "应用曲线" button.
    fn sync_curve_draft(&mut self) {
        let points = self.curve_points.clone();
        match self.curve_role {
            FanRole::Gpu => self.settings.gpu_curve = points,
            _ => self.settings.cpu_curve = points,
        }
    }

    fn curve_plot(&self) -> crate::render::Rect {
        let page = self.page_rect();
        let left_w = page.width() * 0.62 - GAP;
        r(page.left + 18.0, page.top + 70.0, left_w - 36.0, page.height() - 190.0)
    }

    fn curve_hit(&mut self, x: f32, y: f32, create: bool) -> Option<usize> {
        let plot = self.curve_plot();
        let mut nearest: Option<(usize, f32)> = None;
        for (i, p) in self.curve_points.iter().enumerate() {
            let px = temp_to_x(plot, p.temp_c);
            let py = speed_to_y(plot, p.speed);
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            if d < CURVE_NODE_HIT_RADIUS && nearest.map(|(_, best)| d < best).unwrap_or(true) {
                nearest = Some((i, d));
            }
        }
        if nearest.is_some() {
            return nearest.map(|(i, _)| i);
        }
        if create && self.snapshot.mode == ThermalMode::Custom && plot.contains(x, y) {
            let temp = (x_to_temp(plot, x) / 5.0).round() as i32 * 5;
            let speed = (y_to_speed(plot, y) / 5.0).round() as i32 * 5;
            let temp = temp.clamp(35, 100);
            let speed = speed.clamp(0, 100);
            let firmware = (speed as f32 * 255.0 / 100.0).round() as i32;
            let index = self.insert_curve_point(temp, firmware);
            self.sync_curve_draft();
            return Some(index);
        }
        None
    }

    /// Insert a newly clicked node into the draft and return its index.
    ///
    /// The draft keeps the user's order (nodes may be dragged past each other),
    /// but a *new* node is placed where the drawn polyline can actually turn at
    /// it: between the two temperature neighbours, or next to the boundary
    /// node when it extends the curve. Appending at the end made the polyline
    /// walk back from the last node to the new one (an extra line crossing the
    /// chart).
    ///
    /// Between two nodes the default speed is the curve's value at the clicked
    /// temperature (linear interpolation of those two neighbours, rounded the
    /// same way as the engine), so merely adding a node does not change the
    /// shape of the curve. Outside the current temperature range there is no
    /// pair to interpolate between, so the clicked speed is used.
    fn insert_curve_point(&mut self, temp: i32, click_speed: i32) -> usize {
        let points = &self.curve_points;

        // Strict neighbours in temperature order. Ties keep the later index,
        // matching `FanCurve::new` where the last duplicate temperature wins.
        let mut below: Option<(i32, usize)> = None;
        let mut above: Option<(i32, usize)> = None;
        let mut equal: Option<usize> = None;
        for (i, p) in points.iter().enumerate() {
            if p.temp_c < temp {
                if below.map(|(t, _)| p.temp_c >= t).unwrap_or(true) {
                    below = Some((p.temp_c, i));
                }
            } else if p.temp_c > temp {
                if above.map(|(t, _)| p.temp_c <= t).unwrap_or(true) {
                    above = Some((p.temp_c, i));
                }
            } else {
                equal = Some(i);
            }
        }

        let (index, speed) = if let Some(i) = equal {
            // Same temperature as an existing node: the engine lets the later
            // duplicate win, so put the new node right after it.
            (i + 1, click_speed)
        } else if let (Some((lo_t, lo_i)), Some((hi_t, hi_i))) = (below, above) {
            let lo = points[lo_i];
            let hi = points[hi_i];
            let span = hi_t - lo_t;
            let value = if span > 0 {
                let t = (temp - lo_t) as f64 / span as f64;
                lo.speed as f64 + (hi.speed - lo.speed) as f64 * t
            } else {
                hi.speed as f64
            };
            let rounded = if value >= 0.0 {
                (value + 0.5).floor() as i32
            } else {
                (value - 0.5).ceil() as i32
            };
            (lo_i.max(hi_i), rounded.clamp(0, 255))
        } else if let Some((_, boundary)) = above {
            // Below the coldest node: extend on the outside of the polyline.
            let index = if boundary == 0 { 0 } else { boundary + 1 };
            (index, click_speed)
        } else if let Some((_, boundary)) = below {
            // Above the hottest node.
            let index = if boundary == 0 { 0 } else { boundary + 1 };
            (index, click_speed)
        } else {
            (0, click_speed)
        };

        self.curve_points.insert(
            index.min(self.curve_points.len()),
            CurvePointSetting {
                temp_c: temp,
                speed,
            },
        );
        index
    }

    fn drag_curve(&mut self, index: usize, x: f32, y: f32) -> bool {
        // Balanced / G mode are firmware-controlled: the custom draft is not
        // active there and must not be edited behind the read-only notice.
        if self.snapshot.mode != ThermalMode::Custom {
            return false;
        }
        let plot = self.curve_plot();
        let temp = (x_to_temp(plot, x) / 5.0).round() as i32 * 5;
        let speed = (y_to_speed(plot, y) / 5.0).round() as i32 * 5;
        let firmware = (speed.clamp(0, 100) as f32 * 255.0 / 100.0).round() as i32;
        let temp = temp.clamp(35, 100);
        let Some(point) = self.curve_points.get_mut(index) else {
            return false;
        };
        let changed = point.speed != firmware || point.temp_c != temp;
        point.speed = firmware;
        point.temp_c = temp;
        changed
    }

    pub(crate) fn page_rect(&self) -> crate::render::Rect {
        r(
            RAIL_W + PAD,
            TITLE_H + 74.0,
            self.width - RAIL_W - PAD * 2.0,
            self.height - TITLE_H - STATUS_H - 74.0 - PAD * 0.6,
        )
    }

    // Slider plumbing ---------------------------------------------------

    fn slider_value(
        &self,
        field: SliderField,
        rect: crate::render::Rect,
        x: f32,
    ) -> Option<i32> {
        let (min, max, step) = slider_spec(field);
        let t = ((x - rect.left) / rect.width()).clamp(0.0, 1.0);
        let raw = min as f32 + t * (max - min) as f32;
        let stepped = ((raw / step as f32).round() as i32) * step;
        Some(stepped.clamp(min, max))
    }

    fn apply_slider(&mut self, field: SliderField, value: i32) {
        match field {
            SliderField::CpuSpeed => self.settings.cpu_fan_speed = value,
            SliderField::GpuSpeed => self.settings.gpu_fan_speed = value,
            SliderField::CpuThreshold => self.settings.cpu_threshold_c = value,
            SliderField::GpuThreshold => self.settings.gpu_threshold_c = value,
            SliderField::TriggerDelay => self.settings.trigger_delay_seconds = value,
            SliderField::ResetDelay => self.settings.reset_delay_seconds = value,
            SliderField::SamplePeriod => self.settings.sample_period_ms = value,
        }
    }
}

pub fn slider_spec(field: SliderField) -> (i32, i32, i32) {
    match field {
        SliderField::CpuSpeed | SliderField::GpuSpeed => (0, 255, 5),
        SliderField::CpuThreshold => (60, 100, 1),
        SliderField::GpuThreshold => (60, 95, 1),
        SliderField::TriggerDelay => (3, 30, 1),
        SliderField::ResetDelay => (10, 300, 10),
        SliderField::SamplePeriod => (500, 5000, 250),
    }
}

pub fn temp_to_x(plot: crate::render::Rect, temp_c: i32) -> f32 {
    plot.left + (temp_c.clamp(35, 100) - 35) as f32 / 65.0 * plot.width()
}

pub fn x_to_temp(plot: crate::render::Rect, x: f32) -> f32 {
    35.0 + ((x - plot.left) / plot.width()) * 65.0
}

pub fn speed_to_y(plot: crate::render::Rect, firmware: i32) -> f32 {
    let pct = firmware as f32 / 255.0;
    plot.bottom - pct * plot.height()
}

pub fn y_to_speed(plot: crate::render::Rect, y: f32) -> f32 {
    ((plot.bottom - y) / plot.height()) * 100.0
}

#[allow(dead_code)]
fn curve_point_from(p: &CurvePoint) -> CurvePointSetting {
    CurvePointSetting {
        temp_c: p.temp_c,
        speed: p.speed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_node_hit_area_is_generous() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.curve_points = vec![CurvePointSetting {
            temp_c: 70,
            speed: 150,
        }];
        let plot = ui.curve_plot();
        let x = temp_to_x(plot, 70);
        let y = speed_to_y(plot, 150);
        // The old 12 px radius missed this; the new 20 px radius catches it.
        assert_eq!(ui.curve_hit(x + 18.0, y, false), Some(0));
        assert_eq!(ui.curve_hit(x + 22.0, y, false), None);
    }

    #[test]
    fn dragging_curve_updates_settings_live() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.curve_points = vec![CurvePointSetting {
            temp_c: 70,
            speed: 150,
        }];
        ui.settings.cpu_curve = ui.curve_points.clone();
        ui.curve_enabled = true;
        ui.settings.curve_enabled = true;
        let plot = ui.curve_plot();
        let x = temp_to_x(plot, 60);
        let y = speed_to_y(plot, 128);
        ui.active = Some((99, HitKind::Curve, 0.0));
        ui.drag_curve_node = Some(0);
        let actions = ui.on_mouse_move(x, y);
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::SettingsLive(_))));
        assert_eq!(ui.curve_points[0].temp_c, 60);
        assert_eq!(ui.settings.cpu_curve[0].temp_c, 60);
    }

    #[test]
    fn adding_node_between_two_nodes_interpolates_and_bends_the_polyline() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.curve_points = vec![
            CurvePointSetting {
                temp_c: 40,
                speed: 40,
            },
            CurvePointSetting {
                temp_c: 60,
                speed: 120,
            },
            CurvePointSetting {
                temp_c: 80,
                speed: 200,
            },
        ];
        ui.sync_curve_draft();
        let plot = ui.curve_plot();
        // Click between 40℃/40 and 60℃/120 at 50℃, deliberately far below the
        // drawn line: the new node must take the line's value (80), not the
        // cursor's y (25% ≈ 64).
        let x = temp_to_x(plot, 50);
        let y = speed_to_y(plot, 64);
        let index = ui.curve_hit(x, y, true).expect("click inside plot adds a node");
        assert_eq!(index, 1);
        assert_eq!(
            ui.curve_points.iter().map(|p| p.temp_c).collect::<Vec<_>>(),
            vec![40, 50, 60, 80]
        );
        assert_eq!(ui.curve_points[1].temp_c, 50);
        assert_eq!(ui.curve_points[1].speed, 80);
        // The order preserved by the draft is the order the editor draws, so
        // the polyline turns at the new node; settings received the same draft.
        assert_eq!(ui.settings.cpu_curve[1].temp_c, 50);
        assert_eq!(ui.settings.cpu_curve[1].speed, 80);
    }

    #[test]
    fn adding_node_between_uneven_neighbours_keeps_the_curve_shape() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        // Intentionally non-increasing order: the user crossed two nodes
        // earlier, and the editor keeps that order.
        ui.curve_points = vec![
            CurvePointSetting {
                temp_c: 80,
                speed: 200,
            },
            CurvePointSetting {
                temp_c: 40,
                speed: 40,
            },
            CurvePointSetting {
                temp_c: 60,
                speed: 120,
            },
        ];
        let plot = ui.curve_plot();
        // 55℃ lies between 40℃/40 and 60℃/120 → 40 + (120-40)*15/20 = 100.
        let x = temp_to_x(plot, 55);
        let y = speed_to_y(plot, 255);
        let index = ui.curve_hit(x, y, true).unwrap();
        assert_eq!(ui.curve_points[index].temp_c, 55);
        assert_eq!(ui.curve_points[index].speed, 100);
        // Inserted between its two bracketing neighbours in the user's order
        // (40℃ at index 1, 60℃ at index 2), not appended at the end.
        assert_eq!(index, 2);
        assert_eq!(
            ui.curve_points.iter().map(|p| p.temp_c).collect::<Vec<_>>(),
            vec![80, 40, 55, 60]
        );
    }

    #[test]
    fn adding_node_outside_the_range_uses_the_clicked_speed() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.curve_points = vec![
            CurvePointSetting {
                temp_c: 50,
                speed: 60,
            },
            CurvePointSetting {
                temp_c: 70,
                speed: 140,
            },
            CurvePointSetting {
                temp_c: 90,
                speed: 255,
            },
        ];
        let plot = ui.curve_plot();
        // Colder than every node: inserted at the front, speed from the click
        // (25% → 64 firmware units) because there is no bracketing pair.
        let x = temp_to_x(plot, 35);
        let y = speed_to_y(plot, 64);
        let index = ui.curve_hit(x, y, true).unwrap();
        assert_eq!(index, 0);
        assert_eq!(ui.curve_points[0].temp_c, 35);
        assert_eq!(ui.curve_points[0].speed, 64);
        // Hotter than every node: appended at the end with the clicked speed.
        let x = temp_to_x(plot, 95);
        let y = speed_to_y(plot, 128);
        let index = ui.curve_hit(x, y, true).unwrap();
        assert_eq!(index, 4);
        assert_eq!(ui.curve_points[4].temp_c, 95);
        assert_eq!(ui.curve_points[4].speed, 128);
        assert_eq!(
            ui.curve_points.iter().map(|p| p.temp_c).collect::<Vec<_>>(),
            vec![35, 50, 70, 90, 95]
        );
    }

    #[test]
    fn new_node_keeps_interpolated_value_on_click_jitter_and_follows_a_real_drag() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.snapshot.mode = ThermalMode::Custom;
        ui.curve_points = vec![
            CurvePointSetting {
                temp_c: 40,
                speed: 40,
            },
            CurvePointSetting {
                temp_c: 60,
                speed: 120,
            },
            CurvePointSetting {
                temp_c: 80,
                speed: 200,
            },
        ];
        ui.sync_curve_draft();
        let plot = ui.curve_plot();
        // Same hit area the renderer registers for the editor.
        ui.hits.push(Hit {
            id: 1,
            rect: crate::ui::pages::curve_hit_rect(plot),
            kind: HitKind::Curve,
        });
        let x = temp_to_x(plot, 50);
        let y = speed_to_y(plot, 64);
        let actions = ui.on_mouse_down(x, y, false);
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::SettingsLive(_))));
        assert_eq!(ui.curve_points.len(), 4);
        assert_eq!(ui.curve_points[1].temp_c, 50);
        assert_eq!(ui.curve_points[1].speed, 80);
        // Ordinary 2 px click jitter must not move the freshly added node.
        ui.on_mouse_move(x + 1.0, y + 2.0);
        assert_eq!(ui.curve_points[1].temp_c, 50);
        assert_eq!(ui.curve_points[1].speed, 80);
        // A real drag makes the node follow the pointer (55℃, snapped 80% →
        // firmware 204).
        let nx = temp_to_x(plot, 55);
        let ny = speed_to_y(plot, 200);
        let actions = ui.on_mouse_move(nx, ny);
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::SettingsLive(_))));
        assert_eq!(ui.curve_points[1].temp_c, 55);
        assert_eq!(ui.curve_points[1].speed, 204);
        // Releasing still commits the edited draft.
        let actions = ui.on_mouse_up(nx, ny);
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::SettingsCommit(_))));
        assert!(ui.curve_press.is_none());
        assert!(ui.drag_curve_node.is_none());
    }

    #[test]
    fn balanced_mode_is_read_only_for_the_custom_curve() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.snapshot.mode = ThermalMode::Balanced;
        ui.settings.mode = ThermalMode::Balanced;
        ui.curve_points = vec![
            CurvePointSetting {
                temp_c: 50,
                speed: 60,
            },
            CurvePointSetting {
                temp_c: 70,
                speed: 140,
            },
            CurvePointSetting {
                temp_c: 90,
                speed: 255,
            },
        ];
        ui.sync_curve_draft();
        let before = ui.curve_points.clone();
        let plot = ui.curve_plot();
        // Clicking empty plot space must not add a node in a firmware mode.
        let x = temp_to_x(plot, 60);
        let y = speed_to_y(plot, 128);
        assert_eq!(ui.curve_hit(x, y, true), None);
        assert_eq!(ui.curve_points, before);
        // Right click near a node must not delete it.
        let nx = temp_to_x(plot, 70);
        let ny = speed_to_y(plot, 140);
        assert!(ui.on_right_click(nx, ny).is_empty());
        assert_eq!(ui.curve_points, before);
        // Dragging must not edit the draft behind the read-only notice.
        assert!(!ui.drag_curve(0, temp_to_x(plot, 60), speed_to_y(plot, 200)));
        assert_eq!(ui.curve_points, before);
        // The custom curve is still stored and comes back when Custom is
        // entered again.
        let actions = ui.run_action(Action::OpenCustomCurve);
        assert!(matches!(actions[0], Action::OpenCustomCurve));
        assert_eq!(ui.page, Page::Curve);
        assert_eq!(ui.curve_points, before);
        assert!(ui.curve_enabled);
    }

    #[test]
    fn leaving_custom_mode_drops_the_active_curve_drag() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        ui.page = Page::Curve;
        ui.drag_curve_node = Some(0);
        ui.active = Some((1, HitKind::Curve, 0.0));
        let actions = ui.run_action(Action::SetMode(ThermalMode::Balanced));
        assert!(matches!(
            actions.as_slice(),
            [Action::SetMode(ThermalMode::Balanced)]
        ));
        assert!(ui.drag_curve_node.is_none());
        assert!(ui.active.is_none());
        assert_eq!(ui.settings.mode, ThermalMode::Balanced);
    }

    #[test]
    fn diagnostics_window_drives_history_need_and_action() {
        let mut ui = Ui::new(AppSettings::default(), false);
        assert_eq!(ui.diag_window, DiagWindow::FiveMinutes);
        // Overview asks for its 5-minute sparkline window.
        assert_eq!(ui.history_need(), 320);
        ui.enter_page(Page::Diagnostics);
        assert_eq!(
            ui.history_need(),
            DiagWindow::FiveMinutes.required_samples()
        );
        let actions = ui.run_action(Action::SetDiagWindow(DiagWindow::FifteenMinutes));
        assert_eq!(ui.diag_window, DiagWindow::FifteenMinutes);
        assert!(matches!(
            actions.as_slice(),
            [Action::SetDiagWindow(DiagWindow::FifteenMinutes)]
        ));
        assert_eq!(
            ui.history_need(),
            DiagWindow::FifteenMinutes.required_samples()
        );
        assert_eq!(DiagWindow::OneMinute.window_ms(), 60_000);
        assert_eq!(DiagWindow::FifteenMinutes.window_ms(), 900_000);
    }

    #[test]
    fn title_bar_hit_puts_buttons_before_caption_and_resize_zones() {
        // 960 DIP wide window: buttons occupy [822, 960) × [0, 44).
        assert_eq!(title_bar_hit(960.0, 640.0, 821.9, 10.0), TitleHit::Caption);
        assert_eq!(title_bar_hit(960.0, 640.0, 822.0, 10.0), TitleHit::Button(0));
        assert_eq!(title_bar_hit(960.0, 640.0, 867.9, 10.0), TitleHit::Button(0));
        assert_eq!(title_bar_hit(960.0, 640.0, 868.0, 10.0), TitleHit::Button(1));
        assert_eq!(title_bar_hit(960.0, 640.0, 914.0, 10.0), TitleHit::Button(2));
        assert_eq!(title_bar_hit(960.0, 640.0, 959.9, 43.9), TitleHit::Button(2));
        // Below the title bar is client area (page content).
        assert_eq!(title_bar_hit(960.0, 640.0, 900.0, 44.0), TitleHit::None);
        assert_eq!(title_bar_hit(960.0, 640.0, 100.0, 44.0), TitleHit::None);
        // Top-left of the title bar is the caption drag zone.
        assert_eq!(title_bar_hit(960.0, 640.0, 80.0, 10.0), TitleHit::Caption);
        // Out-of-window points classify as None.
        assert_eq!(title_bar_hit(960.0, 640.0, -1.0, 10.0), TitleHit::None);
        assert_eq!(title_bar_hit(960.0, 640.0, 960.0, 10.0), TitleHit::None);
    }

    #[test]
    fn wheel_at_bottom_does_not_bounce_or_jitter() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.page = Page::Settings;
        ui.scroll_max = 600.0;
        for _ in 0..30 {
            ui.on_wheel(-1.0);
        }
        assert_eq!(ui.scroll, 600.0);
        // Already at the bottom: further wheel-down must be a no-op, not a
        // jump back up (the old bug fed scroll_max back into the content y).
        assert!(!ui.on_wheel(-1.0));
        assert_eq!(ui.scroll, 600.0);
        // Scrolling up still works as usual.
        assert!(ui.on_wheel(1.0));
        assert_eq!(ui.scroll, 558.0);
        // The diagnostics page shares the same handler and limit behaviour.
        ui.page = Page::Diagnostics;
        ui.scroll = 190.0;
        ui.scroll_max = 200.0;
        assert!(ui.on_wheel(-1.0));
        assert_eq!(ui.scroll, 200.0);
        assert!(!ui.on_wheel(-1.0));
        assert_eq!(ui.scroll, 200.0);
    }

    #[test]
    fn custom_mode_action_enables_curve_and_opens_editor() {
        let mut ui = Ui::new(AppSettings::default(), false);
        ui.width = 1000.0;
        ui.height = 700.0;
        let actions = ui.run_action(Action::OpenCustomCurve);
        assert_eq!(ui.page, Page::Curve);
        assert!(ui.curve_enabled);
        assert!(ui.settings.curve_enabled);
        assert!(ui.settings.cpu_curve.len() >= 2);
        assert!(matches!(actions[0], Action::OpenCustomCurve));
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::SettingsLive(_))));
    }
}
