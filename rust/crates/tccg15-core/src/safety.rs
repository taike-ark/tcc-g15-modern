//! Fail-safe state machine: temperature / sensor-failure tripping with delays.

use crate::model::{FailSafeReason, FailSafeState, SensorSample};
use crate::protocol::ThermalMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailSafeOptions {
    pub enabled: bool,
    pub cpu_threshold_c: i32,
    pub gpu_threshold_c: i32,
    pub trigger_delay_ms: u64,
    pub reset_delay_ms: u64,
    pub warning_margin_c: i32,
    pub sensor_failure_threshold: u32,
    pub trip_on_sensor_failure: bool,
}

impl Default for FailSafeOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            cpu_threshold_c: 95,
            gpu_threshold_c: 85,
            trigger_delay_ms: 8_000,
            reset_delay_ms: 60_000,
            warning_margin_c: 3,
            sensor_failure_threshold: 3,
            trip_on_sensor_failure: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FailSafeDecision {
    pub state: FailSafeState,
    pub should_trip: bool,
    pub should_restore: bool,
    pub reason: FailSafeReason,
    pub mode_to_restore: Option<ThermalMode>,
}

impl FailSafeDecision {
    pub fn is_actionable(&self) -> bool {
        self.should_trip || self.should_restore
    }
}

pub struct FailSafeStateMachine {
    options: FailSafeOptions,
    high_since: Option<u64>,
    last_high_at: Option<u64>, // None == TimeSpan.MinValue
    sensor_failure_streak: u32,
    tripped: bool,
    mode_when_tripped: Option<ThermalMode>,
    state: FailSafeState,
}

impl FailSafeStateMachine {
    pub fn new(options: FailSafeOptions) -> Self {
        Self {
            options,
            high_since: None,
            last_high_at: None,
            sensor_failure_streak: 0,
            tripped: false,
            mode_when_tripped: None,
            state: FailSafeState::Idle,
        }
    }

    pub fn options(&self) -> &FailSafeOptions {
        &self.options
    }

    pub fn state(&self) -> FailSafeState {
        self.state
    }

    pub fn tripped(&self) -> bool {
        self.tripped
    }

    pub fn mode_when_tripped(&self) -> Option<ThermalMode> {
        self.mode_when_tripped
    }

