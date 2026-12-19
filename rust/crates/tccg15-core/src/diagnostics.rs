//! Read-only diagnostics: evidence-based checks, events and report export.
//!
//! Everything in this module is pure: the host passes in an immutable
//! observation (snapshot, history window, settings, channel metadata) and
//! receives a report. Nothing here can write hardware or configuration, which
//! is the first design rule of the diagnostics page: the evidence chain must
//! not be polluted by the diagnostic process itself.

use crate::curve::CurveEvaluator;
use crate::history::HistorySample;
use crate::json::JsonWriter;
use crate::model::{
    AwccDeviceStats, ChannelHealth, FailSafeState, FanDescriptor, FanRole, ThermalSnapshot,
};
use crate::protocol::ThermalMode;
use crate::settings::{self, AppSettings};

pub const SCHEMA_VERSION: &str = "1.0";
/// Warning / danger thresholds mirror the ones used by the UI temperature
/// colours (`Theme::temp_role`).
pub const CPU_WARN_C: i32 = 85;
pub const CPU_DANGER_C: i32 = 95;
pub const GPU_WARN_C: i32 = 72;
pub const GPU_DANGER_C: i32 = 85;
/// A commanded duty may differ from the curve target by the writer deadband
/// and lag; the published consistency criterion is 5% of full scale.
pub const CURVE_TOLERANCE_PCT: f32 = 5.0;
/// Cap event lists so a pathological window cannot bloat the report.
pub const MAX_EVENTS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagWindow {
    OneMinute,
    FiveMinutes,
    FifteenMinutes,
}

impl Default for DiagWindow {
    fn default() -> Self {
        DiagWindow::FiveMinutes
    }
}

impl DiagWindow {
    pub const ALL: [DiagWindow; 3] = [
        DiagWindow::OneMinute,
        DiagWindow::FiveMinutes,
        DiagWindow::FifteenMinutes,
    ];

    pub fn window_ms(self) -> u64 {
        match self {
            DiagWindow::OneMinute => 60_000,
            DiagWindow::FiveMinutes => 300_000,
            DiagWindow::FifteenMinutes => 900_000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DiagWindow::OneMinute => "1 分钟",
            DiagWindow::FiveMinutes => "5 分钟",
            DiagWindow::FifteenMinutes => "15 分钟",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            DiagWindow::OneMinute => "1m",
            DiagWindow::FiveMinutes => "5m",
            DiagWindow::FifteenMinutes => "15m",
        }
    }

    /// How many history samples may fall into the window at the fastest
    /// sampling period the UI allows (500 ms), plus a small margin.
    pub fn required_samples(self) -> usize {
        (self.window_ms() / 500) as usize + 8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
    NotApplicable,
}

impl CheckStatus {
    pub fn label(self) -> &'static str {
        match self {
            CheckStatus::Pass => "通过",
            CheckStatus::Warn => "警告",
            CheckStatus::Fail => "异常",
            CheckStatus::NotApplicable => "不适用",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            CheckStatus::Pass => "pass",
            CheckStatus::Warn => "warn",
            CheckStatus::Fail => "fail",
            CheckStatus::NotApplicable => "not_applicable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagVerdict {
    Ok,
    Warning,
    Critical,
}

impl DiagVerdict {
    pub fn label(self) -> &'static str {
        match self {
            DiagVerdict::Ok => "正常",
            DiagVerdict::Warning => "警告",
            DiagVerdict::Critical => "异常",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            DiagVerdict::Ok => "ok",
            DiagVerdict::Warning => "warning",
            DiagVerdict::Critical => "critical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventSeverity {
    Info,
    Warn,
    Critical,
}

impl EventSeverity {
    pub fn code(self) -> &'static str {
        match self {
            EventSeverity::Info => "info",
            EventSeverity::Warn => "warn",
            EventSeverity::Critical => "critical",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagEvent {
    /// Monotonic timestamp of the sample the event belongs to.
    pub at_ms: u64,
    /// `at_ms` relative to the newest sample (negative or zero).
    pub offset_ms: i64,
    pub severity: EventSeverity,
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagCheck {
    pub id: &'static str,
    pub title: &'static str,
    pub status: CheckStatus,
    /// 实测值 with its context.
    pub measured: String,
    /// 判据, shown next to the measured value.
    pub criterion: &'static str,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagMetrics {
    pub sample_count: usize,
    pub first_at_ms: u64,
    pub last_at_ms: u64,
    pub span_ms: u64,
    pub median_interval_ms: u64,
    pub mode_changes: usize,

    pub cpu_min: Option<i32>,
    pub cpu_max: Option<i32>,
    pub cpu_avg: Option<i32>,
    pub cpu_missing: usize,
    pub gpu_min: Option<i32>,
    pub gpu_max: Option<i32>,
    pub gpu_avg: Option<i32>,
    pub gpu_missing: usize,

    pub cpu_rpm_min: Option<u32>,
    pub cpu_rpm_max: Option<u32>,
    pub cpu_rpm_avg: Option<u32>,
    pub cpu_rpm_missing: usize,
    pub cpu_rpm_zero: usize,
    pub gpu_rpm_min: Option<u32>,
    pub gpu_rpm_max: Option<u32>,
    pub gpu_rpm_avg: Option<u32>,
    pub gpu_rpm_missing: usize,
    pub gpu_rpm_zero: usize,
}

/// All the inputs the report needs. Everything is borrowed so building a
/// report cannot mutate app state.
pub struct DiagInput<'a> {
    pub generated_at: &'a str,
    pub app_version: &'a str,
    pub eval_ms: u64,
    pub device_name: &'a str,
    pub bios: &'a str,
    pub backend: &'a str,
    pub gpu_source: Option<&'a str>,
    pub admin: bool,
    pub simulated: bool,
    pub safe_mode: bool,
    pub hidden: bool,
    pub sample_period_ms: u64,
    pub stalled: bool,
    pub channel_error: Option<&'a str>,
    pub stats: &'a AwccDeviceStats,
    pub fans: &'a [FanDescriptor],
    pub settings: &'a AppSettings,
    pub snapshot: ThermalSnapshot,
    pub samples: &'a [HistorySample],
    pub window: DiagWindow,
}

#[derive(Clone, Debug)]
pub struct DiagReport {
    pub generated_at: String,
    pub app_version: String,
    pub eval_ms: u64,
    pub window: DiagWindow,
    pub sample_period_ms: u64,
    pub hidden: bool,
    pub verdict: DiagVerdict,
    pub summary: String,
    pub device_name: String,
    pub bios: String,
    pub backend: String,
    pub gpu_source: Option<String>,
    pub admin: bool,
    pub simulated: bool,
    pub safe_mode: bool,
    pub mode: ThermalMode,
    pub fail_safe: FailSafeState,
    pub health: ChannelHealth,
    pub stalled: bool,
    pub channel_error: Option<String>,
    pub stats: AwccDeviceStats,
    pub ustt: Option<bool>,
    pub fans: Vec<FanDescriptor>,
    pub curve_source: String,
    pub metrics: DiagMetrics,
    pub checks: Vec<DiagCheck>,
    pub events: Vec<DiagEvent>,
    pub snapshot: ThermalSnapshot,
    pub telemetry: Vec<HistorySample>,
    pub limitations: Vec<String>,
}

impl DiagReport {
    pub fn pass_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Pass)
            .count()
    }
    pub fn warn_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Warn)
            .count()
    }
    pub fn fail_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .count()
    }
    pub fn na_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::NotApplicable)
            .count()
    }

    /// Check by stable id (used by tests and by the renderer to colour rows).
    pub fn check(&self, id: &str) -> Option<&DiagCheck> {
        self.checks.iter().find(|c| c.id == id)
    }
}

