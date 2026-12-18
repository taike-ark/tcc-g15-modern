//! Fixed-capacity ring buffer of samples (2 h at 1 Hz) plus the UI window and
//! peak-preserving downsampling rules.

use crate::protocol::ThermalMode;

pub const DEFAULT_CAPACITY: usize = 7200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistorySample {
    pub at_ms: u64,
    pub cpu_c: Option<i16>,
    pub gpu_c: Option<i16>,
    pub cpu_rpm: Option<u16>,
    pub gpu_rpm: Option<u16>,
    pub mode: ThermalMode,
}

impl Default for HistorySample {
    fn default() -> Self {
        Self {
            at_ms: 0,
            cpu_c: None,
            gpu_c: None,
            cpu_rpm: None,
            gpu_rpm: None,
            mode: ThermalMode::Balanced,
        }
    }
}

pub struct HistoryBuffer {
    items: Vec<HistorySample>,
    head: usize,
    count: usize,
}

impl HistoryBuffer {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "capacity must be positive.");
        Self {
            items: vec![HistorySample::default(); capacity],
            head: 0,
            count: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.items.len()
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    /// Push a sample. Zero allocations once full.
    pub fn add(&mut self, sample: HistorySample) {
        self.items[self.head] = sample;
        self.head = (self.head + 1) % self.items.len();
        if self.count < self.items.len() {
            self.count += 1;
        }
    }

    pub fn latest(&self) -> Option<HistorySample> {
        if self.count == 0 {
            return None;
        }
        let len = self.items.len();
        Some(self.items[(self.head + len - 1) % len])
    }

    /// Oldest-to-newest copy of up to `max` samples.
    pub fn recent(&self, max: usize) -> Vec<HistorySample> {
        if max == 0 || self.count == 0 {
            return Vec::new();
        }
        let take = max.min(self.count);
        self.recent_into(take, Vec::with_capacity(take))
    }

    /// Copy up to `max` newest samples into `out` (cleared first). Reuses the
    /// allocation when the caller keeps the buffer around.
    pub fn recent_into(&self, max: usize, mut out: Vec<HistorySample>) -> Vec<HistorySample> {
        out.clear();
        if max == 0 || self.count == 0 {
            return out;
        }
        let take = max.min(self.count);
        let len = self.items.len();
        let first = (self.head + len * 2 - take) % len;
        for i in 0..take {
            out.push(self.items[(first + i) % len]);
        }
        out
    }

    pub fn all(&self) -> Vec<HistorySample> {
        self.recent(self.count.max(1))
    }

    /// Integer-average buckets. `bucket_ms` is the bucket width; bucket time is
    /// the first sample of the bucket. Matches the C# `Downsample` exactly.
    pub fn downsample(&self, bucket_ms: u64) -> Vec<HistorySample> {
        if bucket_ms == 0 || self.count == 0 {
            return Vec::new();
        }
        let snapshot = self.all();
        let mut result: Vec<HistorySample> = Vec::new();
        let mut bucket_start: Option<u64> = None;
        let mut bucket_time = 0u64;
        let mut cpu_sum: i64 = 0;
        let mut cpu_n: i64 = 0;
        let mut gpu_sum: i64 = 0;
        let mut gpu_n: i64 = 0;
        let mut cpu_rpm_sum: u64 = 0;
        let mut cpu_rpm_n: u64 = 0;
        let mut gpu_rpm_sum: u64 = 0;
        let mut gpu_rpm_n: u64 = 0;
        let mut mode = ThermalMode::Balanced;

        for s in &snapshot {
            let slot = s.at_ms - (s.at_ms % bucket_ms);
            let new_bucket = bucket_start != Some(slot);
            if new_bucket {
                if cpu_n > 0
                    || gpu_n > 0
                    || cpu_rpm_n > 0
                    || gpu_rpm_n > 0
                    || !result.is_empty()
                {
                    result.push(HistorySample {
                        at_ms: bucket_time,
                        cpu_c: if cpu_n > 0 {
                            Some((cpu_sum / cpu_n) as i16)
                        } else {
                            None
                        },
                        gpu_c: if gpu_n > 0 {
                            Some((gpu_sum / gpu_n) as i16)
                        } else {
                            None
                        },
                        cpu_rpm: if cpu_rpm_n > 0 {
                            Some((cpu_rpm_sum / cpu_rpm_n) as u16)
                        } else {
                            None
                        },
                        gpu_rpm: if gpu_rpm_n > 0 {
                            Some((gpu_rpm_sum / gpu_rpm_n) as u16)
                        } else {
                            None
                        },
                        mode,
                    });
                }
                bucket_start = Some(slot);
                bucket_time = s.at_ms;
                cpu_sum = 0;
                cpu_n = 0;
                gpu_sum = 0;
                gpu_n = 0;
                cpu_rpm_sum = 0;
                cpu_rpm_n = 0;
                gpu_rpm_sum = 0;
                gpu_rpm_n = 0;
            }
            mode = s.mode;
            if let Some(v) = s.cpu_c {
                cpu_sum += v as i64;
                cpu_n += 1;
            }
            if let Some(v) = s.gpu_c {
                gpu_sum += v as i64;
                gpu_n += 1;
            }
            if let Some(v) = s.cpu_rpm {
                cpu_rpm_sum += v as u64;
                cpu_rpm_n += 1;
            }
            if let Some(v) = s.gpu_rpm {
                gpu_rpm_sum += v as u64;
                gpu_rpm_n += 1;
            }
        }

        if cpu_n > 0 || gpu_n > 0 || cpu_rpm_n > 0 || gpu_rpm_n > 0 {
            result.push(HistorySample {
                at_ms: bucket_time,
                cpu_c: if cpu_n > 0 {
                    Some((cpu_sum / cpu_n) as i16)
                } else {
                    None
                },
                gpu_c: if gpu_n > 0 {
                    Some((gpu_sum / gpu_n) as i16)
                } else {
                    None
                },
                cpu_rpm: if cpu_rpm_n > 0 {
                    Some((cpu_rpm_sum / cpu_rpm_n) as u16)
                } else {
                    None
                },
                gpu_rpm: if gpu_rpm_n > 0 {
                    Some((gpu_rpm_sum / gpu_rpm_n) as u16)
                } else {
                    None
                },
                mode,
            });
        }
        result
    }
}