    /// Replace options. If currently tripped, keep the pending restore promise
    /// (and last-high timestamp) instead of silently stranding the hardware in
    /// G mode; only the timing inputs are reset.
    pub fn configure(&mut self, options: FailSafeOptions) {
        self.options = options;
        if self.tripped {
            self.high_since = None;
            self.sensor_failure_streak = 0;
        } else {
            self.reset_locked();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.options.enabled = enabled;
        if self.tripped {
            self.high_since = None;
            self.sensor_failure_streak = 0;
        } else {
            self.reset_locked();
        }
    }

    /// A user mode change cancels any pending restore while tripped.
    pub fn notify_user_mode_changed(&mut self) {
        if self.tripped {
            self.mode_when_tripped = None;
        }
    }

    pub fn reset(&mut self) {
        self.reset_locked();
    }

    pub fn cancel_trip(&mut self, now_ms: u64) {
        if !self.tripped {
            return;
        }
        self.tripped = false;
        self.mode_when_tripped = None;
        self.sensor_failure_streak = 0;
        self.high_since = if self.options.enabled { Some(now_ms) } else { None };
        self.last_high_at = Some(now_ms);
        self.state = FailSafeState::Idle;
    }

    fn reset_locked(&mut self) {
        self.high_since = None;
        self.last_high_at = None;
        self.sensor_failure_streak = 0;
        self.tripped = false;
        self.mode_when_tripped = None;
        self.state = FailSafeState::Idle;
    }

    pub fn time_until_trip_ms(&self, now_ms: u64) -> Option<u64> {
        if self.tripped {
            return None;
        }
        let since = self.high_since?;
        let elapsed = now_ms.saturating_sub(since);
        Some(self.options.trigger_delay_ms.saturating_sub(elapsed))
    }

    pub fn tick(
        &mut self,
        now_ms: u64,
        sample: &SensorSample,
        current_mode: ThermalMode,
    ) -> FailSafeDecision {
        if sample.has_any_failure() {
            self.sensor_failure_streak += 1;
        } else {
            self.sensor_failure_streak = 0;
        }

        let cpu_high = sample.cpu_c.is_some_and(|c| c >= self.options.cpu_threshold_c);
        let gpu_high = sample.gpu_c.is_some_and(|g| g >= self.options.gpu_threshold_c);
        let sensor_failure_high = self.options.trip_on_sensor_failure
            && self.sensor_failure_streak >= self.options.sensor_failure_threshold;
        let high = cpu_high || gpu_high || sensor_failure_high;

        if high {
            self.last_high_at = Some(now_ms);
            if self.high_since.is_none() {
                self.high_since = Some(now_ms);
            }
        } else {
            self.high_since = None;
        }

        let mut should_trip = false;
        if self.options.enabled && !self.tripped && high {
            if let Some(since) = self.high_since {
                if now_ms.saturating_sub(since) > self.options.trigger_delay_ms {
                    self.tripped = true;
                    self.mode_when_tripped = if current_mode == ThermalMode::GMode {
                        None
                    } else {
                        Some(current_mode)
                    };
                    should_trip = true;
                }
            }
        }

        let mut should_restore = false;
        let mut restore_to = if should_trip {
            self.mode_when_tripped
        } else {
            None
        };
        if self.tripped {
            if let Some(last_high) = self.last_high_at {
                if now_ms.saturating_sub(last_high) > self.options.reset_delay_ms {
                    self.tripped = false;
                    should_restore = true;
                    restore_to = self.mode_when_tripped;
                    self.mode_when_tripped = None;
                }
            }
        }

        self.state = if self.tripped {
            FailSafeState::Tripped
        } else if self.is_warning(sample) {
            FailSafeState::Warning
        } else {
            FailSafeState::Idle
        };

        let reason = if should_trip {
            if sensor_failure_high && !cpu_high && !gpu_high {
                FailSafeReason::SensorFailure
            } else {
                FailSafeReason::Temperature
            }
        } else {
            FailSafeReason::None
        };

        FailSafeDecision {
            state: self.state,
            should_trip,
            should_restore,
            reason,
            mode_to_restore: restore_to,
        }
    }

    fn is_warning(&self, sample: &SensorSample) -> bool {
        let cpu_warn_at = self.options.cpu_threshold_c - self.options.warning_margin_c;
        let gpu_warn_at = self.options.gpu_threshold_c - self.options.warning_margin_c;
        sample.cpu_c.is_some_and(|c| c >= cpu_warn_at)
            || sample.gpu_c.is_some_and(|g| g >= gpu_warn_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(c: i32, g: i32) -> SensorSample {
        SensorSample::both(c, g)
    }

    #[test]
    fn trips_after_delay() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let s = both(96, 50);
        assert!(!m.tick(0, &s, ThermalMode::Balanced).should_trip);
        let d = m.tick(8_000, &s, ThermalMode::Balanced);
        assert!(!d.should_trip, "strictly greater than delay");
        let d = m.tick(8_150, &s, ThermalMode::Balanced);
        assert!(d.should_trip);
        assert_eq!(d.reason, FailSafeReason::Temperature);
        assert_eq!(d.mode_to_restore, Some(ThermalMode::Balanced));
    }

    #[test]
    fn restores_after_reset_delay() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let hot = both(96, 50);
        m.tick(0, &hot, ThermalMode::Balanced);
        assert!(m.tick(9_000, &hot, ThermalMode::Balanced).should_trip);
        let cool = both(50, 50);
        assert!(!m.tick(30_000, &cool, ThermalMode::Balanced).should_restore);
        let d = m.tick(70_000, &cool, ThermalMode::Balanced);
        assert!(d.should_restore);
        assert_eq!(d.mode_to_restore, Some(ThermalMode::Balanced));
    }

    #[test]
    fn warning_and_disabled() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let d = m.tick(0, &both(93, 40), ThermalMode::Balanced);
        assert_eq!(d.state, FailSafeState::Warning);
        m.set_enabled(false);
        let d = m.tick(100_000, &both(99, 99), ThermalMode::Balanced);
        assert!(!d.should_trip);
    }

    #[test]
    fn sensor_failure_trip() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let miss = SensorSample {
            cpu_c: Some(50),
            gpu_c: None,
        };
        m.tick(0, &miss, ThermalMode::Balanced);
        m.tick(1_000, &miss, ThermalMode::Balanced);
        let d = m.tick(2_000, &miss, ThermalMode::Balanced);
        assert_eq!(d.state, FailSafeState::Idle); // warning only looks at temperatures
        assert!(!d.should_trip);
        m.tick(3_000, &miss, ThermalMode::Balanced);
        let d = m.tick(12_000, &miss, ThermalMode::Balanced);
        assert!(d.should_trip);
        assert_eq!(d.reason, FailSafeReason::SensorFailure);
    }

    #[test]
    fn disabling_while_tripped_preserves_pending_restore() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let hot = both(96, 50);
        m.tick(0, &hot, ThermalMode::Custom);
        assert!(m.tick(9_000, &hot, ThermalMode::Custom).should_trip);

        m.set_enabled(false);
        assert!(m.tripped());
        assert_eq!(m.mode_when_tripped(), Some(ThermalMode::Custom));

        let cool = both(50, 50);
        assert!(!m.tick(30_000, &cool, ThermalMode::GMode).should_restore);
        let d = m.tick(70_000, &cool, ThermalMode::GMode);
        assert!(d.should_restore);
        assert_eq!(d.mode_to_restore, Some(ThermalMode::Custom));
    }

    #[test]
    fn configuring_while_tripped_preserves_pending_restore() {
        let mut m = FailSafeStateMachine::new(FailSafeOptions::default());
        let hot = both(96, 50);
        m.tick(0, &hot, ThermalMode::Balanced);
        assert!(m.tick(9_000, &hot, ThermalMode::Balanced).should_trip);
        m.configure(FailSafeOptions {
            enabled: false,
            ..FailSafeOptions::default()
        });
        assert!(m.tripped());
        assert_eq!(m.mode_when_tripped(), Some(ThermalMode::Balanced));
    }
}
