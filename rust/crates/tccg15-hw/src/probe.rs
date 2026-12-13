//! Read-only hardware probe and the Markdown self-check report.

use std::time::{Duration, Instant};

use tccg15_core::devices::{discover_fans, AwccChannel, AwccDevice, AwccDeviceOptions};
use tccg15_core::model::{AwccDeviceStats, FanDescriptor, FanRole};
use tccg15_core::protocol::*;
use tccg15_win::sys;
use tccg15_win::types::SYSTEMTIME;

fn trace(message: &str) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("TCCG15_WMI_TRACE").is_some()) {
        return;
    }
    use std::io::Write;
    let path = std::env::temp_dir().join("tccg15-wmi.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProbeOptions {
    pub scan_sensors: bool,
    pub is_admin: bool,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            scan_sensors: true,
            is_admin: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SensorReading {
    pub id: u32,
    pub temp_c: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct ProbeReport {
    pub at: SYSTEMTIME,
    pub is_admin: bool,
    pub opened: bool,
    pub error: Option<String>,
    pub fans: Vec<FanDescriptor>,
    pub sensors: Vec<SensorReading>,
    pub in_param_names: Vec<(String, Option<String>)>,
    pub latency_ms: Vec<(String, f64)>,
    pub stats: AwccDeviceStats,
}

impl ProbeReport {
    pub fn to_markdown(&self) -> String {
        let mut md = Md(String::new());

        md.line("## TCC-G15 硬件自检报告");
        md.blank();
        md.line(&format!("- 时间:{}", format_time(&self.at)));
        if self.is_admin {
            md.line("- 管理员权限:是");
        } else {
            md.line("- 管理员权限:**否**(硬件访问会被拒绝)");
        }
        if self.opened {
            md.line("- WMI 通道:已打开");
        } else {
            md.line("- WMI 通道:**打开失败**");
        }
        if let Some(err) = &self.error {
            if !err.is_empty() {
                md.line(&format!("- 错误:{err}"));
            }
        }
        md.line(&format!(
            "- 读取 / 写入 / 失败:{} / {} / {}",
            self.stats.reads, self.stats.writes, self.stats.failures
        ));
        let ustt = match self.stats.ustt_balanced_works {
            None => "未探测(只读模式不会写)",
            Some(true) => "可用",
            Some(false) => "不可用,退回 151",
        };
        md.line(&format!("- USTT 平衡补丁(160):{ustt}"));
        md.blank();

        md.line("### 方法入参名(用于 C# COM 调用)");
        md.blank();
        md.line("| 方法 | 入参名 |");
        md.line("|---|---|");
        if self.in_param_names.is_empty() {
            md.line("| — | 未采集 |");
        } else {
            for (method, name) in &self.in_param_names {
                match name {
                    Some(n) if !n.is_empty() => md.line(&format!("| `{method}` | `{n}` |")),
                    _ => md.line(&format!("| `{method}` | 未发现(将尝试 arg2/arg/Arg0) |")),
                }
            }
        }
        md.blank();

        md.line("### 往返延迟");
        md.blank();
        md.line("| 调用 | 中位延迟 |");
        md.line("|---|---|");
        if self.latency_ms.is_empty() {
            md.line("| — | 未采集 |");
        } else {
            for (call, ms) in &self.latency_ms {
                md.line(&format!("| `{call}` | {ms:.2} ms |"));
            }
        }
        md.blank();

        md.line(&format!("### 风扇({} 个)", self.fans.len()));
        md.blank();
        if self.fans.is_empty() {
            md.line("> 没有发现任何风扇。请确认是否以管理员身份运行,以及机型是否支持。");
        } else {
            md.line("| # | fanId | 角色 | 依据 | 关联传感器 | 首个传感器温度 |");
            md.line("|---|---|---|---|---|---|");
            for fan in &self.fans {
                let sensors: Vec<String> = fan.sensor_ids.iter().map(|s| s.to_string()).collect();
                let temp = fan
                    .primary_sensor()
                    .and_then(|id| self.sensors.iter().find(|s| s.id == id))
                    .and_then(|s| s.temp_c)
                    .map(|t| format!("{t} ℃"))
                    .unwrap_or_else(|| "—".to_string());
                md.line(&format!(
                    "| {} | {}(0x{:X}) | {} | {} | [{}] | {} |",
                    fan.index + 1,
                    fan.fan_id,
                    fan.fan_id,
                    fan_role_name(fan.role),
                    fan.role_source.name(),
                    sensors.join(", "),
                    temp
                ));
            }
        }
        md.blank();

        md.line(&format!("### 传感器扫描({}–{})", SENSOR_FIRST, SENSOR_LAST));
        md.blank();
        let valid: Vec<&SensorReading> = self.sensors.iter().filter(|s| s.temp_c.is_some()).collect();
        md.line(&format!("- 有读数:{}/{}", valid.len(), self.sensors.len()));
        if !valid.is_empty() {
            md.blank();
            md.line("| sensorId | 温度 |");
            md.line("|---|---|");
            for sensor in valid {
                md.line(&format!("| {} | {} ℃ |", sensor.id, sensor.temp_c.unwrap()));
            }
        }

        md.0
    }
}

struct Md(String);

impl Md {
    fn line(&mut self, s: &str) {
        self.0.push_str(s);
        self.0.push_str("\r\n");
    }
    fn blank(&mut self) {
        self.0.push_str("\r\n");
    }
}

fn fan_role_name(role: FanRole) -> &'static str {
    role.name()
}

fn format_time(st: &SYSTEMTIME) -> String {
    let offset = local_offset_minutes();
    let sign = if offset >= 0 { '+' } else { '-' };
    let offset = offset.abs();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, sign,
        offset / 60,
        offset % 60
    )
}

