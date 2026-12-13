//! One tick: read temperatures/RPM, run fail-safe, write modes/duty, publish a
//! snapshot. Runs on the hardware thread; never panics on hardware failure.

use std::sync::{Arc, Mutex};

use crate::curve::{CurveEvaluator, FanCurve};
use crate::devices::AwccDevice;
use crate::history::{HistoryBuffer, HistorySample};
use crate::model::{
    ChannelHealth, FailSafeState, FanDescriptor, FanRole, SensorSample, ThermalSnapshot,
};
use crate::protocol::ThermalMode;
use crate::safety::{FailSafeDecision, FailSafeOptions, FailSafeStateMachine};

pub trait GpuTemperatureSource {
    fn name(&self) -> &str;
    fn read_temperature(&mut self) -> Option<i32>;
}

#[derive(Clone, Copy, Debug)]
pub struct ThermalSessionOptions {
    pub fan_write_min_interval_ms: u64,
    pub fan_write_deadband: i32,
    pub history_enabled: bool,
    pub history_capacity: usize,
}

impl Default for ThermalSessionOptions {
    fn default() -> Self {
        Self {
            fan_write_min_interval_ms: 200,
            fan_write_deadband: 3,
            history_enabled: true,
            history_capacity: crate::history::DEFAULT_CAPACITY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanWriteOutcome {
    Applied,
    Coalesced,
    Throttled,
    Failed,
}

pub struct FanSpeedWriter {
    min_interval_ms: u64,
    deadband: i32,
    last: Vec<(u32, u64, u32)>,
    applied: u64,
    skipped: u64,
}

impl FanSpeedWriter {
    pub fn new(min_interval_ms: u64, deadband: i32) -> Self {
        Self {
            min_interval_ms,
            deadband: deadband.max(0),
            last: Vec::with_capacity(4),
            applied: 0,
            skipped: 0,
        }
    }

    pub fn applied_count(&self) -> u64 {
        self.applied
    }
    pub fn skipped_count(&self) -> u64 {
        self.skipped
    }

    pub fn last(&self, fan_id: u32) -> Option<u32> {
        self.last
            .iter()
            .find(|(id, _, _)| *id == fan_id)
            .map(|(_, _, speed)| *speed)
    }

    pub fn forget(&mut self, fan_id: u32) {
        self.last.retain(|(id, _, _)| *id != fan_id);
    }

    pub fn write(
        &mut self,
        device: &mut AwccDevice,
        now_ms: u64,
        fan_id: u32,
        speed: u32,
    ) -> FanWriteOutcome {
        if let Some((_, at, prev)) = self.last.iter().find(|(id, _, _)| *id == fan_id) {
            if ((*prev as i64) - (speed as i64)).abs() < self.deadband as i64 {
                self.skipped += 1;
                return FanWriteOutcome::Coalesced;
            }
            if now_ms.saturating_sub(*at) < self.min_interval_ms {
                self.skipped += 1;
                return FanWriteOutcome::Throttled;
            }
        }
        if !device.set_fan_speed(now_ms, fan_id, speed) {
            return FanWriteOutcome::Failed;
        }
        if let Some(entry) = self.last.iter_mut().find(|(id, _, _)| *id == fan_id) {
            entry.1 = now_ms;
            entry.2 = speed;
        } else {
            self.last.push((fan_id, now_ms, speed));
        }
        self.applied += 1;
        FanWriteOutcome::Applied
    }
}

#[derive(Clone, Copy)]
struct FanRef {
    fan_id: u32,
    primary_sensor: Option<u32>,
}

impl FanRef {
    fn from_descriptor(fan: &FanDescriptor) -> Self {
        Self {
            fan_id: fan.fan_id,
            primary_sensor: fan.primary_sensor(),
        }
    }
}

pub struct ThermalSession {
    device: AwccDevice,
    fans: Vec<FanDescriptor>,
    cpu_fan: Option<FanRef>,
    gpu_fan: Option<FanRef>,
    fail_safe: FailSafeStateMachine,
    fan_writer: FanSpeedWriter,
    curves: Vec<(u32, CurveEvaluator)>,
    cpu_speed: u32,
    gpu_speed: u32,
    mode: ThermalMode,
    latest: ThermalSnapshot,
    restore_pending: bool,
    restore_target: ThermalMode,
    next_restore_at: u64,
    sequence: u64,
    last_gpu_temp: Option<i32>,
    gpu_read_misses: u32,
    gpu_source: Option<Box<dyn GpuTemperatureSource>>,
    history: Option<Arc<Mutex<HistoryBuffer>>>,
    history_enabled: bool,
    read_only: bool,
}

impl ThermalSession {
    pub fn new(
        device: AwccDevice,
        fans: Vec<FanDescriptor>,
        fail_safe: FailSafeStateMachine,
        options: ThermalSessionOptions,
        gpu_source: Option<Box<dyn GpuTemperatureSource>>,
        history: Option<Arc<Mutex<HistoryBuffer>>>,
        initial_mode: ThermalMode,
    ) -> Self {
        let cpu_fan = fans
            .iter()
            .find(|f| f.role == FanRole::Cpu)
            .map(FanRef::from_descriptor);
        let gpu_fan = fans
            .iter()
            .find(|f| f.role == FanRole::Gpu)
            .map(FanRef::from_descriptor);
        let history = if options.history_enabled { history } else { None };
        Self {
            device,
            fans,
            cpu_fan,
            gpu_fan,
            fail_safe,
            fan_writer: FanSpeedWriter::new(
                options.fan_write_min_interval_ms,
                options.fan_write_deadband,
            ),
            curves: Vec::with_capacity(2),
            cpu_speed: 0,
            gpu_speed: 0,
            mode: initial_mode,
            latest: ThermalSnapshot::default(),
            restore_pending: false,
            restore_target: ThermalMode::Balanced,
            next_restore_at: 0,
            sequence: 0,
            last_gpu_temp: None,
            gpu_read_misses: 0,
            gpu_source,
            history,
            history_enabled: options.history_enabled,
            read_only: false,
        }
    }

    pub fn device(&self) -> &AwccDevice {
        &self.device
    }
    pub fn device_mut(&mut self) -> &mut AwccDevice {
        &mut self.device
    }
    pub fn fans(&self) -> &[FanDescriptor] {
        &self.fans
    }
    pub fn fail_safe(&self) -> &FailSafeStateMachine {
        &self.fail_safe
    }
    pub fn fail_safe_mut(&mut self) -> &mut FailSafeStateMachine {
        &mut self.fail_safe
    }
    pub fn fan_writer(&self) -> &FanSpeedWriter {
        &self.fan_writer
    }
    pub fn latest(&self) -> ThermalSnapshot {
        self.latest
    }
    pub fn mode(&self) -> ThermalMode {
        self.mode
    }
    pub fn gpu_source_name(&self) -> Option<&str> {
        self.gpu_source.as_ref().map(|s| s.name())
    }
    pub fn history(&self) -> Option<Arc<Mutex<HistoryBuffer>>> {
        self.history.clone()
    }

    pub fn set_history_enabled(&mut self, enabled: bool) {
        self.history_enabled = enabled;
    }

    /// Safe mode: never write the hardware (mode or duty).
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    pub fn set_custom_speeds(&mut self, cpu_speed: u32, gpu_speed: u32) {
        self.cpu_speed = cpu_speed.min(255);
        self.gpu_speed = gpu_speed.min(255);
    }

    pub fn set_curve(&mut self, fan_id: u32, curve: Option<FanCurve>) {
        match curve {
            None => self.curves.retain(|(id, _)| *id != fan_id),
            Some(c) => {
                let evaluator = CurveEvaluator::new(c, 0);
                if let Some(entry) = self.curves.iter_mut().find(|(id, _)| *id == fan_id) {
                    entry.1 = evaluator;
                } else {
                    self.curves.push((fan_id, evaluator));
                }
            }
        }
    }

    pub fn clear_curves(&mut self) {
        self.curves.clear();
    }

    /// User-initiated mode change (cancels a pending fail-safe restore).
    pub fn set_mode(&mut self, now_ms: u64, mode: ThermalMode) -> bool {
        if self.read_only {
            return false;
        }
        if self.device.set_mode(now_ms, mode) {
            self.mode = mode;
            self.fail_safe.notify_user_mode_changed();
            true
        } else {
            false
        }
    }

    pub fn fail_safe_options(&self) -> &FailSafeOptions {
        self.fail_safe.options()
    }

    pub fn configure_fail_safe(&mut self, options: FailSafeOptions) {
        self.fail_safe.configure(options);
    }

    pub fn tick(&mut self, now_ms: u64) -> ThermalSnapshot {
        let cpu_temp = self.read_fan_temperature(now_ms, self.cpu_fan);
        let gpu_temp = self.read_gpu_temperature(now_ms);
        let cpu_rpm = self
            .cpu_fan
            .and_then(|f| self.device.read_fan_rpm(now_ms, f.fan_id));
        let gpu_rpm = self
            .gpu_fan
            .and_then(|f| self.device.read_fan_rpm(now_ms, f.fan_id));
        let cpu_pct = self
            .cpu_fan
            .and_then(|f| self.device.read_fan_percent(now_ms, f.fan_id));
        let gpu_pct = self
            .gpu_fan
            .and_then(|f| self.device.read_fan_percent(now_ms, f.fan_id));

        let mut mode = self.mode;
        let usable = self.device.health().is_usable();
        let decision = if usable {
            if !self.read_only && self.restore_pending && now_ms >= self.next_restore_at {
                if self.device.set_mode(now_ms, self.restore_target) {
                    self.restore_pending = false;
                    self.mode = self.restore_target;
                } else {
                    self.next_restore_at = now_ms + 5_000;
                }
            }
            let sample = SensorSample {
                cpu_c: cpu_temp,
                gpu_c: gpu_temp,
            };
            self.fail_safe.tick(now_ms, &sample, mode)
        } else {
            self.restore_pending = true;
            self.restore_target = self.mode;
            self.next_restore_at = now_ms;
            self.fail_safe.reset();
            FailSafeDecision::default()
        };

        if self.read_only {
            // Keep the configured mode; only report state.
        } else if decision.should_trip {
            if self.device.set_mode(now_ms, ThermalMode::GMode) {
                mode = ThermalMode::GMode;
                self.mode = mode;
            } else {
                self.fail_safe.cancel_trip(now_ms);
            }
        } else if decision.should_restore {
            if let Some(target) = decision.mode_to_restore {
                if self.device.set_mode(now_ms, target) {
                    mode = target;
                    self.mode = target;
                }
            }
        }

        let mut cpu_commanded = self.cpu_speed;
        let mut gpu_commanded = self.gpu_speed;
        if mode == ThermalMode::Custom {
            if let Some(fan) = self.cpu_fan {
                cpu_commanded = if self.read_only {
                    self.curve_target(fan, cpu_temp, self.cpu_speed)
                } else {
                    self.command_fan(now_ms, fan, cpu_temp, self.cpu_speed)
                };
            }
            if let Some(fan) = self.gpu_fan {
                gpu_commanded = if self.read_only {
                    self.curve_target(fan, gpu_temp, self.gpu_speed)
                } else {
                    self.command_fan(now_ms, fan, gpu_temp, self.gpu_speed)
                };
            }
        }

        self.sequence += 1;
        let snapshot = ThermalSnapshot {
            sequence: self.sequence,
            at_ms: now_ms,
            cpu_c: cpu_temp,
            gpu_c: gpu_temp,
            cpu_rpm,
            gpu_rpm,
            mode,
            health: self.device.health(),
            fail_safe: self.fail_safe.state(),
            cpu_fan_speed: self.cpu_fan.map(|_| cpu_commanded),
            gpu_fan_speed: self.gpu_fan.map(|_| gpu_commanded),
            cpu_fan_percent: cpu_pct,
            gpu_fan_percent: gpu_pct,
        };
        self.latest = snapshot;

        if self.history_enabled {
            if let Some(history) = &self.history {
            if let Ok(mut buffer) = history.lock() {
                buffer.add(HistorySample {
                    at_ms: now_ms,
                    cpu_c: cpu_temp.map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16),
                    gpu_c: gpu_temp.map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16),
                    cpu_rpm: cpu_rpm.map(|v| v.min(u16::MAX as u32) as u16),
                    gpu_rpm: gpu_rpm.map(|v| v.min(u16::MAX as u32) as u16),
                    mode,
                });
            }
            }
        }

        snapshot
    }

    fn read_fan_temperature(&mut self, now_ms: u64, fan: Option<FanRef>) -> Option<i32> {
        let sensor = fan?.primary_sensor?;
        self.device.read_temperature(now_ms, sensor)
    }

    fn read_gpu_temperature(&mut self, now_ms: u64) -> Option<i32> {
        if self.gpu_source.is_none() {
            let raw = self.read_fan_temperature(now_ms, self.gpu_fan);
            return sanitize_awcc_gpu(raw);
        }
        let value = self
            .gpu_source
            .as_mut()
            .and_then(|source| source.read_temperature());
        if let Some(t) = value {
            self.last_gpu_temp = Some(t);
            self.gpu_read_misses = 0;
            return Some(t);
        }
        self.gpu_read_misses += 1;
        if self.gpu_read_misses < 3 {
            return self.last_gpu_temp;
        }
        let raw = self.read_fan_temperature(now_ms, self.gpu_fan);
        sanitize_awcc_gpu(raw)
    }

    fn command_fan(
        &mut self,
        now_ms: u64,
        fan: FanRef,
        temp_c: Option<i32>,
        fallback_speed: u32,
    ) -> u32 {
        if self.read_only {
            return fallback_speed;
        }
        let mut target = fallback_speed;
        if let Some(temp) = temp_c {
            if let Some((_, evaluator)) = self.curves.iter_mut().find(|(id, _)| *id == fan.fan_id) {
                let value = evaluator.evaluate(temp);
                target = value.clamp(0, 255) as u32;
            }
        }
        match self
            .fan_writer
            .write(&mut self.device, now_ms, fan.fan_id, target)
        {
            FanWriteOutcome::Applied => target,
            FanWriteOutcome::Coalesced | FanWriteOutcome::Throttled => {
                self.fan_writer.last(fan.fan_id).unwrap_or(target)
            }
            FanWriteOutcome::Failed => fallback_speed,
        }
    }

    fn curve_target(&mut self, fan: FanRef, temp_c: Option<i32>, fallback: u32) -> u32 {
        let mut target = fallback;
        if let Some(temp) = temp_c {
            if let Some((_, evaluator)) = self.curves.iter_mut().find(|(id, _)| *id == fan.fan_id) {
                target = evaluator.evaluate(temp).clamp(0, 255) as u32;
            }
        }
        target
    }
}

fn sanitize_awcc_gpu(v: Option<i32>) -> Option<i32> {
    v.filter(|t| *t > 0)
}

/// Human-readable fail-safe state helper for the UI.
pub fn fail_safe_label(state: FailSafeState) -> &'static str {
    state.label()
}

