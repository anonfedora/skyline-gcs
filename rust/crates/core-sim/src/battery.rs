//! LiPo pack: open-circuit voltage from state of charge, internal-resistance sag under load,
//! coulomb counting. Thrust available falls with voltage, as on a real quad.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Battery {
    pub cells: u8,
    pub capacity_mah: f64,
    pub internal_r_ohm: f64,
    pub consumed_mah: f64,
    pub current_a: f64,
    pub voltage: f64,
}

/// Per-cell open-circuit voltage vs state of charge (typical LiPo curve).
const OCV: [(f64, f64); 11] = [
    (0.0, 3.27),
    (0.05, 3.50),
    (0.10, 3.61),
    (0.20, 3.69),
    (0.30, 3.74),
    (0.40, 3.78),
    (0.50, 3.82),
    (0.60, 3.87),
    (0.70, 3.93),
    (0.85, 4.05),
    (1.00, 4.20),
];

impl Default for Battery {
    fn default() -> Self {
        Self { cells: 4, capacity_mah: 5000.0, internal_r_ohm: 0.025, consumed_mah: 0.0, current_a: 0.0, voltage: 16.8 }
    }
}

impl Battery {
    pub fn soc(&self) -> f64 {
        (1.0 - self.consumed_mah / self.capacity_mah).clamp(0.0, 1.0)
    }

    pub fn ocv(&self) -> f64 {
        let s = self.soc();
        let i = OCV.iter().position(|&(x, _)| x >= s).unwrap_or(OCV.len() - 1).max(1);
        let ((x0, y0), (x1, y1)) = (OCV[i - 1], OCV[i]);
        (y0 + (y1 - y0) * (s - x0) / (x1 - x0)) * self.cells as f64
    }

    pub fn full_voltage(&self) -> f64 {
        4.2 * self.cells as f64
    }

    /// Draw `power_w` for `dt` seconds.
    pub fn step(&mut self, power_w: f64, dt: f64) {
        let ocv = self.ocv();
        // Solve V = OCV - I R with P = V I  ->  I = (OCV - sqrt(OCV² - 4 R P)) / 2R
        let disc = (ocv * ocv - 4.0 * self.internal_r_ohm * power_w).max(0.0);
        let i = (ocv - disc.sqrt()) / (2.0 * self.internal_r_ohm);
        self.current_a = i.max(0.0);
        self.voltage = ocv - self.current_a * self.internal_r_ohm;
        self.consumed_mah += self.current_a * dt / 3.6;
    }

    pub fn remaining_pct(&self) -> i8 {
        (self.soc() * 100.0).round() as i8
    }

    /// Training drill: jump to a given state of charge.
    pub fn set_soc(&mut self, soc: f64) {
        self.consumed_mah = (1.0 - soc.clamp(0.0, 1.0)) * self.capacity_mah;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sag_and_drain() {
        let mut b = Battery::default();
        b.step(0.0, 1.0);
        assert!((b.voltage - 16.8).abs() < 0.01);
        b.step(400.0, 1.0);
        assert!(b.voltage < 16.3, "sag under 400 W: {}", b.voltage);
        // 180 W for 20 min uses most of a 74 Wh pack
        let mut b = Battery::default();
        for _ in 0..1200 {
            b.step(180.0, 1.0);
        }
        assert!(b.soc() < 0.3 && b.soc() > 0.05, "{}", b.soc());
    }
}
