//! `core-proto`: everything that understands MAVLink but knows nothing about transports.
//!
//! * [`codec`]   – streaming MAVLink 1/2 framer, encoder/decoder, MAVLink 2 signing.
//! * [`vehicle`] – the latest-state vehicle model and the cheap `Copy` snapshot pushed to the UI.
//! * [`mission`] – MAVLink mission protocol (upload/download/clear) as pure state machines,
//!   shared by mission, fence and rally transfers.
//! * [`fence`]   – inclusion/exclusion polygons & circles, rally points, point-in-zone maths.
//! * [`commands`]/[`streams`] – command builders and the `SET_MESSAGE_INTERVAL` stream plan.
//! * [`preflight`] – arming checklist evaluated from vehicle state + onboard parameters.
//! * [`params`]  – parameter cache and the list of safety-critical onboard parameters.
//! * [`tlog`]    – raw `.tlog` writer/reader used for recording and replay.
//!
//! All state machines are pure (`fn on_message(..) -> Vec<MavMessage>`, `fn tick(now)`), so the
//! same code runs against the built-in simulator, ArduPilot SITL, replayed logs and real drones.

pub mod codec;
pub mod commands;
pub mod fence;
pub mod geo;
pub mod logs;
pub mod mission;
pub mod modes;
pub mod params;
pub mod preflight;
pub mod streams;
pub mod tlog;
pub mod units;
pub mod vehicle;

/// The dialect used everywhere. `ardupilotmega` includes `common`.
pub use mavlink::dialects::ardupilotmega as dialect;
pub use mavlink::dialects::ardupilotmega::MavMessage;

/// Our GCS identity on the MAVLink network (Mission Planner / QGC use 255/190 too).
pub const GCS_SYSTEM_ID: u8 = 255;
pub const GCS_COMPONENT_ID: u8 = 190; // MAV_COMP_ID_MISSIONPLANNER
