//! Optional `--perf` instrumentation: process memory / CPU every 10 s.

use std::time::Instant;

use tccg15_win::sys;

use crate::log::Log;

pub struct PerfMeter {
    enabled: bool,
    last_at: Instant,
    last_cpu_100ns: u64,
    log: Option<std::sync::Arc<Log>>,
}

impl PerfMeter {
    pub fn new(enabled: bool, log: Option<std::sync::Arc<Log>>) -> Self {
        Self {
            enabled,
            last_at: Instant::now(),
            last_cpu_100ns: sys::process_cpu_time_100ns(),
            log,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Call once per UI update; emits a line at most every 10 s.
    pub fn tick(&mut self, ui_micros: u64, snapshot_sequence: u64, history_len: usize) {
        if !self.enabled {
            return;
        }
        let elapsed = self.last_at.elapsed();
        if elapsed.as_secs_f64() < 10.0 {
            return;
        }
        let cpu = sys::process_cpu_time_100ns();
        let cpu_delta_ms = (cpu.saturating_sub(self.last_cpu_100ns)) / 10_000;
        self.last_cpu_100ns = cpu;
        self.last_at = Instant::now();
        let ws = sys::process_memory_bytes() / (1024 * 1024);
        if let Some(log) = &self.log {
            log.info(&format!(
                "[perf] ui={:.2}ms seq={} hist={} ws={}MB cpu={}ms/10s",
                ui_micros as f64 / 1000.0,
                snapshot_sequence,
                history_len,
                ws,
                cpu_delta_ms
            ));
        }
    }
}
