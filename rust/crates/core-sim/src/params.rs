//! Simulated onboard parameters (ArduPilot Copter names). Readable/settable over MAVLink, so
//! the app's pre-flight checklist and failsafe screens work against the simulator unchanged.
//!
//! Note: these defaults represent a *correctly configured* drone (fence + failsafes on). Stock
//! ArduPilot ships with some of them disabled; the app's checklist will catch that on real craft.

use std::collections::BTreeMap;

pub const DEFAULTS: &[(&str, f32)] = &[
    ("FS_THR_ENABLE", 1.0),
    ("FS_GCS_ENABLE", 1.0),
    ("FS_GCS_TIMEOUT", 5.0),
    ("FS_EKF_ACTION", 1.0),
    ("BATT_LOW_VOLT", 14.0),
    ("BATT_CRT_VOLT", 13.2),
    ("BATT_FS_LOW_ACT", 2.0),
    ("BATT_FS_CRT_ACT", 1.0),
    ("BATT_CAPACITY", 5000.0),
    ("FENCE_ENABLE", 1.0),
    ("FENCE_TYPE", 7.0),
    ("FENCE_ALT_MAX", 120.0),
    ("FENCE_RADIUS", 500.0),
    ("FENCE_ACTION", 1.0),
    ("RTL_ALT", 1500.0),
    ("RTL_SPEED", 0.0),
    ("WPNAV_SPEED", 1000.0),
    ("WPNAV_RADIUS", 200.0),
    ("LAND_SPEED", 50.0),
    ("LAND_SPEED_HIGH", 150.0),
    ("PILOT_SPEED_UP", 250.0),
    ("ANGLE_MAX", 3000.0),
    ("MOT_SPIN_ARM", 0.10),
    ("AVOID_ENABLE", 7.0),
    ("AVOID_MARGIN", 2.0),
    ("PRX1_TYPE", 10.0),
    ("OA_TYPE", 1.0),
    ("OA_BR_LOOKAHEAD", 5.0),
    ("OA_MARGIN_MAX", 5.0),
    ("TERRAIN_ENABLE", 1.0),
    ("TERRAIN_SPACING", 100.0),
    ("SIM_WIND_SPD", 0.0),
    ("SIM_WIND_DIR", 0.0),
    ("SIM_WIND_TURB", 0.0),
    ("SIM_GPS_DISABLE", 0.0),
    ("SIM_GPS1_ENABLE", 1.0),
    ("SIM_BATT_VOLTAGE", 16.8),
];

#[derive(Clone, Debug)]
pub struct Params {
    pub values: BTreeMap<String, f32>,
}

impl Default for Params {
    fn default() -> Self {
        Self { values: DEFAULTS.iter().map(|(k, v)| (k.to_string(), *v)).collect() }
    }
}

impl Params {
    pub fn get(&self, k: &str) -> f32 {
        self.values.get(k).copied().unwrap_or(0.0)
    }
    pub fn set(&mut self, k: &str, v: f32) -> bool {
        match self.values.get_mut(k) {
            Some(x) => {
                *x = v;
                true
            }
            None => false,
        }
    }
    pub fn index_of(&self, k: &str) -> Option<usize> {
        self.values.keys().position(|x| x == k)
    }
    pub fn by_index(&self, i: usize) -> Option<(&String, &f32)> {
        self.values.iter().nth(i)
    }
}