pub fn build_report(input: &DiagInput<'_>) -> DiagReport {
    let metrics = compute_metrics(input.samples);

    let checks = vec![
        check_channel(input, &metrics),
        check_sensor(input, &metrics),
        check_fan_rpm(input, &metrics),
        check_curve(input),
        check_thermal(input, &metrics),
        check_pwm_step(),
        check_pwm_stability(),
        check_cooling_efficiency(),
    ];

    let mut pass = 0usize;
    let mut warn = 0usize;
    let mut fail = 0usize;
    let mut na = 0usize;
    for c in &checks {
        match c.status {
            CheckStatus::Pass => pass += 1,
            CheckStatus::Warn => warn += 1,
            CheckStatus::Fail => fail += 1,
            CheckStatus::NotApplicable => na += 1,
        }
    }
    let verdict = if fail > 0 {
        DiagVerdict::Critical
    } else if warn > 0 {
        DiagVerdict::Warning
    } else {
        DiagVerdict::Ok
    };
    let first_of = |status: CheckStatus| -> &'static str {
        checks
            .iter()
            .find(|c| c.status == status)
            .map(|c| c.title)
            .unwrap_or("")
    };
    let summary = match verdict {
        DiagVerdict::Critical => format!(
            "发现 {fail} 项异常：{}。{warn} 项警告 · {pass} 项通过 · {na} 项不适用。",
            first_of(CheckStatus::Fail)
        ),
        DiagVerdict::Warning => format!(
            "未发现异常，{warn} 项警告：{}。{pass} 项通过 · {na} 项不适用。",
            first_of(CheckStatus::Warn)
        ),
        DiagVerdict::Ok => {
            if pass == 0 {
                format!("暂无可执行的自检结果（{na} 项不适用）。")
            } else {
                format!("所有可执行的自检项通过（{pass} 项）；{na} 项因只读或数据不足不适用。")
            }
        }
    };

    let events = build_events(input);
    let curve_source = if input.snapshot.mode != ThermalMode::Custom {
        format!(
            "firmware（{}由固件控制，软件曲线未生效）",
            input.snapshot.mode.display_name()
        )
    } else if input.settings.curve_enabled {
        format!("custom（自定义曲线已启用；预设 {}）", input.settings.curve_preset)
    } else {
        "custom-fixed（自定义固定占空比，曲线未启用）".to_string()
    };

    let mut limitations = Vec::new();
    limitations.push(format!(
        "采样：配置周期 {} ms，窗口内中位间隔 {} ms；隐藏到托盘时周期放宽到 3 s。RPM 未做中值滤波（设计建议 ≥2 Hz）。",
        input.sample_period_ms.max(1),
        metrics.median_interval_ms
    ));
    limitations.push(
        "硬件反馈占空比与目标 RPM 未采集：Thermal_Information selector 6 在本机型返回不支持。实测 RPM 与软件写入占空比仅能间接对照。".to_string(),
    );
    limitations.push(
        "缺数据不推算：环境温度、进风口温度、供电/电源计划、GPU 功耗与占用率、其他风扇控制软件、EC/驱动版本均未采集，相关字段一律 N/A。".to_string(),
    );
    limitations.push(
        "主动测试未执行：阶梯 PWM 响应、恒定 PWM 稳定性、散热效能 ΔT 需要写入占空比或额外传感器，只读诊断不运行。".to_string(),
    );
    limitations.push(
        "只读保证：本页只用快照与历史缓冲离线计算，不调用 WMI、不写模式/占空比/配置；当前控制策略继续生效。读/写/失败为进程累计计数。".to_string(),
    );
    limitations.push("基线：尚未建立历史基线，不显示趋势偏差。".to_string());

    DiagReport {
        generated_at: input.generated_at.to_string(),
        app_version: input.app_version.to_string(),
        eval_ms: input.eval_ms,
        window: input.window,
        sample_period_ms: input.sample_period_ms,
        hidden: input.hidden,
        verdict,
        summary,
        device_name: input.device_name.to_string(),
        bios: input.bios.to_string(),
        backend: input.backend.to_string(),
        gpu_source: input.gpu_source.map(|s| s.to_string()),
        admin: input.admin,
        simulated: input.simulated,
        safe_mode: input.safe_mode,
        mode: input.snapshot.mode,
        fail_safe: input.snapshot.fail_safe,
        health: input.snapshot.health,
        stalled: input.stalled,
        channel_error: input.channel_error.map(|s| s.to_string()),
        stats: input.stats.clone(),
        ustt: input.stats.ustt_balanced_works,
        fans: input.fans.to_vec(),
        curve_source,
        metrics,
        checks,
        events,
        snapshot: input.snapshot,
        telemetry: input.samples.to_vec(),
        limitations,
    }
}

// ---------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------

fn avg_i32(values: &[i32]) -> Option<i32> {
    if values.is_empty() {
        None
    } else {
        let sum: i64 = values.iter().map(|&v| v as i64).sum();
        Some((sum as f64 / values.len() as f64).round() as i32)
    }
}

fn avg_u32(values: &[u32]) -> Option<u32> {
    if values.is_empty() {
        None
    } else {
        let sum: u64 = values.iter().map(|&v| v as u64).sum();
        Some((sum as f64 / values.len() as f64).round() as u32)
    }
}

