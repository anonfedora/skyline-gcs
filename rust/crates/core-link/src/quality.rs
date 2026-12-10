//! Link quality: packet loss from MAVLink sequence gaps (per sender), plus RSSI/noise from
//! RADIO_STATUS (SiK radios). Shown permanently in the HUD.

use std::collections::HashMap;

#[derive(Default, Clone, Debug)]
pub struct LinkQuality {
    last_seq: HashMap<(u32, u8), u8>,
    /// Exponentially weighted counts so the percentage reflects the last few seconds.
    received: f64,
    lost: f64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub total_lost: u64,
    pub total_received: u64,
}

const DECAY: f64 = 0.995;

impl LinkQuality {
    pub fn on_frame(&mut self, sysid: u32, compid: u8, seq: u8) {
        let lost = match self.last_seq.insert((sysid, compid), seq) {
            Some(prev) => seq.wrapping_sub(prev).wrapping_sub(1) as u64,
            None => 0,
        };
        // A huge "gap" is a sender reboot, not 200+ lost packets.
        let lost = if lost > 128 { 0 } else { lost };
        self.received = self.received * DECAY + 1.0;
        self.lost = self.lost * DECAY + lost as f64;
        self.total_lost += lost;
        self.total_received += 1;
    }

    pub fn loss_pct(&self) -> f32 {
        let t = self.received + self.lost;
        if t < 1.0 { 0.0 } else { (100.0 * self.lost / t) as f32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gap_and_wraparound() {
        let mut q = LinkQuality::default();
        for s in [250u8, 251, 253, 254, 255, 0, 1] {
            q.on_frame(1, 1, s); // one lost (252), wraps cleanly 255 -> 0
        }
        assert_eq!(q.total_lost, 1);
        assert!(q.loss_pct() > 10.0 && q.loss_pct() < 20.0, "{}", q.loss_pct());
    }
    #[test]
    fn reboot_not_counted() {
        let mut q = LinkQuality::default();
        q.on_frame(1, 1, 100);
        q.on_frame(1, 1, 3);
        assert_eq!(q.total_lost, 0);
    }
}
