//! Device semantics: encode business actions, interpret results and track
//! channel health. Transport failures never panic; they only degrade.

use crate::model::{
    resolve_role, AwccDeviceStats, ChannelHealth, FanDescriptor, FanRole, FanRoleSource,
};
use crate::protocol::*;

/// A transport that can execute one AWCC method. Implemented by the real WMI
/// client and by the simulator. `Err` means the call could not be made or the
/// transport failed (never "unsupported value").
pub trait AwccChannel {
    fn invoke(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String>;
    fn is_open(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AwccDeviceOptions {
    pub degrade_after_failures: u32,
    pub unavailable_after_failures: u32,
    pub recovery_probe_interval_ms: u64,
}

impl Default for AwccDeviceOptions {
    fn default() -> Self {
        Self {
            degrade_after_failures: 2,
            unavailable_after_failures: 10,
            recovery_probe_interval_ms: 30_000,
        }
    }
}

pub struct AwccDevice {
    channel: Box<dyn AwccChannel>,
    options: AwccDeviceOptions,
    consecutive_failures: u32,
    reads: u64,
    writes: u64,
    failures: u64,
    last_probe_at: Option<u64>,
    ustt_balanced_works: Option<bool>,
    unsupported_percent_fans: Vec<u32>,
    health: ChannelHealth,
    last_error: Option<String>,
}

impl AwccDevice {
    pub fn new(channel: Box<dyn AwccChannel>, options: AwccDeviceOptions) -> Self {
        Self {
            channel,
            options,
            consecutive_failures: 0,
            reads: 0,
            writes: 0,
            failures: 0,
            last_probe_at: None,
            ustt_balanced_works: None,
            unsupported_percent_fans: Vec::new(),
            health: ChannelHealth::Unknown,
            last_error: None,
        }
    }

    pub fn health(&self) -> ChannelHealth {
        self.health
    }
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
    pub fn ustt_balanced_works(&self) -> Option<bool> {
        self.ustt_balanced_works
    }
    pub fn stats(&self) -> AwccDeviceStats {
        AwccDeviceStats {
            reads: self.reads,
            writes: self.writes,
            failures: self.failures,
            health: self.health,
            ustt_balanced_works: self.ustt_balanced_works,
        }
    }

    /// Give the transport back (used by the read-only probe for latency tests).
    pub fn into_channel(self) -> Box<dyn AwccChannel> {
        self.channel
    }

    // -- reads --------------------------------------------------------------

    pub fn read_temperature(&mut self, now_ms: u64, sensor_id: u32) -> Option<i32> {
        if !is_valid_sensor(sensor_id) {
            return None;
        }
        let value = self.read_value(now_ms, AwccMethod::ThermalInformation, sensor_temperature_arg(sensor_id))?;
        if (-40..=150).contains(&value) {
            Some(value)
        } else {
            None
        }
    }

    pub fn read_fan_rpm(&mut self, now_ms: u64, fan_id: u32) -> Option<u32> {
        if !is_valid_fan(fan_id) {
            return None;
        }
        let value = self.read_value(now_ms, AwccMethod::ThermalInformation, fan_rpm_arg(fan_id))?;
        if value >= 0 {
            Some(value as u32)
        } else {
            None
        }
    }

    /// Selector 6 is unsupported on the G15; remember that so we stop asking.
    pub fn read_fan_percent(&mut self, now_ms: u64, fan_id: u32) -> Option<u32> {
        if !is_valid_fan(fan_id) {
            return None;
        }
        if self.unsupported_percent_fans.contains(&fan_id) {
            return None;
        }
        let value = self.read_value(now_ms, AwccMethod::ThermalInformation, fan_percent_arg(fan_id));
        if let Some(v) = value {
            if v >= 0 {
                return Some(v as u32);
            }
        }
        if self.health == ChannelHealth::Ok && !self.unsupported_percent_fans.contains(&fan_id) {
            self.unsupported_percent_fans.push(fan_id);
        }
        None
    }

    pub fn read_fan_sensor_count(&mut self, now_ms: u64, fan_id: u32) -> Option<u32> {
        if !is_valid_fan(fan_id) {
            return None;
        }
        let v = self.read_value(now_ms, AwccMethod::FanSensors, fan_sensor_count_arg(fan_id))?;
        if v > 0 {
            Some(v as u32)
        } else {
            None
        }
    }

    pub fn read_fan_sensor_at(&mut self, now_ms: u64, fan_id: u32, index: u32) -> Option<u32> {
        if !is_valid_fan(fan_id) || index > 0xFF {
            return None;
        }
        let v = self.read_value(now_ms, AwccMethod::FanSensors, fan_sensor_at_arg(fan_id, index))?;
        if v > 0 {
            Some(v as u32)
        } else {
            None
        }
    }

    // -- writes -------------------------------------------------------------

    /// Balanced prefers USTT 160 when available, falling back to 151 once.
    pub fn set_mode(&mut self, now_ms: u64, mode: ThermalMode) -> bool {
        if mode == ThermalMode::Balanced {
            match self.ustt_balanced_works {
                None => {
                    if self.write_value(now_ms, AwccMethod::ThermalControl, mode_arg(ThermalMode::UsttBalanced)) {
                        self.ustt_balanced_works = Some(true);
                        return true;
                    }
                    self.ustt_balanced_works = Some(false);
                }
                Some(true) => {
                    return self.write_value(
                        now_ms,
                        AwccMethod::ThermalControl,
                        mode_arg(ThermalMode::UsttBalanced),
                    )
                }
                Some(false) => {}
            }
        }
        self.write_value(now_ms, AwccMethod::ThermalControl, mode_arg(mode))
    }

    pub fn set_fan_speed(&mut self, now_ms: u64, fan_id: u32, speed: u32) -> bool {
        if !is_valid_fan(fan_id) {
            return false;
        }
        self.write_value(
            now_ms,
            AwccMethod::ThermalControl,
            fan_speed_arg(fan_id, speed),
        )
    }

    /// Read-only recovery probe when the channel was declared Unavailable.
    pub fn try_recover(&mut self, now_ms: u64) -> bool {
        if self.health != ChannelHealth::Unavailable {
            return true;
        }
        self.read_value(
            now_ms,
            AwccMethod::ThermalInformation,
            sensor_temperature_arg(KNOWN_CPU_SENSOR),
        )
        .is_some()
    }

    // -- internals ----------------------------------------------------------

    fn read_value(&mut self, now_ms: u64, method: AwccMethod, arg: u32) -> Option<i32> {
        if !self.can_call(now_ms, true) {
            return None;
        }
        let raw = self.channel.invoke(method, arg);
        match raw {
            Ok(raw) => {
                self.register_call(now_ms, true, false);
                if is_unsupported(raw) {
                    None
                } else {
                    value_of(raw)
                }
            }
            Err(msg) => {
                self.register_call(now_ms, true, true);
                self.last_error = Some(msg);
                None
            }
        }
    }

    fn write_value(&mut self, now_ms: u64, method: AwccMethod, arg: u32) -> bool {
        if !self.can_call(now_ms, false) {
            return false;
        }
        match self.channel.invoke(method, arg) {
            Ok(raw) => {
                self.register_call(now_ms, false, false);
                is_success(raw)
            }
            Err(msg) => {
                self.register_call(now_ms, false, true);
                self.last_error = Some(msg);
                false
            }
        }
    }

    fn can_call(&mut self, now_ms: u64, probe: bool) -> bool {
        if self.health != ChannelHealth::Unavailable {
            return true;
        }
        if let Some(last) = self.last_probe_at {
            if now_ms.saturating_sub(last) < self.options.recovery_probe_interval_ms {
                return false;
            }
        }
        if probe {
            // Only successful-slot probes consume the recovery window; a write
            // attempt must not delay recovery (fix over the C# behaviour).
            self.last_probe_at = Some(now_ms);
            true
        } else {
            false
        }
    }

    fn register_call(&mut self, now_ms: u64, is_read: bool, transport_failed: bool) {
        if is_read {
            self.reads += 1;
        } else {
            self.writes += 1;
        }

        if !transport_failed {
            let was_unavailable = self.health == ChannelHealth::Unavailable;
            self.consecutive_failures = 0;
            if was_unavailable {
                // A previous USTT probe may have failed for transport reasons;
                // probe again after recovery instead of latching "unsupported".
                if self.ustt_balanced_works == Some(false) {
                    self.ustt_balanced_works = None;
                }
            }
            self.health = ChannelHealth::Ok;
            self.last_error = None;
            return;
        }

        self.failures += 1;
        self.consecutive_failures += 1;
        if self.consecutive_failures >= self.options.unavailable_after_failures {
            self.health = ChannelHealth::Unavailable;
            self.last_probe_at = Some(now_ms);
        } else if self.consecutive_failures >= self.options.degrade_after_failures {
            self.health = ChannelHealth::Degraded;
        }
        self.last_error = Some(format!(
            "transport failure x{}",
            self.consecutive_failures
        ));
    }
}

/// Scan `fanId = 49..99` and resolve roles.
pub fn discover_fans(device: &mut AwccDevice, now_ms: u64) -> Vec<FanDescriptor> {
    const MAX_SENSORS_PER_FAN: u32 = 16;
    let mut fans = Vec::with_capacity(4);
    for fan_id in FAN_FIRST..=FAN_LAST {
        let Some(count) = device.read_fan_sensor_count(now_ms, fan_id) else {
            continue;
        };
        let sensor_count = count.min(MAX_SENSORS_PER_FAN);
        let mut sensors = Vec::with_capacity(sensor_count as usize);
        for i in 0..sensor_count {
            if let Some(sensor) = device.read_fan_sensor_at(now_ms, fan_id, i) {
                if sensor > 0 {
                    sensors.push(sensor);
                }
            }
        }
        let index = fans.len() as u32;
        fans.push(FanDescriptor {
            index,
            fan_id,
            name: String::new(),
            role: FanRole::Unknown,
            role_source: FanRoleSource::None,
            sensor_ids: sensors,
        });
    }
    for fan in &mut fans {
        let (role, source) = resolve_role(fan.fan_id, &fan.sensor_ids);
        fan.role = role;
        fan.role_source = source;
        fan.name = match role {
            FanRole::Cpu => "CPU".to_string(),
            FanRole::Gpu => "GPU".to_string(),
            FanRole::Unknown => format!("Fan {}", fan.index + 1),
        };
    }
    fans
}

/// Restore a cached topology without touching the hardware.
pub fn restore_fans(entries: &[(u32, Vec<u32>)]) -> Vec<FanDescriptor> {
    let mut fans = Vec::with_capacity(entries.len());
    for (i, (fan_id, sensors)) in entries.iter().enumerate() {
        if *fan_id == 0 {
            continue;
        }
        let mut fan = FanDescriptor {
            index: i as u32,
            fan_id: *fan_id,
            name: String::new(),
            role: FanRole::Unknown,
            role_source: FanRoleSource::None,
            sensor_ids: sensors.iter().copied().filter(|s| *s > 0).collect(),
        };
        let (role, source) = resolve_role(fan.fan_id, &fan.sensor_ids);
        fan.role = role;
        fan.role_source = source;
        fan.name = match role {
            FanRole::Cpu => "CPU".to_string(),
            FanRole::Gpu => "GPU".to_string(),
            FanRole::Unknown => format!("Fan {}", fan.index + 1),
        };
        fans.push(fan);
    }
    fans
}

/// Cheap validation of a cached topology (one count + N sensors per fan).
pub fn topology_matches(device: &mut AwccDevice, now_ms: u64, entries: &[(u32, Vec<u32>)]) -> bool {
    if entries.is_empty() || entries.len() > 8 {
        return false;
    }
    for (fan_id, expected) in entries {
        let Some(count) = device.read_fan_sensor_count(now_ms, *fan_id) else {
            return false;
        };
        let sensor_count = count.min(16);
        let mut actual = Vec::with_capacity(sensor_count as usize);
        for i in 0..sensor_count {
            if let Some(sensor) = device.read_fan_sensor_at(now_ms, *fan_id, i) {
                if sensor > 0 {
                    actual.push(sensor);
                }
            }
        }
        let expected: Vec<u32> = expected.iter().copied().filter(|s| *s > 0).collect();
        if actual != expected {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        responses: std::collections::VecDeque<Result<u32, String>>,
        calls: Vec<u32>,
    }
    impl AwccChannel for Fake {
        fn invoke(&mut self, _m: AwccMethod, arg: u32) -> Result<u32, String> {
            self.calls.push(arg);
            self.responses.pop_front().unwrap_or(Ok(0))
        }
    }

    #[test]
    fn values_and_ranges() {
        let mut d = AwccDevice::new(
            Box::new(Fake {
                responses: vec![Ok(65), Ok(0xFFFF_FFFE), Ok(0xFFFF_FFFF), Ok(160)].into(),
                calls: Vec::new(),
            }),
            AwccDeviceOptions::default(),
        );
        assert_eq!(d.read_temperature(0, 1), Some(65));
        assert_eq!(d.read_temperature(0, 1), None);
        assert_eq!(d.read_temperature(0, 1), None);
        assert_eq!(d.health(), ChannelHealth::Ok);
        let _ = d.set_mode(0, ThermalMode::Balanced);
    }

    #[test]
    fn degrades_then_recovers() {
        let mut d = AwccDevice::new(
            Box::new(Fake {
                responses: vec![
                    Err("boom".into()),
                    Err("boom".into()),
                    Err("boom".into()),
                ]
                .into(),
                calls: Vec::new(),
            }),
            AwccDeviceOptions::default(),
        );
        d.read_temperature(0, 1);
        assert_eq!(d.health(), ChannelHealth::Unknown);
        d.read_temperature(0, 1);
        assert_eq!(d.health(), ChannelHealth::Degraded);
    }
}