pub fn compute_metrics(samples: &[HistorySample]) -> DiagMetrics {
    let mut m = DiagMetrics {
        sample_count: samples.len(),
        ..Default::default()
    };
    if samples.is_empty() {
        return m;
    }
    m.first_at_ms = samples[0].at_ms;
    m.last_at_ms = samples[samples.len() - 1].at_ms;
    m.span_ms = m.last_at_ms.saturating_sub(m.first_at_ms);

    let mut cpu: Vec<i32> = Vec::new();
    let mut gpu: Vec<i32> = Vec::new();
    let mut cpu_rpm: Vec<u32> = Vec::new();
    let mut gpu_rpm: Vec<u32> = Vec::new();
    let mut gaps: Vec<u64> = Vec::new();
    let mut previous_mode: Option<ThermalMode> = None;
    let mut previous_at: Option<u64> = None;
    for s in samples {
        match s.cpu_c {
            Some(v) => cpu.push(v as i32),
            None => m.cpu_missing += 1,
        }
        match s.gpu_c {
            Some(v) => gpu.push(v as i32),
            None => m.gpu_missing += 1,
        }
        match s.cpu_rpm {
            Some(v) => {
                let v = v as u32;
                if v == 0 {
                    m.cpu_rpm_zero += 1;
                }
                cpu_rpm.push(v);
            }
            None => m.cpu_rpm_missing += 1,
        }
        match s.gpu_rpm {
            Some(v) => {
                let v = v as u32;
                if v == 0 {
                    m.gpu_rpm_zero += 1;
                }
                gpu_rpm.push(v);
            }
            None => m.gpu_rpm_missing += 1,
        }
        if let Some(prev) = previous_mode {
            if prev != s.mode {
                m.mode_changes += 1;
            }
        }
        previous_mode = Some(s.mode);
        if let Some(prev) = previous_at {
            gaps.push(s.at_ms.saturating_sub(prev));
        }
        previous_at = Some(s.at_ms);
    }
    m.cpu_min = cpu.iter().copied().min();
    m.cpu_max = cpu.iter().copied().max();
    m.cpu_avg = avg_i32(&cpu);
    m.gpu_min = gpu.iter().copied().min();
    m.gpu_max = gpu.iter().copied().max();
    m.gpu_avg = avg_i32(&gpu);
    m.cpu_rpm_min = cpu_rpm.iter().copied().min();
    m.cpu_rpm_max = cpu_rpm.iter().copied().max();
    m.cpu_rpm_avg = avg_u32(&cpu_rpm);
    m.gpu_rpm_min = gpu_rpm.iter().copied().min();
    m.gpu_rpm_max = gpu_rpm.iter().copied().max();
    m.gpu_rpm_avg = avg_u32(&gpu_rpm);
    if !gaps.is_empty() {
        gaps.sort_unstable();
        m.median_interval_ms = gaps[gaps.len() / 2];
    }
    m
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

fn check_channel(input: &DiagInput<'_>, _m: &DiagMetrics) -> DiagCheck {
    let health = input.snapshot.health;
    let stats = input.stats;
    let measured = format!(
        "通道 {}；进程累计读 {} / 写 {} / 失败 {}；管理员 {}；采样停滞 {}",
        health.label(),
        stats.reads,
        stats.writes,
        stats.failures,
        yes_no(input.admin),
        yes_no(input.stalled)
    );
    let mut status = if input.channel_error.is_some()
        || input.stalled
        || health == ChannelHealth::Unavailable
    {
        CheckStatus::Fail
    } else if health != ChannelHealth::Ok || stats.failures > 0 || !input.admin {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    // A degraded channel is reported as a warning even if health is Unknown
    // during the first tick; an opening error is always a failure.
    if input.channel_error.is_some() {
        status = CheckStatus::Fail;
    }
    let mut note = String::new();
    if let Some(err) = input.channel_error {
        note = format!("通道错误：{err}");
    } else if input.safe_mode {
        note = "安全模式/只读：本进程不会写入模式或占空比。".to_string();
    } else if input.simulated {
        note = "模拟后端：数据来自模拟器，不代表真机。".to_string();
    } else if !input.admin {
        note = "未以管理员运行：硬件访问可能被拒绝。".to_string();
    }
    DiagCheck {
        id: "channel_health",
        title: "控制通道与通信质量",
        status,
        measured,
        criterion: "通道可用（Ok）；采样线程未停滞；通信失败 0 次；具备管理员权限。",
        note,
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "是"
    } else {
        "否"
    }
}

fn check_sensor(_input: &DiagInput<'_>, m: &DiagMetrics) -> DiagCheck {
    let n = m.sample_count;
    if n == 0 {
        return DiagCheck {
            id: "sensor_activity",
            title: "传感器连通性与读数活性",
            status: CheckStatus::Fail,
            measured: "窗口内没有采样点。".to_string(),
            criterion: "窗口内 CPU/GPU 温度均有读数；缺失 0 次；读数非恒定。",
            note: "历史缓冲为空：请等待采样后再运行诊断。".to_string(),
        };
    }
    let cpu_got = n - m.cpu_missing;
    let gpu_got = n - m.gpu_missing;
    let range = |min: Option<i32>, max: Option<i32>| match (min, max) {
        (Some(a), Some(b)) if a == b => format!("恒为 {a}℃"),
        (Some(a), Some(b)) => format!("{a}–{b}℃"),
        _ => "无读数".to_string(),
    };
    let measured = format!(
        "样本 {n}；CPU 缺失 {}/{n}（{}）；GPU 缺失 {}/{n}（{}）",
        m.cpu_missing,
        range(m.cpu_min, m.cpu_max),
        m.gpu_missing,
        range(m.gpu_min, m.gpu_max)
    );
    let constant_cpu = cpu_got >= 30 && m.cpu_min == m.cpu_max;
    let constant_gpu = gpu_got >= 30 && m.gpu_min == m.gpu_max;
    let status = if cpu_got == 0 && gpu_got == 0 {
        CheckStatus::Fail
    } else if cpu_got == 0 || gpu_got == 0 {
        CheckStatus::Warn
    } else if m.cpu_missing > 0 || m.gpu_missing > 0 {
        CheckStatus::Warn
    } else if constant_cpu || constant_gpu {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    let mut note = String::new();
    if cpu_got == 0 && gpu_got == 0 {
        note = "两种温度读数在整个窗口内全部缺失。".to_string();
    } else if cpu_got == 0 {
        note = "CPU 温度读数在整个窗口内全部缺失。".to_string();
    } else if gpu_got == 0 {
        note = "GPU 温度读数在整个窗口内全部缺失。".to_string();
    } else if constant_cpu || constant_gpu {
        note = "窗口内温度读数恒定：可能是低负载，也可能是传感器卡死，需更长窗口或负载变化复核。".to_string();
    }
    DiagCheck {
        id: "sensor_activity",
        title: "传感器连通性与读数活性",
        status,
        measured,
        criterion: "窗口内 CPU/GPU 温度均有读数；缺失 0 次；读数非恒定（≥30 个样本时判定）。",
        note,
    }
}

fn check_fan_rpm(input: &DiagInput<'_>, m: &DiagMetrics) -> DiagCheck {
    let n = m.sample_count;
    let criterion = "已发现风扇在窗口内有非零 RPM 读数；缺失 0 次；0 转速 0 次。";
    if input.fans.is_empty() {
        return DiagCheck {
            id: "fan_rpm_readings",
            title: "风扇转速读数",
            status: CheckStatus::Warn,
            measured: "未发现风扇（非 Dell 机型、未提权或驱动缺失）。".to_string(),
            criterion,
            note: "无法评估风扇转速读数。".to_string(),
        };
    }
    if n == 0 {
        return DiagCheck {
            id: "fan_rpm_readings",
            title: "风扇转速读数",
            status: CheckStatus::Warn,
            measured: "窗口内没有采样点，无法评估。".to_string(),
            criterion,
            note: String::new(),
        };
    }
    let mut parts: Vec<String> = Vec::new();
    let mut warn = false;
    let mut fail = false;
    for (role, name) in [(FanRole::Cpu, "CPU"), (FanRole::Gpu, "GPU")] {
        if !input.fans.iter().any(|f| f.role == role) {
            continue;
        }
        let (avg, max, missing, zero) = if role == FanRole::Cpu {
            (m.cpu_rpm_avg, m.cpu_rpm_max, m.cpu_rpm_missing, m.cpu_rpm_zero)
        } else {
            (m.gpu_rpm_avg, m.gpu_rpm_max, m.gpu_rpm_missing, m.gpu_rpm_zero)
        };
        let avail = n - missing;
        let avg_s = avg.map(|v| v.to_string()).unwrap_or_else(|| "N/A".into());
        let max_s = max.map(|v| v.to_string()).unwrap_or_else(|| "N/A".into());
        parts.push(format!(
            "{name} 均 {avg_s} / 峰 {max_s} RPM，缺失 {missing}，0 转速 {zero}"
        ));
        if avail == 0 {
            fail = true;
        } else if missing > 0 || zero > 0 {
            warn = true;
        }
    }
    if parts.is_empty() {
        return DiagCheck {
            id: "fan_rpm_readings",
            title: "风扇转速读数",
            status: CheckStatus::Warn,
            measured: format!("发现 {} 个风扇，但角色未能识别（Unknown）。", input.fans.len()),
            criterion,
            note: "无法把 RPM 读数归属到 CPU/GPU。".to_string(),
        };
    }
    let status = if fail {
        CheckStatus::Fail
    } else if warn {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    DiagCheck {
        id: "fan_rpm_readings",
        title: "风扇转速读数",
        status,
        measured: parts.join("；"),
        criterion,
        note: if fail {
            "有风扇在整个窗口内没有任何 RPM 读数。".to_string()
        } else if warn {
            "窗口内存在 RPM 读数缺失或 0 转速样本，请结合事件日志核对。".to_string()
        } else {
            String::new()
        },
    }
}

fn check_curve(input: &DiagInput<'_>) -> DiagCheck {
    let criterion = "自定义模式且启用曲线时，|写入占空比 − 曲线目标| ≤ 5% 满量程（0–255）。";
    let mode = input.snapshot.mode;
    if mode != ThermalMode::Custom {
        return DiagCheck {
            id: "curve_consistency",
            title: "曲线策略一致性",
            status: CheckStatus::NotApplicable,
            measured: format!("N/A — {}由固件控制，应用不下发软件曲线。", mode.display_name()),
            criterion,
            note: "固件内部曲线无法通过 WMI 读取。".to_string(),
        };
    }
    if !input.settings.curve_enabled {
        return DiagCheck {
            id: "curve_consistency",
            title: "曲线策略一致性",
            status: CheckStatus::NotApplicable,
            measured: "N/A — 自定义模式使用固定占空比（曲线未启用）。".to_string(),
            criterion,
            note: String::new(),
        };
    }
    let mut parts: Vec<String> = Vec::new();
    let mut evaluated = 0usize;
    let mut warn = false;
    let mut missing = false;
    for (role, name, cpu) in [
        (FanRole::Cpu, "CPU", true),
        (FanRole::Gpu, "GPU", false),
    ] {
        let temp = if cpu {
            input.snapshot.cpu_c
        } else {
            input.snapshot.gpu_c
        };
        let actual = if cpu {
            input.snapshot.cpu_fan_speed
        } else {
            input.snapshot.gpu_fan_speed
        };
        match (temp, actual) {
            (Some(t), Some(a)) => {
                let curve = settings::curve_for_role(input.settings, role);
                let evaluator = CurveEvaluator::new(curve, 0);
                let target = evaluator.interpolate(t);
                let deviation = ((target - a as i32).abs() as f32) * 100.0 / 255.0;
                if deviation > CURVE_TOLERANCE_PCT {
                    warn = true;
                }
                evaluated += 1;
                parts.push(format!(
                    "{name} 目标 {target} / 写入 {a}（偏差 {deviation:.1}%）"
                ));
            }
            _ => {
                missing = true;
                parts.push(format!("{name} N/A（温度或写入值缺失）"));
            }
        }
    }
    let status = if evaluated == 0 {
        CheckStatus::NotApplicable
    } else if warn {
        CheckStatus::Warn
    } else if missing {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    DiagCheck {
        id: "curve_consistency",
        title: "曲线策略一致性",
        status,
        measured: parts.join("；"),
        criterion,
        note: "写入限流 200 ms、死区 3/255 与曲线滞后 3℃ 会让瞬时对比存在少量偏差。".to_string(),
    }
}

fn check_thermal(input: &DiagInput<'_>, m: &DiagMetrics) -> DiagCheck {
    let criterion = "窗口峰值低于预警阈值（CPU 85℃ / GPU 72℃）；失效保护未触发。";
    let cpu_peak = m.cpu_max;
    let gpu_peak = m.gpu_max;
    let fmt_peak = |v: Option<i32>| v.map(|t| format!("{t}℃")).unwrap_or_else(|| "N/A".into());
    let measured = format!(
        "CPU 峰值 {}（预警 {}/危险 {}）；GPU 峰值 {}（预警 {}/危险 {}）；失效保护 {}",
        fmt_peak(cpu_peak),
        CPU_WARN_C,
        CPU_DANGER_C,
        fmt_peak(gpu_peak),
        GPU_WARN_C,
        GPU_DANGER_C,
        input.snapshot.fail_safe.label()
    );
    let fail = input.snapshot.fail_safe == FailSafeState::Tripped
        || cpu_peak.map(|v| v >= CPU_DANGER_C).unwrap_or(false)
        || gpu_peak.map(|v| v >= GPU_DANGER_C).unwrap_or(false);
    let warn = input.snapshot.fail_safe == FailSafeState::Warning
        || cpu_peak.map(|v| v >= CPU_WARN_C).unwrap_or(false)
        || gpu_peak.map(|v| v >= GPU_WARN_C).unwrap_or(false);
    let status = if fail {
        CheckStatus::Fail
    } else if warn {
        CheckStatus::Warn
    } else if cpu_peak.is_none() && gpu_peak.is_none() {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    let note = if cpu_peak.is_none() && gpu_peak.is_none() {
        "没有温度读数，无法评估热余量（见传感器自检）。".to_string()
    } else if input.snapshot.fail_safe != FailSafeState::Idle {
        format!("当前失效保护状态：{}。", input.snapshot.fail_safe.label())
    } else {
        String::new()
    };
    DiagCheck {
        id: "thermal_headroom",
        title: "温度余量 / 过热风险",
        status,
        measured,
        criterion,
        note,
    }
}

fn check_pwm_step() -> DiagCheck {
    DiagCheck {
        id: "pwm_step_response",
        title: "阶梯 PWM 转速响应",
        status: CheckStatus::NotApplicable,
        measured: "未执行（只读诊断不写入占空比）。".to_string(),
        criterion: "30→50→80→100% 阶跃，各档达到机型最低 RPM 阈值；阈值需按机型标定。",
        note: "主动激励会改变风扇占空比并污染证据链；本页只读，不运行写入型测试。".to_string(),
    }
}

fn check_pwm_stability() -> DiagCheck {
    DiagCheck {
        id: "pwm_stability",
        title: "恒定 PWM 转速稳定性",
        status: CheckStatus::NotApplicable,
        measured: "未执行（只读诊断不写入占空比）。".to_string(),
        criterion: "固定占空比下 RPM 标准差 σ < 50 RPM（按机型分档）。",
        note: "需要固定占空比激励；只读模式不写入，当前窗口的 RPM 波动可在遥测曲线中查看。".to_string(),
    }
}

fn check_cooling_efficiency() -> DiagCheck {
    DiagCheck {
        id: "cooling_efficiency",
        title: "散热效能（稳态 ΔT）",
        status: CheckStatus::NotApplicable,
        measured: "N/A — 未采集环境温度/进风口温度与功耗，也未建立基线。".to_string(),
        criterion: "稳态 ΔT（芯片温 − 进风温）较同负载基线偏差 < 10%。",
        note: "GPU 功耗/占用率未接入；需要环境温度与机器基线才能给出结论。".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

fn event(
    at_ms: u64,
    end_ms: u64,
    severity: EventSeverity,
    kind: &'static str,
    detail: String,
) -> DiagEvent {
    DiagEvent {
        at_ms,
        offset_ms: at_ms as i64 - end_ms as i64,
        severity,
        kind,
        detail,
    }
}

fn build_events(input: &DiagInput<'_>) -> Vec<DiagEvent> {
    let samples = input.samples;
    let end_ms = samples.last().map(|s| s.at_ms).unwrap_or(0);
    let mut events: Vec<DiagEvent> = Vec::new();

    // Mode switches and threshold crossings.
    let mut previous_mode: Option<ThermalMode> = None;
    let mut cpu_over: Option<bool> = None;
    let mut gpu_over: Option<bool> = None;
    let cpu_th = input.settings.cpu_threshold_c;
    let gpu_th = input.settings.gpu_threshold_c;
    for s in samples {
        if let Some(prev) = previous_mode {
            if prev != s.mode {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Info,
                    "mode",
                    format!("模式切换：{} → {}", prev.display_name(), s.mode.display_name()),
                ));
            }
        }
        previous_mode = Some(s.mode);

        if let Some(t) = s.cpu_c {
            let t = t as i32;
            let over = t >= cpu_th;
            if cpu_over == Some(false) && over {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Warn,
                    "threshold",
                    format!("CPU 温度 {t}℃ 达到失效保护阈值 {cpu_th}℃"),
                ));
            } else if cpu_over == Some(true) && !over {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Info,
                    "threshold",
                    format!("CPU 温度回落至失效保护阈值以下（{t}℃）"),
                ));
            }
            cpu_over = Some(over);
        }
        if let Some(t) = s.gpu_c {
            let t = t as i32;
            let over = t >= gpu_th;
            if gpu_over == Some(false) && over {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Warn,
                    "threshold",
                    format!("GPU 温度 {t}℃ 达到失效保护阈值 {gpu_th}℃"),
                ));
            } else if gpu_over == Some(true) && !over {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Info,
                    "threshold",
                    format!("GPU 温度回落至失效保护阈值以下（{t}℃）"),
                ));
            }
            gpu_over = Some(over);
        }
    }

    // Sensor dropouts / recoveries.
    for (name, cpu) in [("CPU", true), ("GPU", false)] {
        let mut lost = false;
        for s in samples {
            let present = if cpu { s.cpu_c.is_some() } else { s.gpu_c.is_some() };
            if present {
                if lost {
                    events.push(event(
                        s.at_ms,
                        end_ms,
                        EventSeverity::Info,
                        "sensor",
                        format!("{name} 温度读数恢复"),
                    ));
                    lost = false;
                }
            } else if !lost {
                events.push(event(
                    s.at_ms,
                    end_ms,
                    EventSeverity::Warn,
                    "sensor",
                    format!("{name} 温度读数丢失"),
                ));
                lost = true;
            }
        }
    }

    // Fan stopped (0 RPM) / recovered.
    for (name, cpu) in [("CPU", true), ("GPU", false)] {
        let mut zero = false;
        for s in samples {
            let rpm = if cpu { s.cpu_rpm } else { s.gpu_rpm };
            if let Some(v) = rpm {
                if v == 0 {
                    if !zero {
                        events.push(event(
                            s.at_ms,
                            end_ms,
                            EventSeverity::Critical,
                            "fan",
                            format!("{name} 风扇转速读数为 0 RPM"),
                        ));
                        zero = true;
                    }
                } else if zero {
                    events.push(event(
                        s.at_ms,
                        end_ms,
                        EventSeverity::Info,
                        "fan",
                        format!("{name} 风扇转速恢复（{v} RPM）"),
                    ));
                    zero = false;
                }
            }
        }
    }

    // Current state at the newest sample.
    if input.stalled {
        events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Critical,
            "channel",
            "采样线程超过 10 s 无心跳（硬件通道无响应）".to_string(),
        ));
    }
    if let Some(err) = input.channel_error {
        events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Critical,
            "channel",
            format!("通道错误：{err}"),
        ));
    }
    match input.snapshot.health {
        ChannelHealth::Unavailable => events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Critical,
            "channel",
            "设备不可用（通道不可用）".to_string(),
        )),
        ChannelHealth::Degraded => events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Warn,
            "channel",
            "通道降级（连续失败后进入只读重试）".to_string(),
        )),
        _ => {}
    }
    match input.snapshot.fail_safe {
        FailSafeState::Tripped => events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Critical,
            "failsafe",
            format!("失效保护已触发（当前 {}）", input.snapshot.mode.display_name()),
        )),
        FailSafeState::Warning => events.push(event(
            end_ms,
            end_ms,
            EventSeverity::Warn,
            "failsafe",
            "失效保护处于预警状态".to_string(),
        )),
        FailSafeState::Idle => {}
    }
    events.sort_by_key(|e| e.at_ms);
    if events.len() > MAX_EVENTS {
        let skip = events.len() - MAX_EVENTS;
        events.drain(0..skip);
    }
    events
}

