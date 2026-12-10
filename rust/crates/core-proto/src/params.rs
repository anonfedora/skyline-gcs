//! Onboard parameter cache plus the parameters the app must verify before arming.
//! Safety lives on the flight controller: the app only *reads and checks* these.

use std::collections::HashMap;

use crate::MavMessage;
use crate::dialect::*;

#[derive(Default, Debug, Clone)]
pub struct ParamCache {
    pub values: HashMap<String, f32>,
    pub expected_count: u16,
}

impl ParamCache {
    pub fn on_message(&mut self, msg: &MavMessage) -> bool {
        if let MavMessage::PARAM_VALUE(p) = msg {
            let id = p.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
            self.values.insert(id, p.param_value);
            self.expected_count = p.param_count;
            return true;
        }
        false
    }

    pub fn get(&self, id: &str) -> Option<f32> {
        self.values.get(id).copied()
    }

    pub fn complete(&self) -> bool {
        self.expected_count > 0 && self.values.len() >= self.expected_count as usize
    }
}

/// A requirement on an onboard parameter (ArduPilot Copter names).
pub struct SafetyParam {
    pub id: &'static str,
    pub what: &'static str,
    /// Returns true when the value is acceptable.
    pub ok: fn(f32) -> bool,
}

/// Failsafes and fences that must be configured on the drone before the app will arm it.
pub const ARDUCOPTER_SAFETY_PARAMS: &[SafetyParam] = &[
    SafetyParam { id: "FS_THR_ENABLE", what: "RC/throttle failsafe enabled", ok: |v| v >= 1.0 },
    SafetyParam { id: "FS_GCS_ENABLE", what: "GCS (telemetry link) failsafe enabled", ok: |v| v >= 1.0 },
    SafetyParam { id: "BATT_FS_LOW_ACT", what: "low-battery action is RTL/Land/SmartRTL", ok: |v| v >= 1.0 },
    SafetyParam { id: "BATT_FS_CRT_ACT", what: "critical-battery action set", ok: |v| v >= 1.0 },
    SafetyParam { id: "FENCE_ENABLE", what: "geofence enabled", ok: |v| v >= 1.0 },
    SafetyParam { id: "FENCE_ALT_MAX", what: "fence altitude ceiling set (≤ 122 m / 400 ft)", ok: |v| v > 0.0 && v <= 122.0 },
    SafetyParam { id: "FENCE_ACTION", what: "fence breach action is RTL/Land", ok: |v| v >= 1.0 },
    SafetyParam { id: "RTL_ALT", what: "RTL altitude configured (cm)", ok: |v| v >= 1000.0 },
];

pub fn request_list(target: u8) -> MavMessage {
    MavMessage::PARAM_REQUEST_LIST(PARAM_REQUEST_LIST_DATA { target_system: target, target_component: 1 })
}

pub fn request_read(target: u8, id: &str) -> MavMessage {
    MavMessage::PARAM_REQUEST_READ(PARAM_REQUEST_READ_DATA {
        param_index: -1,
        target_system: target,
        target_component: 1,
        param_id: id.into(),
    })
}

pub fn set(target: u8, id: &str, value: f32) -> MavMessage {
    MavMessage::PARAM_SET(PARAM_SET_DATA {
        param_value: value,
        target_system: target,
        target_component: 1,
        param_id: id.into(),
        param_type: MavParamType::MAV_PARAM_TYPE_REAL32,
    })
}
