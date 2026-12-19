//! Application settings: model, defaults, normalization, legacy migration,
//! JSON persistence and conversions to runtime types.

use crate::curve::{self, CurvePoint, FanCurve, PRESET_NAMES};
use crate::json::{self, Json, JsonWriter};
use crate::model::FanRole;
use crate::protocol::ThermalMode;
use crate::safety::FailSafeOptions;

pub const CURRENT_SCHEMA_VERSION: i32 = 1;
pub const MIN_SAMPLE_PERIOD_MS: i32 = 500;
pub const MAX_SAMPLE_PERIOD_MS: i32 = 5000;
pub const MIN_THRESHOLD_C: i32 = 50;
pub const MAX_CPU_THRESHOLD_C: i32 = 100;
pub const MAX_GPU_THRESHOLD_C: i32 = 95;
pub const MIN_TRIGGER_DELAY_SECONDS: i32 = 3;
pub const MAX_TRIGGER_DELAY_SECONDS: i32 = 30;
pub const MIN_RESET_DELAY_SECONDS: i32 = 10;
pub const MAX_RESET_DELAY_SECONDS: i32 = 300;
pub const CURVE_TEMP_MIN_C: i32 = 20;
pub const CURVE_TEMP_MAX_C: i32 = 105;
pub const DEFAULT_HOTKEY_VK: i32 = 0x80; // F17 / Dell G key

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn name(self) -> &'static str {
        match self {
            ThemePreference::System => "System",
            ThemePreference::Light => "Light",
            ThemePreference::Dark => "Dark",
        }
    }
    pub fn is_defined(value: i64) -> bool {
        matches!(value, 0..=2)
    }
    pub fn from_raw(value: i64) -> Option<Self> {
        match value {
            0 => Some(ThemePreference::System),
            1 => Some(ThemePreference::Light),
            2 => Some(ThemePreference::Dark),
            _ => None,
        }
    }
    pub fn parse_tolerant(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "light" => ThemePreference::Light,
            "dark" => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CurvePointSetting {
    pub temp_c: i32,
    pub speed: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub schema_version: i32,
    pub mode: ThermalMode,
    pub cpu_fan_speed: i32,
    pub gpu_fan_speed: i32,
    pub fail_safe_enabled: bool,
    pub cpu_threshold_c: i32,
    pub gpu_threshold_c: i32,
    pub trigger_delay_seconds: i32,
    pub reset_delay_seconds: i32,
    pub trip_on_sensor_failure: bool,
    pub notify_on_fail_safe: bool,
    pub minimize_on_close: Option<bool>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_width: Option<i32>,
    pub window_height: Option<i32>,
    pub theme: ThemePreference,
    pub sample_period_ms: i32,
    pub history_enabled: bool,
    pub hot_key_vk: i32,
    pub hot_key_modifiers: i32,
    pub hot_key_enabled: bool,
    pub glass_enabled: bool,
    pub motion_enabled: bool,
    pub curve_enabled: bool,
    pub cpu_curve: Vec<CurvePointSetting>,
    pub gpu_curve: Vec<CurvePointSetting>,
    pub curve_preset: String,
    pub migration_source: Option<String>,
    pub legacy_task_noticed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            mode: ThermalMode::Balanced,
            cpu_fan_speed: 60,
            gpu_fan_speed: 60,
            fail_safe_enabled: true,
            cpu_threshold_c: 95,
            gpu_threshold_c: 85,
            trigger_delay_seconds: 8,
            reset_delay_seconds: 60,
            trip_on_sensor_failure: true,
            notify_on_fail_safe: true,
            minimize_on_close: None,
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            theme: ThemePreference::System,
            sample_period_ms: 1000,
            history_enabled: true,
            hot_key_vk: DEFAULT_HOTKEY_VK,
            hot_key_modifiers: 0,
            hot_key_enabled: true,
            glass_enabled: false,
            motion_enabled: true,
            curve_enabled: false,
            cpu_curve: Vec::new(),
            gpu_curve: Vec::new(),
            curve_preset: "均衡".to_string(),
            migration_source: None,
            legacy_task_noticed: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsIssue {
    pub field: String,
    pub message: String,
}

impl SettingsIssue {
    pub fn new(field: &str, message: impl Into<String>) -> Self {
        Self {
            field: field.to_string(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizationResult {
    pub settings: AppSettings,
    pub issues: Vec<SettingsIssue>,
}

fn clamp_with_issue(
    value: i32,
    min: i32,
    max: i32,
    field: &str,
    issues: &mut Vec<SettingsIssue>,
) -> i32 {
    if value < min || value > max {
        let clamped = value.clamp(min, max);
        issues.push(SettingsIssue::new(
            field,
            format!("阈值 {} ℃ 越界,夹取为 {} ℃。", value, clamped),
        ));
        clamped
    } else {
        value
    }
}

pub fn normalize(input: AppSettings) -> NormalizationResult {
    let mut issues = Vec::new();
    let mut s = input;

    if s.schema_version <= 0 || s.schema_version > CURRENT_SCHEMA_VERSION {
        issues.push(SettingsIssue::new(
            "SchemaVersion",
            format!("未知 schema {},按当前版本处理。", s.schema_version),
        ));
        s.schema_version = CURRENT_SCHEMA_VERSION;
    }

    if !s.mode.is_user_selectable() {
        issues.push(SettingsIssue::new(
            "Mode",
            format!("模式 {} 不是用户可选值,回退 Balanced。", s.mode.name()),
        ));
        s.mode = ThermalMode::Balanced;
    }

    if s.cpu_fan_speed < 0 || s.cpu_fan_speed > 255 {
        issues.push(SettingsIssue::new(
            "CpuFanSpeed",
            format!(
                "转速 {} 越界,夹取为 {}。",
                s.cpu_fan_speed,
                s.cpu_fan_speed.clamp(0, 255)
            ),
        ));
        s.cpu_fan_speed = s.cpu_fan_speed.clamp(0, 255);
    }
    if s.gpu_fan_speed < 0 || s.gpu_fan_speed > 255 {
        issues.push(SettingsIssue::new(
            "GpuFanSpeed",
            format!(
                "转速 {} 越界,夹取为 {}。",
                s.gpu_fan_speed,
                s.gpu_fan_speed.clamp(0, 255)
            ),
        ));
        s.gpu_fan_speed = s.gpu_fan_speed.clamp(0, 255);
    }

    s.cpu_threshold_c = clamp_with_issue(
        s.cpu_threshold_c,
        MIN_THRESHOLD_C,
        MAX_CPU_THRESHOLD_C,
        "CpuThresholdC",
        &mut issues,
    );
    s.gpu_threshold_c = clamp_with_issue(
        s.gpu_threshold_c,
        MIN_THRESHOLD_C,
        MAX_GPU_THRESHOLD_C,
        "GpuThresholdC",
        &mut issues,
    );

    if s.sample_period_ms < MIN_SAMPLE_PERIOD_MS || s.sample_period_ms > MAX_SAMPLE_PERIOD_MS {
        issues.push(SettingsIssue::new(
            "SamplePeriodMs",
            format!("采样周期 {} ms 越界,已夹取。", s.sample_period_ms),
        ));
        s.sample_period_ms = s.sample_period_ms.clamp(MIN_SAMPLE_PERIOD_MS, MAX_SAMPLE_PERIOD_MS);
    }

    if s.hot_key_vk < 0x01 || s.hot_key_vk > 0xFE {
        issues.push(SettingsIssue::new(
            "HotKeyVk",
            format!("热键 0x{:02X} 非法,回退 F17(0x80)。", s.hot_key_vk),
        ));
        s.hot_key_vk = DEFAULT_HOTKEY_VK;
    }
    if !(0..=15).contains(&s.hot_key_modifiers) {
        issues.push(SettingsIssue::new(
            "HotKeyModifiers",
            format!("修饰键掩码 {} 越界,已清零。", s.hot_key_modifiers),
        ));
        s.hot_key_modifiers = 0;
    }

    if s.trigger_delay_seconds < MIN_TRIGGER_DELAY_SECONDS
        || s.trigger_delay_seconds > MAX_TRIGGER_DELAY_SECONDS
    {
        issues.push(SettingsIssue::new(
            "TriggerDelaySeconds",
            format!("触发时长 {} s 越界,已夹取。", s.trigger_delay_seconds),
        ));
        s.trigger_delay_seconds = s
            .trigger_delay_seconds
            .clamp(MIN_TRIGGER_DELAY_SECONDS, MAX_TRIGGER_DELAY_SECONDS);
    }
    if s.reset_delay_seconds < MIN_RESET_DELAY_SECONDS
        || s.reset_delay_seconds > MAX_RESET_DELAY_SECONDS
    {
        issues.push(SettingsIssue::new(
            "ResetDelaySeconds",
            format!("复位延迟 {} s 越界,已夹取。", s.reset_delay_seconds),
        ));
        s.reset_delay_seconds = s
            .reset_delay_seconds
            .clamp(MIN_RESET_DELAY_SECONDS, MAX_RESET_DELAY_SECONDS);
    }

    if let Some(w) = s.window_width {
        if w < 640 || w > 7680 {
            issues.push(SettingsIssue::new(
                "WindowWidth",
                format!("窗口宽度 {} 不合理,改为居中默认。", w),
            ));
            s.window_width = None;
        }
    }
    if let Some(h) = s.window_height {
        if h < 480 || h > 4320 {
            issues.push(SettingsIssue::new(
                "WindowHeight",
                format!("窗口高度 {} 不合理,改为居中默认。", h),
            ));
            s.window_height = None;
        }
    }
    if let Some(x) = s.window_x {
        if x < -20000 || x > 20000 {
            issues.push(SettingsIssue::new(
                "WindowX",
                format!("窗口 X={} 越界,改为居中。", x),
            ));
            s.window_x = None;
        }
    }
    if let Some(y) = s.window_y {
        if y < -20000 || y > 20000 {
            issues.push(SettingsIssue::new(
                "WindowY",
                format!("窗口 Y={} 越界,改为居中。", y),
            ));
            s.window_y = None;
        }
    }

    if !PRESET_NAMES.contains(&s.curve_preset.as_str()) {
        issues.push(SettingsIssue::new(
            "CurvePreset",
            format!("未知曲线预设 '{}',回退 均衡。", s.curve_preset),
        ));
        s.curve_preset = "均衡".to_string();
    }

    let (cpu_curve, cpu_issues) = normalize_curve(&s.cpu_curve, "CpuCurve");
    issues.extend(cpu_issues);
    s.cpu_curve = cpu_curve;
    let (gpu_curve, gpu_issues) = normalize_curve(&s.gpu_curve, "GpuCurve");
    issues.extend(gpu_issues);
    s.gpu_curve = gpu_curve;

    NormalizationResult {
        settings: s,
        issues,
    }
}

fn normalize_curve(
    points: &[CurvePointSetting],
    field: &str,
) -> (Vec<CurvePointSetting>, Vec<SettingsIssue>) {
    let mut issues = Vec::new();
    if points.is_empty() {
        return (Vec::new(), issues);
    }
    let mut mapped: Vec<CurvePointSetting> = Vec::with_capacity(points.len());
    for p in points {
        let temp = p.temp_c.clamp(CURVE_TEMP_MIN_C, CURVE_TEMP_MAX_C);
        let speed = p.speed.clamp(0, 255);
        if temp != p.temp_c || speed != p.speed {
            issues.push(SettingsIssue::new(
                field,
                format!(
                    "曲线节点 ({}℃, {}) 越界,已夹取为 ({}℃, {})。",
                    p.temp_c, p.speed, temp, speed
                ),
            ));
        }
        mapped.push(CurvePointSetting {
            temp_c: temp,
            speed,
        });
    }
    // Keep the user's node order (non-increasing / duplicate temperatures are
    // allowed). FanCurve::new sorts and de-duplicates only when building the
    // engine curve, so editing and reloading preserve what was drawn.
    if mapped.len() < 2 {
        issues.push(SettingsIssue::new(
            field,
            "曲线少于 2 个节点,已回退预设曲线。",
        ));
        return (Vec::new(), issues);
    }
    (mapped, issues)
}

// ---------------------------------------------------------------------------
// Migration
// ---------------------------------------------------------------------------

pub trait LegacySettingsReader {
    fn get_string(&self, key: &str) -> Option<String>;
    fn get_bool(&self, key: &str) -> Option<bool>;
    fn get_int(&self, key: &str) -> Option<i32>;
}

pub struct MigrationResult {
    pub settings: AppSettings,
    pub issues: Vec<SettingsIssue>,
    pub migrated_fields: u32,
}

impl MigrationResult {
    pub fn migrated_anything(&self) -> bool {
        self.migrated_fields > 0
    }
}

pub fn migrate_from_legacy(reader: &dyn LegacySettingsReader) -> MigrationResult {
    let defaults = AppSettings::default();
    let mut s = defaults.clone();
    let mut issues = Vec::new();
    let mut migrated = 0u32;

    if let Some(mode_text) = reader.get_string("app/mode") {
        if !mode_text.trim().is_empty() {
            match ThermalMode::parse_legacy(&mode_text) {
                Some(mode) => {
                    s.mode = mode;
                    migrated += 1;
                }
                None => issues.push(SettingsIssue::new(
                    "app/mode",
                    format!(
                        "无法识别的模式 '{}',保留默认 {}。",
                        mode_text,
                        defaults.mode.name()
                    ),
                )),
            }
        }
    }

    for (key, target) in [
        ("app/fan/cpu/speed", 0),
        ("app/fan/gpu/speed", 1),
        ("app/fan/cpu/threshold_temp", 2),
        ("app/fan/gpu/threshold_temp", 3),
    ] {
        let Some(value) = reader.get_int(key) else {
            continue;
        };
        if value < 0 {
            issues.push(SettingsIssue::new(key, format!("负值 {} 已忽略。", value)));
            continue;
        }
        match target {
            0 => s.cpu_fan_speed = value,
            1 => s.gpu_fan_speed = value,
            2 => s.cpu_threshold_c = value,
            _ => s.gpu_threshold_c = value,
        }
        migrated += 1;
    }

    if let Some(v) = reader.get_bool("app/failsafe_is_on_flag") {
        s.fail_safe_enabled = v;
        migrated += 1;
    }
    if let Some(v) = reader.get_bool("app/minimize_on_close_flag") {
        s.minimize_on_close = Some(v);
        migrated += 1;
    }

    s.migration_source = if migrated > 0 {
        Some("qsettings-1.6.x".to_string())
    } else {
        None
    };

    let mut result = normalize(s);
    let mut all_issues = issues;
    all_issues.append(&mut result.issues);
    MigrationResult {
        settings: result.settings,
        issues: all_issues,
        migrated_fields: migrated,
    }
}

// ---------------------------------------------------------------------------
// Conversions
// ---------------------------------------------------------------------------

pub fn preset_curve(name: &str) -> FanCurve {
    curve::preset(name)
}

pub fn curve_for_role(settings: &AppSettings, role: FanRole) -> FanCurve {
    let points = match role {
        FanRole::Cpu => &settings.cpu_curve,
        _ => &settings.gpu_curve,
    };
    if points.len() < 2 {
        return preset_curve(&settings.curve_preset);
    }
    let mapped: Vec<CurvePoint> = points
        .iter()
        .map(|p| CurvePoint::new(p.temp_c, p.speed))
        .collect();
    let name = if role == FanRole::Cpu {
        "CPU 自定义"
    } else {
        "GPU 自定义"
    };
    FanCurve::new(name, &mapped)
}

pub fn to_curve_settings(curve: &FanCurve) -> Vec<CurvePointSetting> {
    curve
        .points
        .iter()
        .map(|p| CurvePointSetting {
            temp_c: p.temp_c,
            speed: p.speed,
        })
        .collect()
}

pub fn fail_safe_options(settings: &AppSettings) -> FailSafeOptions {
    FailSafeOptions {
        enabled: settings.fail_safe_enabled,
        cpu_threshold_c: settings.cpu_threshold_c,
        gpu_threshold_c: settings.gpu_threshold_c,
        trigger_delay_ms: settings.trigger_delay_seconds as u64 * 1000,
        reset_delay_ms: settings.reset_delay_seconds as u64 * 1000,
        warning_margin_c: 3,
        sensor_failure_threshold: 3,
        trip_on_sensor_failure: settings.trip_on_sensor_failure,
    }
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

impl AppSettings {
    pub fn to_json(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();

        w.key("schemaVersion");
        w.int(self.schema_version as i64);
        w.key("mode");
        w.string(self.mode.name());
        w.key("cpuFanSpeed");
        w.int(self.cpu_fan_speed as i64);
        w.key("gpuFanSpeed");
        w.int(self.gpu_fan_speed as i64);
        w.key("failSafeEnabled");
        w.bool(self.fail_safe_enabled);
        w.key("cpuThresholdC");
        w.int(self.cpu_threshold_c as i64);
        w.key("gpuThresholdC");
        w.int(self.gpu_threshold_c as i64);
        w.key("triggerDelaySeconds");
        w.int(self.trigger_delay_seconds as i64);
        w.key("resetDelaySeconds");
        w.int(self.reset_delay_seconds as i64);
        w.key("tripOnSensorFailure");
        w.bool(self.trip_on_sensor_failure);
        w.key("notifyOnFailSafe");
        w.bool(self.notify_on_fail_safe);
        w.key("minimizeOnClose");
        w.opt_bool(self.minimize_on_close);
        w.key("windowX");
        w.opt_int(self.window_x.map(|v| v as i64));
        w.key("windowY");
        w.opt_int(self.window_y.map(|v| v as i64));
        w.key("windowWidth");
        w.opt_int(self.window_width.map(|v| v as i64));
        w.key("windowHeight");
        w.opt_int(self.window_height.map(|v| v as i64));
        w.key("theme");
        w.string(self.theme.name());
        w.key("samplePeriodMs");
        w.int(self.sample_period_ms as i64);
        w.key("historyEnabled");
        w.bool(self.history_enabled);
        w.key("hotKeyVk");
        w.int(self.hot_key_vk as i64);
        w.key("hotKeyModifiers");
        w.int(self.hot_key_modifiers as i64);
        w.key("hotKeyEnabled");
        w.bool(self.hot_key_enabled);
        w.key("glassEnabled");
        w.bool(self.glass_enabled);
        w.key("motionEnabled");
        w.bool(self.motion_enabled);
        w.key("curveEnabled");
        w.bool(self.curve_enabled);
        w.key("cpuCurve");
        write_points(&mut w, &self.cpu_curve);
        w.key("gpuCurve");
        write_points(&mut w, &self.gpu_curve);
        w.key("curvePreset");
        w.string(&self.curve_preset);
        w.key("migrationSource");
        w.opt_string(self.migration_source.as_deref());
        w.key("legacyTaskNoticed");
        w.bool(self.legacy_task_noticed);

        w.end_object();
        w.finish()
    }

    pub fn parse_json(text: &str) -> Result<AppSettings, String> {
        Ok(Self::parse_json_with_issues(text)?.0)
    }

    /// Like `parse_json`, but also returns the issues found while reading
    /// (currently out-of-range integers that had to fall back to defaults).
    pub fn parse_json_with_issues(
        text: &str,
    ) -> Result<(AppSettings, Vec<SettingsIssue>), String> {
        let root = json::parse(text).map_err(|e| format!("JSON 解析失败:{e}"))?;
        if !matches!(root, Json::Obj(_)) {
            return Err("配置根节点必须是对象。".to_string());
        }
        let d = AppSettings::default();
        let mut s = d.clone();
        let mut issues = Vec::new();

        s.schema_version = int(&root, "schemaVersion", &mut issues).unwrap_or(d.schema_version);
        s.mode = mode_of(root.get("mode")).unwrap_or(d.mode);
        s.cpu_fan_speed = int(&root, "cpuFanSpeed", &mut issues).unwrap_or(d.cpu_fan_speed);
        s.gpu_fan_speed = int(&root, "gpuFanSpeed", &mut issues).unwrap_or(d.gpu_fan_speed);
        s.fail_safe_enabled = boolean(&root, "failSafeEnabled").unwrap_or(d.fail_safe_enabled);
        s.cpu_threshold_c = int(&root, "cpuThresholdC", &mut issues).unwrap_or(d.cpu_threshold_c);
        s.gpu_threshold_c = int(&root, "gpuThresholdC", &mut issues).unwrap_or(d.gpu_threshold_c);
        s.trigger_delay_seconds =
            int(&root, "triggerDelaySeconds", &mut issues).unwrap_or(d.trigger_delay_seconds);
        s.reset_delay_seconds =
            int(&root, "resetDelaySeconds", &mut issues).unwrap_or(d.reset_delay_seconds);
        s.trip_on_sensor_failure =
            boolean(&root, "tripOnSensorFailure").unwrap_or(d.trip_on_sensor_failure);
        s.notify_on_fail_safe = boolean(&root, "notifyOnFailSafe").unwrap_or(d.notify_on_fail_safe);
        s.minimize_on_close = opt_bool(&root, "minimizeOnClose");
        s.window_x = opt_int(&root, "windowX", &mut issues);
        s.window_y = opt_int(&root, "windowY", &mut issues);
        s.window_width = opt_int(&root, "windowWidth", &mut issues);
        s.window_height = opt_int(&root, "windowHeight", &mut issues);
        s.theme = theme_of(root.get("theme")).unwrap_or(d.theme);
        s.sample_period_ms =
            int(&root, "samplePeriodMs", &mut issues).unwrap_or(d.sample_period_ms);
        s.history_enabled = boolean(&root, "historyEnabled").unwrap_or(d.history_enabled);
        s.hot_key_vk = int(&root, "hotKeyVk", &mut issues).unwrap_or(d.hot_key_vk);
        s.hot_key_modifiers =
            int(&root, "hotKeyModifiers", &mut issues).unwrap_or(d.hot_key_modifiers);
        s.hot_key_enabled = boolean(&root, "hotKeyEnabled").unwrap_or(d.hot_key_enabled);
        s.glass_enabled = boolean(&root, "glassEnabled").unwrap_or(d.glass_enabled);
        s.motion_enabled = boolean(&root, "motionEnabled").unwrap_or(d.motion_enabled);
        s.curve_enabled = boolean(&root, "curveEnabled").unwrap_or(d.curve_enabled);
        s.cpu_curve = points_of(root.get("cpuCurve"));
        s.gpu_curve = points_of(root.get("gpuCurve"));
        s.curve_preset = root
            .get("curvePreset")
            .and_then(|v| v.as_str())
            .map(|v| v.to_string())
            .unwrap_or(d.curve_preset);
        s.migration_source = root
            .get("migrationSource")
            .and_then(|v| v.as_str())
            .map(|v| v.to_string());
        s.legacy_task_noticed =
            boolean(&root, "legacyTaskNoticed").unwrap_or(d.legacy_task_noticed);
        Ok((s, issues))
    }
}

fn write_points(w: &mut JsonWriter, points: &[CurvePointSetting]) {
    w.begin_array();
    for p in points {
        w.begin_object();
        w.key("tempC");
        w.int(p.temp_c as i64);
        w.key("speed");
        w.int(p.speed as i64);
        w.end_object();
    }
    w.end_array();
}

fn int(root: &Json, key: &str, issues: &mut Vec<SettingsIssue>) -> Option<i32> {
    let value = root.get(key)?.as_i64()?;
    match i32::try_from(value) {
        Ok(v) => Some(v),
        Err(_) => {
            issues.push(SettingsIssue::new(
                key,
                format!("整数 {value} 超出 32 位范围,回退默认值。"),
            ));
            None
        }
    }
}

fn opt_int(root: &Json, key: &str, issues: &mut Vec<SettingsIssue>) -> Option<i32> {
    match root.get(key) {
        Some(Json::Null) | None => None,
        Some(v) => {
            let value = v.as_i64()?;
            match i32::try_from(value) {
                Ok(v) => Some(v),
                Err(_) => {
                    issues.push(SettingsIssue::new(
                        key,
                        format!("整数 {value} 超出 32 位范围,回退默认值。"),
                    ));
                    None
                }
            }
        }
    }
}

fn opt_bool(root: &Json, key: &str) -> Option<bool> {
    match root.get(key) {
        Some(Json::Null) | None => None,
        Some(v) => v.as_bool(),
    }
}

fn boolean(root: &Json, key: &str) -> Option<bool> {
    root.get(key).and_then(|v| v.as_bool())
}

fn mode_of(value: Option<&Json>) -> Option<ThermalMode> {
    match value {
        Some(Json::Str(s)) => ThermalMode::parse_name(s),
        Some(Json::Int(v)) => ThermalMode::from_raw(*v as u32),
        Some(Json::Float(v)) => ThermalMode::from_raw(*v as u32),
        _ => None,
    }
}

fn theme_of(value: Option<&Json>) -> Option<ThemePreference> {
    match value {
        Some(Json::Str(s)) => Some(ThemePreference::parse_tolerant(s)),
        Some(Json::Int(v)) if ThemePreference::is_defined(*v) => ThemePreference::from_raw(*v),
        Some(Json::Float(v)) if ThemePreference::is_defined(*v as i64) => {
            ThemePreference::from_raw(*v as i64)
        }
        _ => None,
    }
}

fn points_of(value: Option<&Json>) -> Vec<CurvePointSetting> {
    let Some(items) = value.and_then(|v| v.as_arr()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(temp) = item
            .get("tempC")
            .and_then(|v| v.as_i64())
            .and_then(|v| i32::try_from(v).ok())
        else {
            continue;
        };
        let Some(speed) = item
            .get("speed")
            .and_then(|v| v.as_i64())
            .and_then(|v| i32::try_from(v).ok())
        else {
            continue;
        };
        out.push(CurvePointSetting {
            temp_c: temp,
            speed,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let s = AppSettings::default();
        assert_eq!(s.schema_version, 1);
        assert_eq!(s.mode, ThermalMode::Balanced);
        assert_eq!(s.cpu_fan_speed, 60);
        assert_eq!(s.hot_key_vk, 0x80);
        assert!(!s.glass_enabled);
        assert!(s.motion_enabled);
        assert_eq!(s.curve_preset, "均衡");
    }

    #[test]
    fn normalize_clamps_and_reports() {
        let mut s = AppSettings::default();
        s.cpu_fan_speed = 300;
        s.sample_period_ms = 100;
        s.mode = ThermalMode::Quiet;
        let r = normalize(s);
        assert_eq!(r.settings.cpu_fan_speed, 255);
        assert_eq!(r.settings.sample_period_ms, 500);
        assert_eq!(r.settings.mode, ThermalMode::Balanced);
        assert!(!r.issues.is_empty());
    }

    #[test]
    fn normalize_preserves_non_increasing_curve_order_but_engine_sorts() {
        let mut s = AppSettings::default();
        s.cpu_curve = vec![
            CurvePointSetting { temp_c: 70, speed: 150 },
            CurvePointSetting { temp_c: 50, speed: 80 },
            CurvePointSetting { temp_c: 90, speed: 200 },
            CurvePointSetting { temp_c: 70, speed: 180 },
        ];
        let r = normalize(s);
        let order: Vec<i32> = r.settings.cpu_curve.iter().map(|p| p.temp_c).collect();
        assert_eq!(order, vec![70, 50, 90, 70]);

        let engine = curve_for_role(&r.settings, FanRole::Cpu);
        let sorted: Vec<i32> = engine.points.iter().map(|p| p.temp_c).collect();
        assert_eq!(sorted, vec![50, 70, 90]);
        // Later duplicate 70→180 wins after sorting.
        assert_eq!(engine.points[1].speed, 180);
        let ev = curve::CurveEvaluator::new(engine, 0);
        assert_eq!(ev.interpolate(60), 130);
    }

    #[test]
    fn json_roundtrip() {
        let mut s = AppSettings::default();
        s.cpu_curve = vec![
            CurvePointSetting {
                temp_c: 40,
                speed: 40,
            },
            CurvePointSetting {
                temp_c: 80,
                speed: 200,
            },
        ];
        s.minimize_on_close = Some(true);
        let text = s.to_json();
        assert!(text.contains("中文") || text.contains("均衡"));
        let back = AppSettings::parse_json(&text).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn json_tolerates_unknown_enum() {
        let text = r#"{"mode":"Turbo","theme":"Blue","cpuFanSpeed":70}"#;
        let s = AppSettings::parse_json(text).unwrap();
        assert_eq!(s.mode, ThermalMode::Balanced);
        assert_eq!(s.theme, ThemePreference::System);
        assert_eq!(s.cpu_fan_speed, 70);
    }

    #[test]
    fn json_rejects_out_of_range_integers_and_reports_issues() {
        let text = r#"{"cpuFanSpeed":4294967297,"windowX":8589934592,"samplePeriodMs":4294968296}"#;
        let (s, issues) = AppSettings::parse_json_with_issues(text).unwrap();
        let d = AppSettings::default();
        assert_eq!(s.cpu_fan_speed, d.cpu_fan_speed);
        assert_eq!(s.window_x, None);
        assert_eq!(s.sample_period_ms, d.sample_period_ms);
        for field in ["cpuFanSpeed", "windowX", "samplePeriodMs"] {
            assert!(
                issues.iter().any(|i| i.field == field),
                "missing SettingsIssue for {field}"
            );
        }
    }

    #[test]
    fn migration_reads_seven_keys() {
        struct R;
        impl LegacySettingsReader for R {
            fn get_string(&self, key: &str) -> Option<String> {
                (key == "app/mode").then(|| "G_Mode".to_string())
            }
            fn get_bool(&self, _key: &str) -> Option<bool> {
                Some(true)
            }
            fn get_int(&self, _key: &str) -> Option<i32> {
                Some(120)
            }
        }
        let r = migrate_from_legacy(&R);
        assert_eq!(r.migrated_fields, 7);
        assert_eq!(r.settings.mode, ThermalMode::GMode);
        assert_eq!(r.settings.cpu_fan_speed, 120);
        assert_eq!(r.settings.migration_source.as_deref(), Some("qsettings-1.6.x"));
    }
}