// ---------------------------------------------------------------------------
// JSON export
// ---------------------------------------------------------------------------

impl DiagReport {
    /// Self-contained, desensitised JSON report. It intentionally excludes
    /// user paths, user names and other machine identifiers.
    pub fn to_json(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.key("schema_version");
        w.string(SCHEMA_VERSION);
        w.key("generated_at");
        w.string(&self.generated_at);
        w.key("read_only");
        w.bool(true);
        w.key("eval_ms");
        w.int(self.eval_ms as i64);

        w.key("window");
        w.begin_object();
        w.key("id");
        w.string(self.window.short_label());
        w.key("label");
        w.string(self.window.label());
        w.key("requested_ms");
        w.int(self.window.window_ms() as i64);
        w.key("actual_ms");
        w.int(self.metrics.span_ms as i64);
        w.key("sample_count");
        w.int(self.metrics.sample_count as i64);
        w.key("configured_sample_period_ms");
        w.int(self.sample_period_ms as i64);
        w.key("median_interval_ms");
        w.int(self.metrics.median_interval_ms as i64);
        w.key("hidden");
        w.bool(self.hidden);
        w.end_object();

        w.key("device");
        w.begin_object();
        w.key("model");
        w.string(&self.device_name);
        w.key("bios");
        w.string(&self.bios);
        w.key("ec");
        w.null();
        w.key("driver");
        w.null();
        w.key("gpu_temperature_source");
        w.opt_string(self.gpu_source.as_deref());
        w.key("backend");
        w.string(&self.backend);
        w.key("admin");
        w.bool(self.admin);
        w.key("simulated");
        w.bool(self.simulated);
        w.key("safe_mode");
        w.bool(self.safe_mode);
        w.key("app_version");
        w.string(&self.app_version);
        w.end_object();

        w.key("context");
        w.begin_object();
        w.key("mode");
        w.string(self.mode.name());
        w.key("mode_label");
        w.string(self.mode.display_name());
        w.key("fail_safe");
        w.string(self.fail_safe.label());
        w.key("channel_health");
        w.string(self.health.label());
        w.key("stalled");
        w.bool(self.stalled);
        w.key("channel_error");
        w.opt_string(self.channel_error.as_deref());
        w.key("ustt_balanced_works");
        w.opt_bool(self.ustt);
        w.key("active_curve");
        w.string(&self.curve_source);
        w.key("reads");
        w.int(self.stats.reads as i64);
        w.key("writes");
        w.int(self.stats.writes as i64);
        w.key("failures");
        w.int(self.stats.failures as i64);
        w.key("ambient_c");
        w.string("N/A（未采集）");
        w.key("power_source");
        w.string("N/A（未采集）");
        w.key("power_plan");
        w.string("N/A（未采集）");
        w.key("gpu_power");
        w.string("N/A（未接入）");
        w.key("fans");
        w.begin_array();
        for fan in &self.fans {
            w.begin_object();
            w.key("fan_id");
            w.int(fan.fan_id as i64);
            w.key("role");
            w.string(fan.role.name());
            w.key("role_source");
            w.string(fan.role_source.name());
            w.key("sensor_ids");
            w.begin_array();
            for s in &fan.sensor_ids {
                w.int(*s as i64);
            }
            w.end_array();
            w.end_object();
        }
        w.end_array();
        w.end_object();

        w.key("verdict");
        w.begin_object();
        w.key("status");
        w.string(self.verdict.code());
        w.key("label");
        w.string(self.verdict.label());
        w.key("summary");
        w.string(&self.summary);
        w.key("pass");
        w.int(self.pass_count() as i64);
        w.key("warn");
        w.int(self.warn_count() as i64);
        w.key("fail");
        w.int(self.fail_count() as i64);
        w.key("not_applicable");
        w.int(self.na_count() as i64);
        w.end_object();

        w.key("snapshot");
        w.begin_object();
        w.key("cpu_c");
        w.opt_int(self.snapshot.cpu_c.map(|v| v as i64));
        w.key("gpu_c");
        w.opt_int(self.snapshot.gpu_c.map(|v| v as i64));
        w.key("cpu_rpm");
        w.opt_int(self.snapshot.cpu_rpm.map(|v| v as i64));
        w.key("gpu_rpm");
        w.opt_int(self.snapshot.gpu_rpm.map(|v| v as i64));
        w.key("cpu_fan_speed");
        w.opt_int(self.snapshot.cpu_fan_speed.map(|v| v as i64));
        w.key("gpu_fan_speed");
        w.opt_int(self.snapshot.gpu_fan_speed.map(|v| v as i64));
        w.key("cpu_fan_percent");
        w.opt_int(self.snapshot.cpu_fan_percent.map(|v| v as i64));
        w.key("gpu_fan_percent");
        w.opt_int(self.snapshot.gpu_fan_percent.map(|v| v as i64));
        w.end_object();

        let m = &self.metrics;
        w.key("metrics");
        w.begin_object();
        w.key("sample_count");
        w.int(m.sample_count as i64);
        w.key("span_ms");
        w.int(m.span_ms as i64);
        w.key("median_interval_ms");
        w.int(m.median_interval_ms as i64);
        w.key("mode_changes");
        w.int(m.mode_changes as i64);
        w.key("cpu_min");
        w.opt_int(m.cpu_min.map(|v| v as i64));
        w.key("cpu_max");
        w.opt_int(m.cpu_max.map(|v| v as i64));
        w.key("cpu_avg");
        w.opt_int(m.cpu_avg.map(|v| v as i64));
        w.key("cpu_missing");
        w.int(m.cpu_missing as i64);
        w.key("gpu_min");
        w.opt_int(m.gpu_min.map(|v| v as i64));
        w.key("gpu_max");
        w.opt_int(m.gpu_max.map(|v| v as i64));
        w.key("gpu_avg");
        w.opt_int(m.gpu_avg.map(|v| v as i64));
        w.key("gpu_missing");
        w.int(m.gpu_missing as i64);
        w.key("cpu_rpm_min");
        w.opt_int(m.cpu_rpm_min.map(|v| v as i64));
        w.key("cpu_rpm_max");
        w.opt_int(m.cpu_rpm_max.map(|v| v as i64));
        w.key("cpu_rpm_avg");
        w.opt_int(m.cpu_rpm_avg.map(|v| v as i64));
        w.key("cpu_rpm_missing");
        w.int(m.cpu_rpm_missing as i64);
        w.key("cpu_rpm_zero");
        w.int(m.cpu_rpm_zero as i64);
        w.key("gpu_rpm_min");
        w.opt_int(m.gpu_rpm_min.map(|v| v as i64));
        w.key("gpu_rpm_max");
        w.opt_int(m.gpu_rpm_max.map(|v| v as i64));
        w.key("gpu_rpm_avg");
        w.opt_int(m.gpu_rpm_avg.map(|v| v as i64));
        w.key("gpu_rpm_missing");
        w.int(m.gpu_rpm_missing as i64);
        w.key("gpu_rpm_zero");
        w.int(m.gpu_rpm_zero as i64);
        w.end_object();

        w.key("checks");
        w.begin_array();
        for c in &self.checks {
            w.begin_object();
            w.key("id");
            w.string(c.id);
            w.key("title");
            w.string(c.title);
            w.key("status");
            w.string(c.status.code());
            w.key("status_label");
            w.string(c.status.label());
            w.key("measured");
            w.string(&c.measured);
            w.key("criterion");
            w.string(c.criterion);
            w.key("note");
            w.string(&c.note);
            w.end_object();
        }
        w.end_array();

        w.key("events");
        w.begin_array();
        for e in &self.events {
            w.begin_object();
            w.key("at_ms");
            w.int(e.at_ms as i64);
            w.key("offset_ms");
            w.int(e.offset_ms);
            w.key("severity");
            w.string(e.severity.code());
            w.key("kind");
            w.string(e.kind);
            w.key("detail");
            w.string(&e.detail);
            w.end_object();
        }
        w.end_array();

        w.key("telemetry");
        w.begin_array();
        let first = self.telemetry.first().map(|s| s.at_ms).unwrap_or(0);
        for s in &self.telemetry {
            w.begin_object();
            w.key("t_ms");
            w.int(s.at_ms.saturating_sub(first) as i64);
            w.key("cpu_c");
            w.opt_int(s.cpu_c.map(|v| v as i64));
            w.key("gpu_c");
            w.opt_int(s.gpu_c.map(|v| v as i64));
            w.key("cpu_rpm");
            w.opt_int(s.cpu_rpm.map(|v| v as i64));
            w.key("gpu_rpm");
            w.opt_int(s.gpu_rpm.map(|v| v as i64));
            w.key("mode");
            w.string(s.mode.name());
            w.end_object();
        }
        w.end_array();

        w.key("baseline");
        w.null();

        w.key("limitations");
        w.begin_array();
        for l in &self.limitations {
            w.string(l);
        }
        w.end_array();

        w.end_object();
        w.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AwccDeviceStats, FanRoleSource, ThermalSnapshot};
    use crate::protocol::ThermalMode;
    use crate::settings::AppSettings;