/// Keep the samples inside `window_ms` of the newest sample.
pub fn take_window(source: &[HistorySample], window_ms: u64, max_points: usize) -> Vec<HistorySample> {
    if source.is_empty() || window_ms == 0 || max_points == 0 {
        return Vec::new();
    }
    let now = source[source.len() - 1].at_ms;
    let cutoff = now.saturating_sub(window_ms);
    let filtered: Vec<HistorySample> = source
        .iter()
        .copied()
        .filter(|s| s.at_ms >= cutoff)
        .collect();
    if filtered.len() <= max_points {
        filtered
    } else {
        downsample_peaks(&filtered, max_points)
    }
}

/// Max temperature per bucket, average RPM, bucket time = first sample.
pub fn downsample_peaks(samples: &[HistorySample], max_points: usize) -> Vec<HistorySample> {
    if samples.is_empty() || max_points == 0 {
        return Vec::new();
    }
    if samples.len() <= max_points {
        return samples.to_vec();
    }
    let bucket = ((samples.len() as f64) / max_points as f64).ceil() as usize;
    let mut out = Vec::with_capacity(max_points + 1);
    let mut i = 0;
    while i < samples.len() {
        let end = (i + bucket).min(samples.len());
        let slice = &samples[i..end];
        let mut cpu_max: Option<i16> = None;
        let mut gpu_max: Option<i16> = None;
        let mut cpu_sum: u64 = 0;
        let mut cpu_n: u64 = 0;
        let mut gpu_sum: u64 = 0;
        let mut gpu_n: u64 = 0;
        for s in slice {
            if let Some(v) = s.cpu_c {
                cpu_max = Some(cpu_max.map_or(v, |m| m.max(v)));
            }
            if let Some(v) = s.gpu_c {
                gpu_max = Some(gpu_max.map_or(v, |m| m.max(v)));
            }
            if let Some(v) = s.cpu_rpm {
                cpu_sum += v as u64;
                cpu_n += 1;
            }
            if let Some(v) = s.gpu_rpm {
                gpu_sum += v as u64;
                gpu_n += 1;
            }
        }
        out.push(HistorySample {
            at_ms: slice[0].at_ms,
            cpu_c: cpu_max,
            gpu_c: gpu_max,
            cpu_rpm: if cpu_n > 0 {
                Some((cpu_sum / cpu_n) as u16)
            } else {
                None
            },
            gpu_rpm: if gpu_n > 0 {
                Some((gpu_sum / gpu_n) as u16)
            } else {
                None
            },
            mode: slice[slice.len() - 1].mode,
        });
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(at: u64, cpu: Option<i16>) -> HistorySample {
        HistorySample {
            at_ms: at,
            cpu_c: cpu,
            ..Default::default()
        }
    }

    #[test]
    fn ring_recent_order() {
        let mut h = HistoryBuffer::new(5);
        for i in 0..8 {
            h.add(s(i * 1000, Some(i as i16)));
        }
        let r = h.recent(3);
        assert_eq!(r.iter().map(|x| x.cpu_c).collect::<Vec<_>>(), vec![
            Some(5),
            Some(6),
            Some(7)
        ]);
        assert_eq!(h.recent(50).len(), 5);
    }

    #[test]
    fn downsample_matches_expected_averages() {
        let mut h = HistoryBuffer::new(16);
        h.add(s(0, Some(40)));
        h.add(s(10_000, Some(60)));
        h.add(s(59_000, Some(50)));
        h.add(s(70_000, Some(80)));
        h.add(s(75_000, Some(90)));
        let d = h.downsample(60_000);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].cpu_c, Some(50));
        assert_eq!(d[0].at_ms, 0);
        assert_eq!(d[1].cpu_c, Some(85));
        assert_eq!(d[1].at_ms, 70_000);
    }

    #[test]
    fn downsample_keeps_final_rpm_only_bucket() {
        let mut h = HistoryBuffer::new(8);
        h.add(HistorySample {
            at_ms: 0,
            cpu_rpm: Some(1_000),
            ..Default::default()
        });
        h.add(HistorySample {
            at_ms: 1_000,
            cpu_rpm: Some(2_000),
            ..Default::default()
        });
        let d = h.downsample(60_000);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].cpu_rpm, Some(1_500));
    }
}
