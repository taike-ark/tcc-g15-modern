//! Shared value types: snapshots, samples, channel health, fan descriptors.

use crate::protocol::ThermalMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ChannelHealth {
    #[default]
    Unknown,
    Ok,
    Degraded,
    Unavailable,
}

impl ChannelHealth {
    pub fn is_usable(self) -> bool {
        matches!(self, ChannelHealth::Ok | ChannelHealth::Degraded)
    }
    pub fn label(self) -> &'static str {
        match self {
            ChannelHealth::Unknown => "未知",
            ChannelHealth::Ok => "正常",
            ChannelHealth::Degraded => "降级",
            ChannelHealth::Unavailable => "不可用",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FailSafeState {
    #[default]
    Idle,
    Warning,
    Tripped,
}

impl FailSafeState {
    pub fn label(self) -> &'static str {
        match self {
            FailSafeState::Idle => "待命",
            FailSafeState::Warning => "预警",
            FailSafeState::Tripped => "已触发",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FailSafeReason {
    #[default]
    None,
    Temperature,
    SensorFailure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FanRole {
    #[default]
    Unknown,
    Cpu,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FanRoleSource {
    #[default]
    None,
    Sensor,
    Hint,
    Conflict,
}

impl FanRole {
    pub fn name(self) -> &'static str {
        match self {
            FanRole::Unknown => "Unknown",
            FanRole::Cpu => "Cpu",
            FanRole::Gpu => "Gpu",
        }
    }
}

impl FanRoleSource {
    pub fn name(self) -> &'static str {
        match self {
            FanRoleSource::None => "None",
            FanRoleSource::Sensor => "Sensor",
            FanRoleSource::Hint => "Hint",
            FanRoleSource::Conflict => "Conflict",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FanDescriptor {
    pub index: u32,
    pub fan_id: u32,
    pub name: String,
    pub role: FanRole,
    pub role_source: FanRoleSource,
    pub sensor_ids: Vec<u32>,
}

impl FanDescriptor {
    pub fn primary_sensor(&self) -> Option<u32> {
        self.sensor_ids.first().copied()
    }
    pub fn role_label(&self) -> &'static str {
        match self.role {
            FanRole::Cpu => "CPU",
            FanRole::Gpu => "GPU",
            FanRole::Unknown => "未知",
        }
    }
}

/// One sampled frame. `Copy` so it can be published through a seqlock without
/// allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThermalSnapshot {
    pub sequence: u64,
    pub at_ms: u64,
    pub cpu_c: Option<i32>,
    pub gpu_c: Option<i32>,
    pub cpu_rpm: Option<u32>,
    pub gpu_rpm: Option<u32>,
    pub mode: ThermalMode,
    pub health: ChannelHealth,
    pub fail_safe: FailSafeState,
    pub cpu_fan_speed: Option<u32>,
    pub gpu_fan_speed: Option<u32>,
    pub cpu_fan_percent: Option<u32>,
    pub gpu_fan_percent: Option<u32>,
}

impl Default for ThermalSnapshot {
    fn default() -> Self {
        Self {
            sequence: 0,
            at_ms: 0,
            cpu_c: None,
            gpu_c: None,
            cpu_rpm: None,
            gpu_rpm: None,
            mode: ThermalMode::Custom,
            health: ChannelHealth::Unknown,
            fail_safe: FailSafeState::Idle,
            cpu_fan_speed: None,
            gpu_fan_speed: None,
            cpu_fan_percent: None,
            gpu_fan_percent: None,
        }
    }
}

impl ThermalSnapshot {
    pub fn has_temperatures(&self) -> bool {
        self.cpu_c.is_some() && self.gpu_c.is_some()
    }
    pub fn is_device_usable(&self) -> bool {
        self.health.is_usable()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SensorSample {
    pub cpu_c: Option<i32>,
    pub gpu_c: Option<i32>,
}

impl SensorSample {
    pub const fn both(cpu_c: i32, gpu_c: i32) -> Self {
        Self {
            cpu_c: Some(cpu_c),
            gpu_c: Some(gpu_c),
        }
    }
    pub fn has_cpu(&self) -> bool {
        self.cpu_c.is_some()
    }
    pub fn has_gpu(&self) -> bool {
        self.gpu_c.is_some()
    }
    pub fn has_any_failure(&self) -> bool {
        self.cpu_c.is_none() || self.gpu_c.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AwccDeviceStats {
    pub reads: u64,
    pub writes: u64,
    pub failures: u64,
    pub health: ChannelHealth,
    pub ustt_balanced_works: Option<bool>,
}

pub const FAN_HINT_TABLE: &[(u32, FanRole)] = &[(50, FanRole::Cpu), (51, FanRole::Gpu)];

/// Resolve a fan's role: sensor evidence first, then the model hint table.
pub fn resolve_role(fan_id: u32, sensor_ids: &[u32]) -> (FanRole, FanRoleSource) {
    let sensor_role = {
        let first = sensor_ids.first().and_then(|&s| match s {
            1 => Some(FanRole::Cpu),
            6 => Some(FanRole::Gpu),
            _ => None,
        });
        match first {
            Some(r) => Some(r),
            None => {
                let has_cpu = sensor_ids.iter().any(|&s| s == 1);
                let has_gpu = sensor_ids.iter().any(|&s| s == 6);
                match (has_cpu, has_gpu) {
                    (true, false) => Some(FanRole::Cpu),
                    (false, true) => Some(FanRole::Gpu),
                    _ => None,
                }
            }
        }
    };
    let hint_role = FAN_HINT_TABLE.iter().find(|(id, _)| *id == fan_id).map(|(_, r)| *r);

    match (sensor_role, hint_role) {
        (Some(a), Some(b)) if a != b => (FanRole::Unknown, FanRoleSource::Conflict),
        (Some(a), Some(_)) => (a, FanRoleSource::Sensor),
        (Some(a), None) => (a, FanRoleSource::Sensor),
        (None, Some(b)) => (b, FanRoleSource::Hint),
        (None, None) => (FanRole::Unknown, FanRoleSource::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles() {
        assert_eq!(resolve_role(50, &[1]), (FanRole::Cpu, FanRoleSource::Sensor));
        assert_eq!(resolve_role(51, &[6]), (FanRole::Gpu, FanRoleSource::Sensor));
        assert_eq!(resolve_role(50, &[]), (FanRole::Cpu, FanRoleSource::Hint));
        assert_eq!(resolve_role(51, &[]), (FanRole::Gpu, FanRoleSource::Hint));
        assert_eq!(
            resolve_role(50, &[6]),
            (FanRole::Unknown, FanRoleSource::Conflict)
        );
    }
}