    fn sample(i: u64, cpu: Option<i16>, gpu: Option<i16>, crpm: Option<u16>, grpm: Option<u16>) -> HistorySample {
        HistorySample {
            at_ms: i * 1000,
            cpu_c: cpu,
            gpu_c: gpu,
            cpu_rpm: crpm,
            gpu_rpm: grpm,
            mode: ThermalMode::GMode,
        }
    }

    fn fans() -> Vec<FanDescriptor> {
        vec![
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
        ]
    }

    fn settings(mode: ThermalMode) -> AppSettings {
        let mut s = AppSettings::default();
        s.mode = mode;
        s
    }

    fn base_report(samples: &[HistorySample], mode: ThermalMode) -> DiagReport {
        let fans = fans();
        let settings = settings(mode);
        let stats = AwccDeviceStats {
            reads: 1200,
            writes: 20,
            failures: 0,
            health: ChannelHealth::Ok,
            ustt_balanced_works: Some(true),
        };
        let snapshot = ThermalSnapshot {
            sequence: 300,
            at_ms: samples.last().map(|s| s.at_ms).unwrap_or(0),
            cpu_c: Some(65),
            gpu_c: Some(55),
            cpu_rpm: Some(2400),
            gpu_rpm: Some(2300),
            mode,
            health: ChannelHealth::Ok,
            fail_safe: FailSafeState::Idle,
            cpu_fan_speed: Some(150),
            gpu_fan_speed: Some(140),
            cpu_fan_percent: None,
            gpu_fan_percent: None,
        };
        let input = DiagInput {
            generated_at: "2026-12-19 15:00:00.000",
            app_version: "3.0.1",
            eval_ms: 3,
            device_name: "Dell Inc. Dell G15 5510",
            bios: "BIOS 1.43.0",
            backend: "WMI",
            gpu_source: Some("NVIDIA GeForce RTX 3050 Ti Laptop GPU"),
            admin: true,
            simulated: false,
            safe_mode: false,
            hidden: false,
            sample_period_ms: 1000,
            stalled: false,
            channel_error: None,
            stats: &stats,
            fans: &fans,
            settings: &settings,
            snapshot,
            samples,
            window: DiagWindow::FiveMinutes,
        };
        build_report(&input)
    }

