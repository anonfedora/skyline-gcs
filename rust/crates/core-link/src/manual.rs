//! Virtual-stick hot path.
//!
//! The UI samples sticks once per display frame (Choreographer) and writes them through JNI into
//! a [`ManualControlSlot`]: one atomic store, no locks, no allocation. The session sends only
//! the **latest** value as MANUAL_CONTROL: 50 Hz while sticks move, 10 Hz keep-alive when idle.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use core_proto::streams::{MANUAL_ACTIVE_HZ, MANUAL_IDLE_HZ};

#[derive(Default)]
pub struct ManualControlSlot {
    packed: AtomicU64,
    changed_ms: AtomicU64,
    enabled: AtomicBool,
}

#[inline]
fn pack(x: i16, y: i16, z: i16, r: i16) -> u64 {
    (x as u16 as u64) | ((y as u16 as u64) << 16) | ((z as u16 as u64) << 32) | ((r as u16 as u64) << 48)
}

#[inline]
fn unpack(v: u64) -> (i16, i16, i16, i16) {
    (v as u16 as i16, (v >> 16) as u16 as i16, (v >> 32) as u16 as i16, (v >> 48) as u16 as i16)
}

impl ManualControlSlot {
    /// Called from the JNI hot path. `now_ms` is a monotonic clock (SystemClock.uptimeMillis()).
    #[inline]
    pub fn set(&self, x: i16, y: i16, z: i16, r: i16, now_ms: u64) {
        let v = pack(x, y, z, r);
        if self.packed.swap(v, Ordering::Relaxed) != v {
            self.changed_ms.store(now_ms, Ordering::Relaxed);
        }
    }

    pub fn get(&self) -> (i16, i16, i16, i16) {
        unpack(self.packed.load(Ordering::Relaxed))
    }

    /// Manual control is only streamed while the controller screen is active.
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn last_change_ms(&self) -> u64 {
        self.changed_ms.load(Ordering::Relaxed)
    }
}

/// Decides when to transmit. Pure, so it is unit-testable.
#[derive(Default)]
pub struct ManualScheduler {
    last_sent_ms: u64,
}

/// Sticks count as "moving" for this long after the last change.
pub const MOVING_WINDOW_MS: u64 = 250;

impl ManualScheduler {
    pub fn poll(&mut self, slot: &ManualControlSlot, now_ms: u64) -> Option<(i16, i16, i16, i16)> {
        if !slot.enabled() {
            return None;
        }
        let moving = now_ms.saturating_sub(slot.last_change_ms()) < MOVING_WINDOW_MS;
        let hz = if moving { MANUAL_ACTIVE_HZ } else { MANUAL_IDLE_HZ };
        let period = (1000.0 / hz) as u64;
        if now_ms.saturating_sub(self.last_sent_ms) >= period {
            self.last_sent_ms = now_ms;
            Some(slot.get())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_roundtrip() {
        let s = ManualControlSlot::default();
        s.set(-1000, 1000, 500, -1, 0);
        assert_eq!(s.get(), (-1000, 1000, 500, -1));
    }

    #[test]
    fn rates_50hz_moving_10hz_idle() {
        let slot = ManualControlSlot::default();
        slot.set_enabled(true);
        let mut sch = ManualScheduler::default();
        let mut moving_sends = 0;
        for t in 0..1000u64 {
            slot.set((t % 7) as i16, 0, 500, 0, t); // changes every ms
            if sch.poll(&slot, t).is_some() {
                moving_sends += 1;
            }
        }
        assert!((49..=51).contains(&moving_sends), "{moving_sends}");
        let mut idle_sends = 0;
        for t in 2000..3000u64 {
            if sch.poll(&slot, t).is_some() {
                idle_sends += 1;
            }
        }
        assert!((9..=11).contains(&idle_sends), "{idle_sends}");
    }
}
