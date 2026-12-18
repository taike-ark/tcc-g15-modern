//! Single-writer / multi-reader seqlock publishing a `Copy` snapshot with no
//! allocation and no reader blocking (8 bounded retries, then a mutex fallback).

use std::cell::UnsafeCell;
use std::sync::atomic::{fence, AtomicU64, Ordering};
use std::sync::Mutex;

use tccg15_core::model::ThermalSnapshot;

pub struct SnapshotCell {
    seq: AtomicU64,
    data: UnsafeCell<ThermalSnapshot>,
    fallback: Mutex<ThermalSnapshot>,
    write_lock: Mutex<()>,
}

// SAFETY: writes are serialized by the single engine thread and guarded by the
// seqlock protocol; readers only copy a `Copy` value while the sequence is even.
unsafe impl Sync for SnapshotCell {}
unsafe impl Send for SnapshotCell {}

impl SnapshotCell {
    pub fn new(value: ThermalSnapshot) -> Self {
        Self {
            seq: AtomicU64::new(0),
            data: UnsafeCell::new(value),
            fallback: Mutex::new(value),
            write_lock: Mutex::new(()),
        }
    }

    pub fn publish(&self, value: ThermalSnapshot) {
        // Serialize writers even if a future caller accidentally publishes from
        // more than one thread; the seqlock's single-writer invariant is then
        // enforced at runtime rather than only by convention.
        let _write = self.write_lock.lock().unwrap_or_else(|p| p.into_inner());
        self.seq.fetch_add(1, Ordering::Release); // odd: writer active
        fence(Ordering::Release);
        unsafe {
            *self.data.get() = value;
        }
        fence(Ordering::Release);
        self.seq.fetch_add(1, Ordering::Release); // even: consistent
        if let Ok(mut fallback) = self.fallback.lock() {
            *fallback = value;
        }
    }

    pub fn read(&self) -> ThermalSnapshot {
        for _ in 0..8 {
            let start = self.seq.load(Ordering::Acquire);
            if start & 1 == 1 {
                core::hint::spin_loop();
                continue;
            }
            let value = unsafe { *self.data.get() };
            fence(Ordering::Acquire);
            let end = self.seq.load(Ordering::Acquire);
            if start == end {
                return value;
            }
            core::hint::spin_loop();
        }
        self.fallback
            .lock()
            .map(|v| *v)
            .unwrap_or_else(|p| *p.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_and_reads() {
        let cell = std::sync::Arc::new(SnapshotCell::new(ThermalSnapshot::default()));
        let writer = cell.clone();
        let handle = std::thread::spawn(move || {
            for i in 1..=10_000u64 {
                let mut snap = ThermalSnapshot::default();
                snap.sequence = i;
                writer.publish(snap);
            }
        });
        let mut last = 0;
        while last < 10_000 {
            let snap = cell.read();
            assert!(snap.sequence >= last);
            last = snap.sequence;
        }
        handle.join().unwrap();
    }
}