    fn healthy_samples() -> Vec<HistorySample> {
        let mut v = Vec::new();
        for i in 0..120u64 {
            let cpu = 60 + (i % 5) as i16;
            let gpu = 50 + (i % 4) as i16;
            v.push(sample(
                i,
                Some(cpu),
                Some(gpu),
                Some(2300 + (i % 7) as u16 * 10),
                Some(2200 + (i % 5) as u16 * 10),
            ));
        }
        v
    }

    #[test]
    fn healthy_window_is_ok_and_marks_write_requiring_checks_not_applicable() {
        let samples = healthy_samples();
        let report = base_report(&samples, ThermalMode::GMode);
        assert_eq!(report.verdict, DiagVerdict::Ok, "summary: {}", report.summary);
        assert_eq!(report.check("channel_health").unwrap().status, CheckStatus::Pass);
        assert_eq!(report.check("sensor_activity").unwrap().status, CheckStatus::Pass);
        assert_eq!(report.check("fan_rpm_readings").unwrap().status, CheckStatus::Pass);
        assert_eq!(report.check("thermal_headroom").unwrap().status, CheckStatus::Pass);
        // G mode is firmware-controlled: the software curve does not apply.
        let curve = report.check("curve_consistency").unwrap();
        assert_eq!(curve.status, CheckStatus::NotApplicable);
        assert!(curve.measured.contains("固件控制"));
        // Write-requiring tests never run in the read-only page.
        for id in ["pwm_step_response", "pwm_stability", "cooling_efficiency"] {
            assert_eq!(report.check(id).unwrap().status, CheckStatus::NotApplicable);
        }
        assert_eq!(report.pass_count(), 4);
        assert_eq!(report.na_count(), 4);
        assert!(report.summary.contains("通过"));
        assert_eq!(report.metrics.sample_count, 120);
        assert_eq!(report.metrics.median_interval_ms, 1000);
        assert_eq!(report.metrics.cpu_max, Some(64));
        assert_eq!(report.metrics.gpu_avg, Some(52)); // 50..53, equal counts → 51.5 rounds to 52
    }