/// Convenience: current channel label.
pub fn health_label(health: ChannelHealth) -> &'static str {
    health.label()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::AwccDeviceOptions;
    use crate::devices::AwccChannel;
    use crate::protocol::AwccMethod;
    use crate::safety::FailSafeOptions;

    struct Sim {
        speeds: Vec<(u32, u32)>,
    }
    impl AwccChannel for Sim {
        fn invoke(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String> {
            match method {
                AwccMethod::ThermalControl => {
                    if arg & 0xFF == 0x02 {
                        let fan = (arg >> 8) & 0xFF;
                        let speed = (arg >> 16) & 0xFF;
                        self.speeds.push((fan, speed));
                    }
                    Ok(0)
                }
                AwccMethod::ThermalInformation => Ok(0xFFFF_FFFF),
                AwccMethod::FanSensors => Ok(0),
            }
        }
    }

    fn session() -> ThermalSession {
        let device = AwccDevice::new(
            Box::new(Sim { speeds: Vec::new() }),
            AwccDeviceOptions::default(),
        );
        let fans = vec![
            FanDescriptor {
                index: 0,
                fan_id: 50,
                name: "CPU".into(),
                role: FanRole::Cpu,
                role_source: crate::model::FanRoleSource::Sensor,
                sensor_ids: vec![1],
            },
            FanDescriptor {
                index: 1,
                fan_id: 51,
                name: "GPU".into(),
                role: FanRole::Gpu,
                role_source: crate::model::FanRoleSource::Sensor,
                sensor_ids: vec![6],
            },
        ];
        ThermalSession::new(
            device,
            fans,
            FailSafeStateMachine::new(FailSafeOptions::default()),
            ThermalSessionOptions::default(),
            None,
            None,
            ThermalMode::Balanced,
        )
    }

    #[test]
    fn custom_duty_writes_with_rate_limit() {
        let mut s = session();
        s.set_custom_speeds(100, 100);
        s.mode = ThermalMode::Custom;
        s.tick(0);
        assert_eq!(s.fan_writer.applied_count(), 2);
        s.tick(50);
        assert_eq!(s.fan_writer.applied_count(), 2);
        s.set_custom_speeds(200, 200);
        s.tick(100);
        assert_eq!(s.fan_writer.applied_count(), 2);
        s.tick(300);
        assert_eq!(s.fan_writer.applied_count(), 4);
        assert_eq!(s.latest.cpu_fan_speed, Some(200));
    }

    #[test]
    fn no_fans_means_no_speeds() {
        let device = AwccDevice::new(
            Box::new(Sim { speeds: Vec::new() }),
            AwccDeviceOptions::default(),
        );
        let mut s = ThermalSession::new(
            device,
            Vec::new(),
            FailSafeStateMachine::new(FailSafeOptions::default()),
            ThermalSessionOptions::default(),
            None,
            None,
            ThermalMode::Balanced,
        );
        let snap = s.tick(0);
        assert_eq!(snap.cpu_fan_speed, None);
        assert_eq!(snap.cpu_rpm, None);
    }

    #[test]
    fn read_only_never_writes() {
        let mut s = session();
        s.set_custom_speeds(100, 100);
        s.set_read_only(true);
        s.mode = ThermalMode::Custom;
        s.tick(0);
        assert_eq!(s.fan_writer.applied_count(), 0);
        assert!(!s.set_mode(0, ThermalMode::Balanced));
    }
}