/// Exact local offset from the difference between UTC and local civil time.
fn local_offset_minutes() -> i32 {
    let local = sys::local_time();
    let utc = sys::system_time();
    (civil_minutes(&local) - civil_minutes(&utc)) as i32
}

fn civil_minutes(st: &SYSTEMTIME) -> i64 {
    let mut days: i64 = 0;
    for year in 1..st.wYear as i64 {
        days += if is_leap(year) { 366 } else { 365 };
    }
    const MONTH_DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    for month in 1..st.wMonth as i64 {
        days += MONTH_DAYS[(month - 1) as usize];
        if month == 2 && is_leap(st.wYear as i64) {
            days += 1;
        }
    }
    days += (st.wDay as i64) - 1;
    days * 1440 + st.wHour as i64 * 60 + st.wMinute as i64
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Run the read-only probe. Never writes to the hardware.
pub fn run(
    mut channel: Box<dyn AwccChannel>,
    options: ProbeOptions,
    in_param_names: Vec<(String, Option<String>)>,
) -> ProbeReport {
    let opened = channel.is_open();
    let mut fans = Vec::new();
    let mut sensors = Vec::new();
    let mut error = None;
    let stats;

    if !opened {
        error = Some("通道未打开。".to_string());
        stats = AwccDeviceStats {
            reads: 0,
            writes: 0,
            failures: 0,
            health: tccg15_core::model::ChannelHealth::Unknown,
            ustt_balanced_works: None,
        };
    } else {
        trace("probe: device create");
        let mut device = AwccDevice::new(channel, AwccDeviceOptions::default());
        trace("probe: discovery");
        fans = discover_fans(&mut device, 0);
        trace(&format!("probe: fans={}", fans.len()));
        if options.scan_sensors {
            trace("probe: scan sensors");
            for id in SENSOR_FIRST..=SENSOR_LAST {
                sensors.push(SensorReading {
                    id,
                    temp_c: device.read_temperature(0, id),
                });
            }
        }
        trace("probe: sensors done");
        stats = device.stats();
        channel = device.into_channel();
    }

    let latency_ms = measure_latency(&mut *channel, &fans, &sensors);

    ProbeReport {
        at: sys::local_time(),
        is_admin: options.is_admin,
        opened,
        error,
        fans,
        sensors,
        in_param_names,
        latency_ms,
        stats,
    }
}

fn measure_latency(
    channel: &mut dyn AwccChannel,
    fans: &[FanDescriptor],
    sensors: &[SensorReading],
) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let sensor_id = sensors
        .iter()
        .find(|s| s.temp_c.is_some())
        .map(|s| s.id)
        .unwrap_or(KNOWN_CPU_SENSOR);

    let mut samples = Vec::with_capacity(5);
    for _ in 0..5 {
        let start = Instant::now();
        let _ = channel.invoke(
            AwccMethod::ThermalInformation,
            sensor_temperature_arg(sensor_id),
        );
        samples.push(start.elapsed());
    }
    out.push((
        format!("Thermal_Information(sensor {sensor_id})"),
        median_ms(&samples),
    ));

    if let Some(fan) = fans.first() {
        let mut samples = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = Instant::now();
            let _ = channel.invoke(AwccMethod::FanSensors, fan_sensor_count_arg(fan.fan_id));
            samples.push(start.elapsed());
        }
        out.push((
            format!("GetFanSensors(fan {})", fan.fan_id),
            median_ms(&samples),
        ));
    }
    out
}

fn median_ms(samples: &[Duration]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut values: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    values[values.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimulatedChannel;

    #[test]
    fn probe_report_contains_fans() {
        let report = run(
            Box::new(SimulatedChannel::new()),
            ProbeOptions::default(),
            vec![("Thermal_Information".into(), Some("arg2".into()))],
        );
        let md = report.to_markdown();
        assert!(md.contains("## TCC-G15 硬件自检报告"));
        assert!(md.contains("50(0x32)"));
        assert!(md.contains("GetFanSensors(fan 50)"));
        assert!(md.contains("有读数:2/48"));
    }
}