    #[test]
    fn overheating_window_fails_thermal_check() {
        let mut samples = healthy_samples();
        for s in samples.iter_mut().skip(80) {
            s.cpu_c = Some(97);
        }
        let report = base_report(&samples, ThermalMode::GMode);
        assert_eq!(report.verdict, DiagVerdict::Critical);
        let thermal = report.check("thermal_headroom").unwrap();
        assert_eq!(thermal.status, CheckStatus::Fail);
        assert!(thermal.measured.contains("97"));
        // Threshold crossing is recorded as an event.
        assert!(report
            .events
            .iter()
            .any(|e| e.kind == "threshold" && e.detail.contains("CPU") && e.severity == EventSeverity::Warn));
    }

    #[test]
    fn missing_temperatures_are_reported_without_interpolation() {
        let mut samples = healthy_samples();
        for s in samples.iter_mut().skip(60) {
            s.gpu_c = None;
        }
        let report = base_report(&samples, ThermalMode::GMode);
        assert_eq!(report.verdict, DiagVerdict::Warning);
        assert_eq!(report.check("sensor_activity").unwrap().status, CheckStatus::Warn);
        assert_eq!(report.metrics.gpu_missing, 60);
        assert!(report
            .events
            .iter()
            .any(|e| e.kind == "sensor" && e.detail.contains("GPU") && e.severity == EventSeverity::Warn));
    }

