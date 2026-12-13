//! Simulated AWCC backend for demos, tests and CI (no Dell hardware needed).

use std::time::Instant;

use tccg15_core::devices::AwccChannel;
use tccg15_core::protocol::{AwccMethod, ThermalMode};

/// A sine-wave generator for realistic `--simulate` temperatures.
#[derive(Clone, Copy, Debug)]
pub struct SineProfile {
    pub base_cpu_c: f32,
    pub base_gpu_c: f32,
    pub amplitude_c: f32,
}

impl Default for SineProfile {
    fn default() -> Self {
        Self {
            base_cpu_c: 74.0,
            base_gpu_c: 63.0,
            amplitude_c: 7.0,
        }
    }
}

pub struct SimulatedChannel {
    fans: Vec<(u32, Vec<u32>)>,
    fan_speed: Vec<(u32, u32)>,
    pub current_mode: Option<ThermalMode>,
    pub invocations: u64,
    pub calls: Vec<(AwccMethod, u32)>,
    pub transport_failure: bool,
    pub temperature_invalid: bool,
    pub record_calls: bool,
    pub sine: Option<(SineProfile, Instant)>,
}

impl Default for SimulatedChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl SimulatedChannel {
    pub fn new() -> Self {
        Self {
            fans: vec![(50, vec![1]), (51, vec![6])],
            fan_speed: Vec::new(),
            current_mode: None,
            invocations: 0,
            calls: Vec::new(),
            transport_failure: false,
            temperature_invalid: false,
            record_calls: true,
            sine: None,
        }
    }

    pub fn with_sine(mut self) -> Self {
        self.sine = Some((SineProfile::default(), Instant::now()));
        self
    }

    pub fn set_fan(&mut self, fan_id: u32, sensors: Vec<u32>) {
        if let Some(entry) = self.fans.iter_mut().find(|(id, _)| *id == fan_id) {
            entry.1 = sensors;
        } else {
            self.fans.push((fan_id, sensors));
        }
    }

    pub fn clear_fans(&mut self) {
        self.fans.clear();
    }

    pub fn fan_speed_percent(&self, fan_id: u32) -> u32 {
        self.fan_speed
            .iter()
            .find(|(id, _)| *id == fan_id)
            .map(|(_, speed)| *speed)
            .unwrap_or(0)
    }

    fn fan_sensors(&self, fan_id: u32) -> Option<&[u32]> {
        self.fans
            .iter()
            .find(|(id, _)| *id == fan_id)
            .map(|(_, sensors)| sensors.as_slice())
    }

    fn temperature(&self, sensor_id: u32) -> Option<i32> {
        if self.temperature_invalid {
            return None;
        }
        if let Some((profile, start)) = self.sine {
            let t = start.elapsed().as_secs_f32();
            return match sensor_id {
                1 => Some((profile.base_cpu_c + profile.amplitude_c * (t / 7.0).sin()) as i32),
                6 => Some(
                    (profile.base_gpu_c + profile.amplitude_c * (t / 9.0 + 1.0).sin()) as i32,
                ),
                _ => None,
            };
        }
        match sensor_id {
            1 => Some(55),
            6 => Some(48),
            _ => None,
        }
    }

    fn rpm(&self, fan_id: u32) -> Option<i32> {
        self.fan_sensors(fan_id)?;
        let speed = self.fan_speed_percent(fan_id);
        Some(1000 + speed as i32 * 40)
    }
}

impl AwccChannel for SimulatedChannel {
    fn invoke(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String> {
        self.invocations += 1;
        if self.record_calls {
            self.calls.push((method, arg));
        }
        if self.transport_failure {
            return Err("simulated transport failure".to_string());
        }

        let selector = arg & 0xFF;
        let id = (arg >> 8) & 0xFF;
        let id2 = (arg >> 16) & 0xFF;

        Ok(match method {
            AwccMethod::ThermalInformation => match selector {
                4 => match self.temperature(id) {
                    Some(v) => v as u32,
                    None => 0xFFFF_FFFF,
                },
                5 => match self.rpm(id) {
                    Some(v) => v as u32,
                    None => 0xFFFF_FFFF,
                },
                6 => {
                    if self.fan_sensors(id).is_some()
                        && self.fan_speed.iter().any(|(f, _)| *f == id)
                    {
                        self.fan_speed_percent(id)
                    } else {
                        0
                    }
                }
                _ => 0xFFFF_FFFF,
            },
            AwccMethod::FanSensors => match selector {
                1 => match self.fan_sensors(id) {
                    Some(sensors) => sensors.len() as u32,
                    None => 0xFFFF_FFFF,
                },
                2 => match self.fan_sensors(id) {
                    Some(sensors) if (id2 as usize) < sensors.len() => sensors[id2 as usize],
                    _ => 0xFFFF_FFFF,
                },
                _ => 0xFFFF_FFFF,
            },
            AwccMethod::ThermalControl => match selector {
                1 => {
                    self.current_mode = ThermalMode::from_raw(id);
                    0
                }
                2 => {
                    if self.fan_sensors(id).is_none() {
                        1
                    } else {
                        if let Some(entry) = self.fan_speed.iter_mut().find(|(f, _)| *f == id) {
                            entry.1 = id2;
                        } else {
                            self.fan_speed.push((id, id2));
                        }
                        0
                    }
                }
                _ => 1,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tccg15_core::protocol::*;

    #[test]
    fn discovery_shape() {
        let mut sim = SimulatedChannel::new();
        assert_eq!(
            sim.invoke(AwccMethod::FanSensors, fan_sensor_count_arg(50)),
            Ok(1)
        );
        assert_eq!(
            sim.invoke(AwccMethod::FanSensors, fan_sensor_at_arg(50, 0)),
            Ok(1)
        );
        assert_eq!(sim.invoke(AwccMethod::ThermalInformation, sensor_temperature_arg(1)), Ok(55));
        assert_eq!(sim.invoke(AwccMethod::ThermalInformation, sensor_temperature_arg(6)), Ok(48));
        assert_eq!(
            sim.invoke(AwccMethod::ThermalInformation, sensor_temperature_arg(9)),
            Ok(0xFFFF_FFFF)
        );
    }

    #[test]
    fn modes_and_duty() {
        let mut sim = SimulatedChannel::new();
        assert_eq!(
            sim.invoke(AwccMethod::ThermalControl, mode_arg(ThermalMode::GMode)),
            Ok(0)
        );
        assert_eq!(sim.current_mode, Some(ThermalMode::GMode));
        assert_eq!(sim.invoke(AwccMethod::ThermalControl, fan_speed_arg(50, 120)), Ok(0));
        assert_eq!(sim.fan_speed_percent(50), 120);
        assert_eq!(
            sim.invoke(AwccMethod::ThermalInformation, fan_rpm_arg(50)),
            Ok(5800)
        );
        assert_eq!(sim.invoke(AwccMethod::ThermalControl, fan_speed_arg(60, 10)), Ok(1));
    }
}
