//! Telemetry stream plan. We request only what we display, at the rates we need, with
//! `MAV_CMD_SET_MESSAGE_INTERVAL` (not the deprecated REQUEST_DATA_STREAM), which saves
//! radio bandwidth on 57600-baud SiK links and battery on the phone.

use crate::MavMessage;
use crate::commands::set_message_interval;

/// (message id, Hz)
pub const DEFAULT_PLAN: &[(u32, f32)] = &[
    (30, 15.0),  // ATTITUDE            10-20 Hz
    (33, 5.0),   // GLOBAL_POSITION_INT 5 Hz
    (74, 5.0),   // VFR_HUD             5 Hz
    (1, 2.0),    // SYS_STATUS          1-2 Hz
    (24, 2.0),   // GPS_RAW_INT         1-2 Hz
    (147, 1.0),  // BATTERY_STATUS      1 Hz
    (193, 1.0),  // EKF_STATUS_REPORT   1 Hz
    (42, 1.0),   // MISSION_CURRENT     1 Hz
    (330, 10.0), // OBSTACLE_DISTANCE   10 Hz (ignored if no proximity sensor)
    (132, 5.0),  // DISTANCE_SENSOR     5 Hz
    (136, 0.2),  // TERRAIN_REPORT      0.2 Hz
];

/// Slimmer plan for weak links (high packet loss): halves everything except attitude floor.
pub fn plan_for_link(loss_pct: f32) -> Vec<(u32, f32)> {
    if loss_pct < 15.0 {
        return DEFAULT_PLAN.to_vec();
    }
    DEFAULT_PLAN.iter().map(|&(id, hz)| (id, if id == 30 { 10.0 } else { (hz / 2.0).max(0.2) })).collect()
}

pub fn requests(target: u8, plan: &[(u32, f32)]) -> Vec<MavMessage> {
    plan.iter().map(|&(id, hz)| set_message_interval(target, id, hz)).collect()
}

/// GCS heartbeat rate (Hz).
pub const GCS_HEARTBEAT_HZ: f32 = 1.0;
/// Max UI snapshot push rate (Hz).
pub const UI_SNAPSHOT_HZ: f32 = 30.0;
/// MANUAL_CONTROL while sticks move / idle keep-alive.
pub const MANUAL_ACTIVE_HZ: f32 = 50.0;
pub const MANUAL_IDLE_HZ: f32 = 10.0;