    #[test]
    fn channel_problem_and_failsafe_trip_are_critical() {
        let samples = healthy_samples();
        let fans = fans();
        let settings = settings(ThermalMode::GMode);
        let stats = AwccDeviceStats {
            reads: 100,
            writes: 3,
            failures: 4,
            health: ChannelHealth::Unavailable,
            ustt_balanced_works: None,
        };
        let snapshot = ThermalSnapshot {
            cpu_c: Some(70),
            gpu_c: Some(60),
            mode: ThermalMode::GMode,
            health: ChannelHealth::Unavailable,
            fail_safe: FailSafeState::Tripped,
            ..Default::default()
        };
        let input = DiagInput {
            generated_at: "2026-12-19 15:00:00.000",
            app_version: "3.0.1",
            eval_ms: 1,
            device_name: "Dell",
            bios: "1.43.0",
            backend: "WMI",
            gpu_source: None,
            admin: true,
            simulated: false,
            safe_mode: false,
            hidden: false,
            sample_period_ms: 1000,
            stalled: true,
            channel_error: Some("RPC 超时"),
            stats: &stats,
            fans: &fans,
            settings: &settings,
            snapshot,
            samples: &samples,
            window: DiagWindow::FiveMinutes,
        };
        let report = build_report(&input);
        assert_eq!(report.verdict, DiagVerdict::Critical);
        assert_eq!(report.check("channel_health").unwrap().status, CheckStatus::Fail);
        assert_eq!(report.check("thermal_headroom").unwrap().status, CheckStatus::Fail);
        assert!(report
            .events
            .iter()
            .any(|e| e.kind == "channel" && e.severity == EventSeverity::Critical));
        assert!(report
            .events
            .iter()
            .any(|e| e.kind == "failsafe" && e.severity == EventSeverity::Critical));
    }

    #[test]
    fn curve_consistency_compares_commanded_duty_with_the_curve_target() {
        let samples = healthy_samples();
        let fans = fans();
        let mut settings = settings(ThermalMode::Custom);
        settings.curve_enabled = true;
        // Curve: 60℃ -> 153, 80℃ -> 204.  Flat so the target is exact at 65/55.
        settings.cpu_curve = vec![
            crate::settings::CurvePointSetting { temp_c: 40, speed: 102 },
            crate::settings::CurvePointSetting { temp_c: 90, speed: 102 },
        ];
        settings.gpu_curve = vec![
            crate::settings::CurvePointSetting { temp_c: 40, speed: 102 },
            crate::settings::CurvePointSetting { temp_c: 90, speed: 102 },
        ];
        let stats = AwccDeviceStats {
            reads: 10,
            writes: 1,
            failures: 0,
            health: ChannelHealth::Ok,
            ustt_balanced_works: Some(true),
        };
        let make = |cpu_speed: u32| {
            let snapshot = ThermalSnapshot {
                cpu_c: Some(65),
                gpu_c: Some(55),
                cpu_rpm: Some(2400),
                gpu_rpm: Some(2300),
                mode: ThermalMode::Custom,
                health: ChannelHealth::Ok,
                fail_safe: FailSafeState::Idle,
                cpu_fan_speed: Some(cpu_speed),
                gpu_fan_speed: Some(102),
                ..Default::default()
            };
            let input = DiagInput {
                generated_at: "t",
                app_version: "v",
                eval_ms: 0,
                device_name: "Dell",
                bios: "b",
                backend: "WMI",
                gpu_source: None,
                admin: true,
                simulated: false,
                safe_mode: false,
                hidden: false,
                sample_period_ms: 1000,
                stalled: false,
                channel_error: None,
                stats: &stats,
                fans: &fans,
                settings: &settings,
                snapshot,
                samples: &samples,
                window: DiagWindow::FiveMinutes,
            };
            build_report(&input)
        };
        let ok = make(102);
        assert_eq!(ok.check("curve_consistency").unwrap().status, CheckStatus::Pass);
        let off = make(40); // deviation 62/255 = 24.3% > 5%
        let c = off.check("curve_consistency").unwrap();
        assert_eq!(c.status, CheckStatus::Warn);
        assert!(c.measured.contains("CPU 目标 102 / 写入 40"), "{}", c.measured);
    }

    #[test]
    fn json_export_is_parseable_and_contains_the_report_sections() {
        let samples = healthy_samples();
        let report = base_report(&samples, ThermalMode::GMode);
        let text = report.to_json();
        let parsed = crate::json::parse(&text).expect("report JSON must parse");
        assert_eq!(parsed.get("schema_version").and_then(|v| v.as_str()), Some("1.0"));
        assert_eq!(parsed.get("read_only").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            parsed.get("verdict").and_then(|v| v.get("status")).and_then(|v| v.as_str()),
            Some("ok")
        );
        let checks = parsed.get("checks").and_then(|v| v.as_arr()).unwrap();
        assert_eq!(checks.len(), 8);
        let telemetry = parsed.get("telemetry").and_then(|v| v.as_arr()).unwrap();
        assert_eq!(telemetry.len(), 120);
        assert!(parsed.get("baseline").is_some());
        let context = parsed.get("context").unwrap();
        assert_eq!(context.get("ambient_c").and_then(|v| v.as_str()), Some("N/A（未采集）"));
        // Missing readings must be exported as null, never as a made-up number.
        let mut samples = healthy_samples();
        samples[0].gpu_c = None;
        let r = base_report(&samples, ThermalMode::GMode);
        let parsed = crate::json::parse(&r.to_json()).unwrap();
        let first = &parsed.get("telemetry").unwrap().as_arr().unwrap()[0];
        assert!(first.get("gpu_c").map(|v| v.as_str().is_none() && v.as_i64().is_none()).unwrap_or(false));
    }

    #[test]
    fn metrics_ignore_missing_values_and_do_not_bridge_gaps_in_event_offsets() {
        let samples = vec![
            sample(0, Some(50), Some(40), Some(2000), Some(1900)),
            sample(1, Some(52), None, Some(0), Some(1910)),
            sample(3, Some(54), Some(42), Some(2100), Some(1920)),
        ];
        let m = compute_metrics(&samples);
        assert_eq!(m.sample_count, 3);
        assert_eq!(m.span_ms, 3000);
        assert_eq!(m.median_interval_ms, 2000);
        assert_eq!(m.cpu_avg, Some(52));
        assert_eq!(m.gpu_missing, 1);
        assert_eq!(m.cpu_rpm_zero, 1);
        let report = base_report(&samples, ThermalMode::GMode);
        // Newest sample at 3000 ms: the 0-RPM sample is at -2000 ms.
        assert!(report
            .events
            .iter()
            .any(|e| e.kind == "fan" && e.offset_ms == -2000 && e.severity == EventSeverity::Critical));
        assert!(report.events.iter().all(|e| e.offset_ms <= 0));
    }

    #[test]
    fn empty_window_does_not_panic_and_reports_failure() {
        let report = base_report(&[], ThermalMode::Balanced);
        assert_eq!(report.verdict, DiagVerdict::Critical);
        assert_eq!(report.check("sensor_activity").unwrap().status, CheckStatus::Fail);
        assert_eq!(report.metrics.sample_count, 0);
        let _ = crate::json::parse(&report.to_json()).unwrap();
    }
}
