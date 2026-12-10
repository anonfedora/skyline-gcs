//! DJI shim (used only by the `dji` product flavor).
//!
//! DJI aircraft don't speak MAVLink. Instead of adding DJI branches to the UI, the Kotlin
//! `DjiVehicleAdapter` reads telemetry from DJI MSDK V5, hands it to [`DjiShim::telemetry`],
//! which encodes it as an ArduPilot-style MAVLink vehicle, and pushes those bytes into a normal
//! session through the byte bridge. Commands coming back from the session are decoded here into
//! a small [`DjiCommand`] set that the adapter executes with MSDK calls (take-off, land, go-home,
//! virtual stick, waypoint missions). DJI's own geofencing, no-fly database and obstacle
//! sensing stay in charge: nothing here bypasses them.

use std::sync::Mutex;

use core_proto::MavMessage;
use core_proto::codec::Codec;
use core_proto::dialect::*;
use core_proto::geo::LatLon;
use core_proto::mission::MissionServer;
use core_proto::modes::{Autopilot, FlightMode};

use crate::api::{PlanItem, UiMode};

#[derive(uniffi::Record, Clone, Debug, Default)]
pub struct DjiTelemetry {
    pub lat: f64,
    pub lon: f64,
    pub alt_rel_m: f32,
    pub home_msl_m: f32,
    pub roll_deg: f32,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub vn: f32,
    pub ve: f32,
    pub vd: f32,
    pub battery_pct: i8,
    pub battery_v: f32,
    pub satellites: u8,
    pub gps_ok: bool,
    pub motors_on: bool,
    /// DJI FlightMode mapped by the adapter (GPS→Loiter, ATTI→AltHold, GO_HOME→Rtl, ...).
    pub mode: Option<UiMode>,
    pub home_lat: Option<f64>,
    pub home_lon: Option<f64>,
    pub time_ms: u32,
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum DjiCommand {
    MotorsOn,
    MotorsOff,
    Takeoff,
    Land,
    GoHome,
    /// Normalised MANUAL_CONTROL: pitch/roll/yaw -1..1, throttle 0..1 → VirtualStickManager.
    Sticks {
        pitch: f32,
        roll: f32,
        throttle: f32,
        yaw: f32,
    },
    /// Mission uploaded by the app → build a WPML/KMZ and upload with WaypointMissionManager.
    MissionReady {
        items: Vec<PlanItem>,
    },
    StartMission,
    PauseMission,
}

#[derive(uniffi::Object)]
pub struct DjiShim {
    inner: Mutex<Inner>,
}

struct Inner {
    codec: Codec,
    out: Vec<u8>,
    mission: MissionServer,
    last_generation: u32,
}

impl Inner {
    fn send(&mut self, m: MavMessage) {
        let _ = self.codec.encode(&m, &mut self.out);
    }
    fn ack(&mut self, command: MavCmd, ok: bool) {
        let result = if ok { MavResult::MAV_RESULT_ACCEPTED } else { MavResult::MAV_RESULT_UNSUPPORTED };
        self.send(MavMessage::COMMAND_ACK(COMMAND_ACK_DATA {
            command,
            result,
            target_system: 255,
            target_component: 190,
            ..Default::default()
        }));
    }
}

impl Default for DjiShim {
    fn default() -> Self {
        Self { inner: Mutex::new(Inner { codec: Codec::new(1, 1), out: vec![], mission: MissionServer::new(255), last_generation: 0 }) }
    }
}

#[uniffi::export]
impl DjiShim {
    #[uniffi::constructor]
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self::default())
    }

    /// Encode one telemetry sample (call at 10 Hz) and return MAVLink bytes for the bridge.
    pub fn telemetry(&self, t: DjiTelemetry) -> Vec<u8> {
        let mut g = self.inner.lock().unwrap();
        let mode = t.mode.and_then(|m| m.to_mode()).unwrap_or(FlightMode::Loiter);
        let mut base = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | MavModeFlag::MAV_MODE_FLAG_STABILIZE_ENABLED;
        if t.motors_on {
            base |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
        }
        g.send(MavMessage::HEARTBEAT(HEARTBEAT_DATA {
            custom_mode: mode.to_custom(Autopilot::ArduCopter).unwrap_or(5),
            mavtype: MavType::MAV_TYPE_QUADROTOR,
            autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: base,
            system_status: if t.motors_on { MavState::MAV_STATE_ACTIVE } else { MavState::MAV_STATE_STANDBY },
            mavlink_version: 3,
        }));
        g.send(MavMessage::ATTITUDE(ATTITUDE_DATA {
            time_boot_ms: t.time_ms,
            roll: t.roll_deg.to_radians(),
            pitch: t.pitch_deg.to_radians(),
            yaw: t.yaw_deg.to_radians(),
            ..Default::default()
        }));
        let p = LatLon::new(t.lat, t.lon);
        g.send(MavMessage::GLOBAL_POSITION_INT(GLOBAL_POSITION_INT_DATA {
            time_boot_ms: t.time_ms,
            lat: p.lat_e7(),
            lon: p.lon_e7(),
            alt: ((t.home_msl_m + t.alt_rel_m) * 1000.0) as i32,
            relative_alt: (t.alt_rel_m * 1000.0) as i32,
            vx: (t.vn * 100.0) as i16,
            vy: (t.ve * 100.0) as i16,
            vz: (t.vd * 100.0) as i16,
            hdg: (t.yaw_deg.rem_euclid(360.0) * 100.0) as u16,
        }));
        g.send(MavMessage::VFR_HUD(VFR_HUD_DATA {
            groundspeed: t.vn.hypot(t.ve),
            climb: -t.vd,
            alt: t.home_msl_m + t.alt_rel_m,
            heading: t.yaw_deg.rem_euclid(360.0) as i16,
            ..Default::default()
        }));
        g.send(MavMessage::SYS_STATUS(SYS_STATUS_DATA {
            voltage_battery: (t.battery_v * 1000.0) as u16,
            battery_remaining: t.battery_pct,
            current_battery: -1,
            ..Default::default()
        }));
        g.send(MavMessage::GPS_RAW_INT(GPS_RAW_INT_DATA {
            lat: p.lat_e7(),
            lon: p.lon_e7(),
            fix_type: if t.gps_ok { GpsFixType::GPS_FIX_TYPE_3D_FIX } else { GpsFixType::GPS_FIX_TYPE_NO_FIX },
            satellites_visible: t.satellites,
            eph: if t.gps_ok { 80 } else { u16::MAX },
            ..Default::default()
        }));
        let ekf = if t.gps_ok {
            EkfStatusFlags::EKF_ATTITUDE
                | EkfStatusFlags::EKF_VELOCITY_HORIZ
                | EkfStatusFlags::EKF_POS_HORIZ_ABS
                | EkfStatusFlags::EKF_POS_VERT_ABS
        } else {
            EkfStatusFlags::EKF_ATTITUDE
        };
        g.send(MavMessage::EKF_STATUS_REPORT(EKF_STATUS_REPORT_DATA { flags: ekf, ..Default::default() }));
        if let (Some(la), Some(lo)) = (t.home_lat, t.home_lon) {
            let h = LatLon::new(la, lo);
            g.send(MavMessage::HOME_POSITION(HOME_POSITION_DATA {
                latitude: h.lat_e7(),
                longitude: h.lon_e7(),
                altitude: (t.home_msl_m * 1000.0) as i32,
                q: [1.0, 0.0, 0.0, 0.0],
                ..Default::default()
            }));
        }
        std::mem::take(&mut g.out)
    }

    /// Bytes from the session (GCS → vehicle). Returns DJI actions; replies are queued for
    /// [`DjiShim::take_output`].
    pub fn on_gcs_bytes(&self, data: Vec<u8>) -> Vec<DjiCommand> {
        let mut g = self.inner.lock().unwrap();
        let mut msgs = vec![];
        g.codec.decode(&data, |d| msgs.push(d.msg));
        let mut cmds = vec![];
        for m in msgs {
            match &m {
                MavMessage::COMMAND_LONG(c) => {
                    let action = match c.command {
                        MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
                            Some(if c.param1 >= 0.5 { DjiCommand::MotorsOn } else { DjiCommand::MotorsOff })
                        }
                        MavCmd::MAV_CMD_NAV_TAKEOFF => Some(DjiCommand::Takeoff),
                        MavCmd::MAV_CMD_NAV_LAND => Some(DjiCommand::Land),
                        MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH => Some(DjiCommand::GoHome),
                        MavCmd::MAV_CMD_MISSION_START => Some(DjiCommand::StartMission),
                        MavCmd::MAV_CMD_DO_SET_MODE => match FlightMode::from_custom(Autopilot::ArduCopter, c.param2 as u32) {
                            FlightMode::Rtl | FlightMode::SmartRtl => Some(DjiCommand::GoHome),
                            FlightMode::Land => Some(DjiCommand::Land),
                            FlightMode::Auto => Some(DjiCommand::StartMission),
                            FlightMode::Loiter | FlightMode::PosHold => Some(DjiCommand::PauseMission),
                            _ => None,
                        },
                        MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL | MavCmd::MAV_CMD_REQUEST_MESSAGE => {
                            g.ack(c.command, true);
                            None
                        }
                        _ => None,
                    };
                    if let Some(a) = action {
                        g.ack(c.command, true);
                        cmds.push(a);
                    } else if !matches!(c.command, MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL | MavCmd::MAV_CMD_REQUEST_MESSAGE) {
                        g.ack(c.command, false);
                    }
                }
                MavMessage::MANUAL_CONTROL(mc) => cmds.push(DjiCommand::Sticks {
                    pitch: mc.x as f32 / 1000.0,
                    roll: mc.y as f32 / 1000.0,
                    throttle: mc.z as f32 / 1000.0,
                    yaw: mc.r as f32 / 1000.0,
                }),
                other => {
                    let replies = g.mission.on_message(other);
                    for r in replies {
                        g.send(r);
                    }
                    if g.mission.generation != g.last_generation {
                        g.last_generation = g.mission.generation;
                        let items = g.mission.mission.iter().map(PlanItem::from).collect();
                        cmds.push(DjiCommand::MissionReady { items });
                    }
                }
            }
        }
        cmds
    }

    pub fn take_output(&self) -> Vec<u8> {
        std::mem::take(&mut self.inner.lock().unwrap().out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_proto::commands;
    use core_proto::mission::{MissionItem, MissionKind, TransferState, Upload};

    #[test]
    fn telemetry_decodes_and_commands_map() {
        let shim = DjiShim::new();
        let bytes = shim.telemetry(DjiTelemetry {
            lat: 9.0,
            lon: 7.0,
            alt_rel_m: 12.0,
            battery_pct: 80,
            battery_v: 15.6,
            gps_ok: true,
            satellites: 18,
            motors_on: true,
            mode: Some(UiMode::Loiter),
            ..Default::default()
        });
        let mut gcs = Codec::new(255, 190);
        let mut st = core_proto::vehicle::VehicleState::new();
        let mut alerts = vec![];
        gcs.decode(&bytes, |d| st.apply(1, &d.msg, 1, &mut alerts));
        assert!(st.snap.armed && st.snap.mode == FlightMode::Loiter);
        assert!((st.snap.alt_rel_m - 12.0).abs() < 0.01);

        let mut b = vec![];
        gcs.encode(&commands::set_mode(1, Autopilot::ArduCopter, FlightMode::Rtl).unwrap(), &mut b).unwrap();
        gcs.encode(&commands::manual_control(1, 500, 0, 600, 0, 0), &mut b).unwrap();
        let cmds = shim.on_gcs_bytes(b);
        assert_eq!(cmds[0], DjiCommand::GoHome);
        assert!(matches!(cmds[1], DjiCommand::Sticks { pitch, .. } if (pitch - 0.5).abs() < 1e-6));
    }

    #[test]
    fn mission_upload_through_shim() {
        let shim = DjiShim::new();
        let mut gcs = Codec::new(255, 190);
        let h = LatLon::new(9.0, 7.0);
        let mut up = Upload::new(
            1,
            MissionKind::Mission,
            vec![MissionItem::home_placeholder(h), MissionItem::waypoint(h.offset(50.0, 0.0), 30.0, 0.0)],
        );
        let mut q = up.start(0);
        let mut ready = None;
        for _ in 0..20 {
            let mut b = vec![];
            for m in q.drain(..) {
                gcs.encode(&m, &mut b).unwrap();
            }
            for c in shim.on_gcs_bytes(b) {
                if let DjiCommand::MissionReady { items } = c {
                    ready = Some(items);
                }
            }
            let out = shim.take_output();
            let mut replies = vec![];
            gcs.decode(&out, |d| replies.push(d.msg));
            for r in replies {
                q.extend(up.on_message(&r, 0));
            }
        }
        assert_eq!(up.state, TransferState::Done);
        assert_eq!(ready.unwrap().len(), 2);
    }
}
