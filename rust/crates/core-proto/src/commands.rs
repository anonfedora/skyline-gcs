//! Command builders. Every dangerous command is explicit (e.g. force-disarm needs its own call).

use crate::MavMessage;
use crate::dialect::*;
use crate::modes::{Autopilot, FlightMode};

/// ArduPilot "force" magic for arm/disarm (bypasses checks; used only for in-air emergency disarm
/// after an explicit confirmation in the UI).
pub const FORCE_MAGIC: f32 = 21196.0;

pub fn gcs_heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: MavType::MAV_TYPE_GCS,
        autopilot: MavAutopilot::MAV_AUTOPILOT_INVALID,
        base_mode: MavModeFlag::empty(),
        system_status: MavState::MAV_STATE_ACTIVE,
        mavlink_version: 3,
    })
}

pub fn command_long(target: u8, command: MavCmd, p: [f32; 7]) -> MavMessage {
    MavMessage::COMMAND_LONG(COMMAND_LONG_DATA {
        param1: p[0],
        param2: p[1],
        param3: p[2],
        param4: p[3],
        param5: p[4],
        param6: p[5],
        param7: p[6],
        command,
        target_system: target,
        target_component: 1,
        confirmation: 0,
    })
}

pub fn arm(target: u8) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
}

pub fn disarm(target: u8) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, [0.0; 7])
}

/// Emergency disarm in the air. UI must require a hold-to-confirm before calling this.
pub fn force_disarm(target: u8) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, [0.0, FORCE_MAGIC, 0.0, 0.0, 0.0, 0.0, 0.0])
}

pub fn takeoff(target: u8, alt_m: f32) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_NAV_TAKEOFF, [0.0, 0.0, 0.0, f32::NAN, f32::NAN, f32::NAN, alt_m])
}

pub fn set_mode(target: u8, ap: Autopilot, mode: FlightMode) -> Option<MavMessage> {
    let custom = mode.to_custom(ap)?;
    let base = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED.bits() as f32;
    Some(command_long(target, MavCmd::MAV_CMD_DO_SET_MODE, [base, custom as f32, 0.0, 0.0, 0.0, 0.0, 0.0]))
}

pub fn set_message_interval(target: u8, msg_id: u32, hz: f32) -> MavMessage {
    let interval_us = if hz <= 0.0 { -1.0 } else { 1_000_000.0 / hz };
    command_long(target, MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL, [msg_id as f32, interval_us, 0.0, 0.0, 0.0, 0.0, 0.0])
}

pub fn request_message(target: u8, msg_id: u32) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_REQUEST_MESSAGE, [msg_id as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
}

/// "Fly here" in Guided mode: reposition to lat/lon at relative altitude.
pub fn fly_here(target: u8, lat: f64, lon: f64, alt_rel_m: f32) -> MavMessage {
    MavMessage::COMMAND_INT(COMMAND_INT_DATA {
        param1: -1.0,
        param2: 1.0, // MAV_DO_REPOSITION_FLAGS_CHANGE_MODE
        param3: 0.0,
        param4: f32::NAN,
        x: (lat * 1e7) as i32,
        y: (lon * 1e7) as i32,
        z: alt_rel_m,
        command: MavCmd::MAV_CMD_DO_REPOSITION,
        target_system: target,
        target_component: 1,
        frame: MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
        current: 0,
        autocontinue: 0,
    })
}

pub fn mission_start(target: u8) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_MISSION_START, [0.0; 7])
}

pub fn set_current_mission_item(target: u8, seq: u16) -> MavMessage {
    command_long(target, MavCmd::MAV_CMD_DO_SET_MISSION_CURRENT, [seq as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
}

/// Normalised sticks -> MANUAL_CONTROL. x = pitch (fwd +), y = roll (right +), z = throttle 0..1000, r = yaw.
pub fn manual_control(target: u8, x: i16, y: i16, z: i16, r: i16, buttons: u16) -> MavMessage {
    MavMessage::MANUAL_CONTROL(MANUAL_CONTROL_DATA { x, y, z, r, buttons, target, ..Default::default() })
}

pub fn log_request_list(target: u8) -> MavMessage {
    MavMessage::LOG_REQUEST_LIST(LOG_REQUEST_LIST_DATA { start: 0, end: 0xFFFF, target_system: target, target_component: 1 })
}

pub fn log_request_data(target: u8, id: u16, ofs: u32, count: u32) -> MavMessage {
    MavMessage::LOG_REQUEST_DATA(LOG_REQUEST_DATA_DATA { ofs, count, id, target_system: target, target_component: 1 })
}

pub fn log_request_end(target: u8) -> MavMessage {
    MavMessage::LOG_REQUEST_END(LOG_REQUEST_END_DATA { target_system: target, target_component: 1 })
}
