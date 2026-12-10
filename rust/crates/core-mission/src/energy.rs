//! Simple, conservative multirotor energy model for planning (not for in-flight decisions; the
//! flight controller's battery failsafe is the authority).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnergyModel {
    pub capacity_mah: f64,
    pub nominal_v: f64,
    /// Average power while cruising (W). Measure from logs; default fits a 1.5 kg quad.
    pub cruise_power_w: f64,
    pub hover_power_w: f64,
    /// Never plan to use more than this fraction of the pack.
    pub usable_fraction: f64,
}

impl Default for EnergyModel {
    fn default() -> Self {
        Self { capacity_mah: 5000.0, nominal_v: 14.8, cruise_power_w: 230.0, hover_power_w: 210.0, usable_fraction: 0.7 }
    }
}

impl EnergyModel {
    pub fn usable_wh(&self) -> f64 {
        self.capacity_mah / 1000.0 * self.nominal_v * self.usable_fraction
    }

    /// Endurance in seconds on one pack at cruise.
    pub fn endurance_s(&self) -> f64 {
        self.usable_wh() / self.cruise_power_w * 3600.0
    }

    pub fn energy_wh(&self, cruise_s: f64, hover_s: f64, climb_m: f64, mass_kg: f64) -> f64 {
        // Climb energy (m g h) at ~50% efficiency on top of hover power.
        (self.cruise_power_w * cruise_s + self.hover_power_w * hover_s) / 3600.0 + mass_kg * 9.81 * climb_m.max(0.0) / 0.5 / 3600.0
    }

    pub fn batteries_needed(&self, flight_time_s: f64) -> u32 {
        (flight_time_s / self.endurance_s()).ceil().max(1.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endurance_reasonable() {
        let e = EnergyModel::default();
        let min = e.endurance_s() / 60.0;
        assert!((10.0..20.0).contains(&min), "{min} min");
        assert_eq!(e.batteries_needed(e.endurance_s() * 2.5), 3);
    }
}
