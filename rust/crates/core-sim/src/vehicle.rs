//! The simulator as a MAVLink vehicle (system 1, component 1, ArduPilot Copter semantics).
//! Speaks heartbeat, telemetry streams with `SET_MESSAGE_INTERVAL`, commands with ACKs,
//! parameters, mission/fence/rally protocols, MANUAL_CONTROL, STATUSTEXT and proximity.

use std::collections::HashMap;

use glam::DVec3;

use core_proto::MavMessage;
use core_proto::codec::Codec;
use core_proto::dialect::*;
use core_proto::fence::Geofence;
use core_proto::mission::MissionServer;
use core_proto::modes::{Autopilot, FlightMode};

use crate::DT;
use crate::airframe::Airframe;
use crate::estimator::{Navigator, SensorConfig};
use crate::fc::FlightController;
use crate::params::Params;
use crate::physics::Physics;
use crate::rng::Rng;
use crate::wind::{Wind, WindConfig};
use crate::world::World;

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub airframe: Airframe,
    pub world: World,
    pub wind: WindConfig,
    pub sensors: SensorConfig,
    pub seed: u64,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            airframe: Airframe::default(),
            world: World::default(),
            wind: WindConfig::default(),
            sensors: SensorConfig::default(),
            seed: 1,
        }
    }
}

pub struct SimVehicle {
    pub phys: Physics,
    pub nav: Navigator,
    pub fc: FlightController,
    pub world: World,
    pub wind: Wind,
    pub params: Params,
    pub mission: MissionServer,
    pub rng: Rng,
    pub time_s: f64,
    /// Fault injection: radio link down (drops everything both ways).
    pub link_down: bool,
    codec: Codec,
    out: Vec<u8>,
    streams: HashMap<u32, (f64, f64)>,
    last_hb: f64,
    gcs_sysid: u8,
    proximity: [u16; 72],
    pub last_wind: DVec3,
    reached_sent: usize,
}

impl SimVehicle {
    pub fn new(cfg: SimConfig) -> Self {
        let mut v = Self {
            phys: Physics::new(cfg.airframe),
            nav: Navigator::new(cfg.sensors),
            fc: FlightController::default(),
            world: cfg.world,
            wind: Wind::new(cfg.wind),
            params: Params::default(),
            mission: MissionServer::new(255),
            rng: Rng::new(cfg.seed),
            time_s: 0.0,
            link_down: false,
            codec: Codec::new(1, 1),
            out: Vec::with_capacity(8192),
            streams: HashMap::new(),
            last_hb: -1.0,
            gcs_sysid: 255,
            proximity: [u16::MAX; 72],
            last_wind: DVec3::ZERO,
            reached_sent: 0,
        };
        let g = v.world.ground(0.0, 0.0);
        v.phys.s.pos = DVec3::new(0.0, 0.0, -g);
        v.nav.reset(&v.phys.s);
        // Sensible defaults so telemetry flows even before the GCS requests rates.
        for (id, hz) in [
            (30u32, 4.0),
            (33, 3.0),
            (1, 1.0),
            (24, 1.0),
            (74, 2.0),
            (42, 1.0),
            (193, 1.0),
            (147, 1.0),
            (109, 1.0),
            (330, 2.0),
            (132, 2.0),
            (2, 0.5),
        ] {
            v.streams.insert(id, (1.0 / hz, 0.0));
        }
        v
    }

    // ------------------------------------------------------------------ I/O

    pub fn handle_bytes(&mut self, data: &[u8]) {
        if self.link_down {
            return;
        }
        let mut msgs = vec![];
        self.codec.decode(data, |d| msgs.push(d));
        for d in msgs {
            self.gcs_sysid = d.header.system_id as u8;
            self.handle(&d.msg);
        }
    }

    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Drain output into a caller buffer (no allocation in the real-time loop).
    pub fn drain_output_into(&mut self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&self.out);
        self.out.clear();
    }

    fn send(&mut self, m: MavMessage) {
        if self.link_down {
            return;
        }
        let _ = self.codec.encode(&m, &mut self.out);
    }

    fn ack(&mut self, command: MavCmd, ok: Result<(), String>) {
        let result = match &ok {
            Ok(()) => MavResult::MAV_RESULT_ACCEPTED,
            Err(e) => {
                self.fc.status.push((MavSeverity::MAV_SEVERITY_WARNING, e.clone()));
                MavResult::MAV_RESULT_FAILED
            }
        };
        self.send(MavMessage::COMMAND_ACK(COMMAND_ACK_DATA {
            command,
            result,
            target_system: self.gcs_sysid,
            target_component: 190,
            ..Default::default()
        }));
    }

    pub fn handle(&mut self, msg: &MavMessage) {
        let now = self.time_s;
        match msg {
            MavMessage::HEARTBEAT(h) if h.mavtype == MavType::MAV_TYPE_GCS => {
                self.fc.last_gcs_s = Some(now);
                if self.fc.failsafe == Some(crate::fc::Failsafe::Gcs) {
                    self.fc.failsafe = None; // link restored; ArduPilot stays in RTL, pilot retakes control
                }
            }
            MavMessage::MANUAL_CONTROL(m) => {
                self.fc.sticks = (m.y as f64 / 1000.0, m.x as f64 / 1000.0, (m.z as f64 / 1000.0).clamp(0.0, 1.0), m.r as f64 / 1000.0);
                self.fc.last_manual_s = Some(now);
                if self.fc.failsafe == Some(crate::fc::Failsafe::Radio) {
                    self.fc.failsafe = None;
                }
            }
            MavMessage::COMMAND_LONG(c) => self.command(c.command, [c.param1, c.param2, c.param3, c.param4, c.param5, c.param6, c.param7]),
            MavMessage::COMMAND_INT(c) if c.command == MavCmd::MAV_CMD_DO_REPOSITION => {
                let ll = core_proto::geo::LatLon::from_e7(c.x, c.y);
                let (n, e) = self.world.frame().to_ne(&ll);
                let res = if self.fc.armed {
                    if self.fc.mode != FlightMode::Guided {
                        let _ = self.fc.set_mode(FlightMode::Guided, &self.nav.est);
                    }
                    self.fc.fly_to(DVec3::new(n, e, -(c.z as f64)));
                    Ok(())
                } else {
                    Err("Reposition: not armed".into())
                };
                self.ack(c.command, res);
            }
            #[allow(deprecated)] // legacy GCSs still send SET_MODE
            MavMessage::SET_MODE(s) => {
                let m = FlightMode::from_custom(Autopilot::ArduCopter, s.custom_mode);
                let _ = self.fc.set_mode(m, &self.nav.est);
            }
            MavMessage::PARAM_REQUEST_LIST(_) => {
                let n = self.params.values.len();
                for i in 0..n {
                    self.send_param(i);
                }
            }
            MavMessage::PARAM_REQUEST_READ(r) => {
                let id = r.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
                let idx = if r.param_index >= 0 { Some(r.param_index as usize) } else { self.params.index_of(&id) };
                if let Some(i) = idx {
                    self.send_param(i);
                }
            }
            MavMessage::PARAM_SET(p) => {
                let id = p.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
                if self.params.set(&id, p.param_value) {
                    self.apply_sim_param(&id, p.param_value);
                    if let Some(i) = self.params.index_of(&id) {
                        self.send_param(i);
                    }
                }
            }
            MavMessage::LOG_REQUEST_LIST(_) => {
                // The simulator keeps no dataflash logs; report honestly that there are none.
                self.send(MavMessage::LOG_ENTRY(LOG_ENTRY_DATA { time_utc: 0, size: 0, id: 0, num_logs: 0, last_log_num: 0 }));
            }
            m @ (MavMessage::MISSION_COUNT(_)
            | MavMessage::MISSION_ITEM_INT(_)
            | MavMessage::MISSION_REQUEST_LIST(_)
            | MavMessage::MISSION_REQUEST_INT(_)
            | MavMessage::MISSION_CLEAR_ALL(_)
            | MavMessage::MISSION_ACK(_)) => {
                self.mission.gcs_sysid = self.gcs_sysid;
                for r in self.mission.on_message(m) {
                    self.send(r);
                }
                self.fc.fence = Geofence::from_items(&self.mission.fence);
            }
            _ => {}
        }
    }

    fn command(&mut self, cmd: MavCmd, p: [f32; 7]) {
        let est = self.nav.est.clone();
        match cmd {
            MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
                let force = (p[1] - core_proto::commands::FORCE_MAGIC).abs() < 0.5;
                let r = if p[0] >= 0.5 {
                    self.fc.arm(&est, &self.phys, &self.params, force)
                } else if self.fc.landed || force {
                    self.fc.disarm("command");
                    Ok(())
                } else {
                    Err("Disarm: vehicle is flying (use force)".into())
                };
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_NAV_TAKEOFF => {
                let r = self.fc.takeoff(p[6] as f64, &est);
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_DO_SET_MODE => {
                let m = FlightMode::from_custom(Autopilot::ArduCopter, p[1] as u32);
                let r = self.fc.set_mode(m, &est);
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH => {
                let r = self.fc.set_mode(FlightMode::Rtl, &est);
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_NAV_LAND => {
                let r = self.fc.set_mode(FlightMode::Land, &est);
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_MISSION_START => {
                let r = if self.mission.mission.len() < 2 {
                    Err("Mission: no mission loaded".into())
                } else {
                    let r = self.fc.set_mode(FlightMode::Auto, &est);
                    if r.is_ok() {
                        self.fc.mission_start();
                    }
                    r
                };
                self.ack(cmd, r);
            }
            MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL => {
                let id = p[0] as u32;
                if p[1] < 0.0 {
                    self.streams.remove(&id);
                } else if p[1] > 0.0 {
                    self.streams.insert(id, ((p[1] as f64 / 1e6).max(0.01), self.time_s));
                }
                self.ack(cmd, Ok(()));
            }
            MavCmd::MAV_CMD_REQUEST_MESSAGE => {
                let id = p[0] as u32;
                self.ack(cmd, Ok(()));
                if let Some(m) = self.make(id) {
                    self.send(m);
                }
            }
            _ => self.ack(cmd, Err(format!("{cmd:?} unsupported in simulator"))),
        }
    }

    fn send_param(&mut self, i: usize) {
        let n = self.params.values.len() as u16;
        if let Some((k, v)) = self.params.by_index(i) {
            let m = MavMessage::PARAM_VALUE(PARAM_VALUE_DATA {
                param_value: *v,
                param_count: n,
                param_index: i as u16,
                param_id: k.as_str().into(),
                param_type: MavParamType::MAV_PARAM_TYPE_REAL32,
            });
            self.send(m);
        }
    }

    fn apply_sim_param(&mut self, id: &str, v: f32) {
        match id {
            "SIM_WIND_SPD" => self.wind.cfg.speed_ms = v as f64,
            "SIM_WIND_DIR" => self.wind.cfg.from_deg = v as f64,
            "SIM_WIND_TURB" => self.wind.cfg.turbulence = v as f64,
            "SIM_GPS_DISABLE" => self.nav.gps_fault = v >= 1.0,
            "SIM_GPS1_ENABLE" => self.nav.gps_fault = v < 0.5,
            "SIM_BATT_VOLTAGE" => {
                // Like ArduPilot SITL: set the resting pack voltage; we map it onto state of charge.
                let cells = self.phys.battery.cells as f64;
                let mut lo = 0.0;
                let mut hi = 1.0;
                for _ in 0..30 {
                    let mid = (lo + hi) / 2.0;
                    self.phys.battery.set_soc(mid);
                    if self.phys.battery.ocv() < v as f64 { lo = mid } else { hi = mid }
                }
                let _ = cells;
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ faults (training drills)

    pub fn set_gps_fault(&mut self, on: bool) {
        self.nav.gps_fault = on;
    }

    pub fn set_battery_soc(&mut self, soc: f64) {
        self.phys.battery.set_soc(soc);
    }

    pub fn set_wind(&mut self, cfg: WindConfig) {
        self.wind.cfg = cfg;
    }

    // ------------------------------------------------------------------ time

    /// Lockstep: advance simulated time by `secs` at the fixed 400 Hz step.
    pub fn advance(&mut self, secs: f64) {
        let steps = (secs / DT).round().max(1.0) as usize;
        for _ in 0..steps {
            self.step();
        }
    }

    pub fn step(&mut self) {
        let agl = self.phys.height_agl(&self.world);
        let airspeed = (self.phys.s.vel - self.last_wind).length();
        let wind = if agl > 0.2 { self.wind.step(agl, airspeed, DT, &mut self.rng) } else { DVec3::ZERO };
        self.last_wind = wind;
        self.nav.update(&self.phys.s, DT, &mut self.rng);
        let cmd = self.fc.update(self.time_s, DT, &self.nav.est, &self.phys, &self.params, &self.mission.mission, &self.world);
        self.phys.step(cmd, wind, &self.world, DT);
        self.time_s += DT;
        self.emit_streams();
    }

    fn emit_streams(&mut self) {
        let t = self.time_s;
        if t - self.last_hb >= 1.0 {
            self.last_hb = t;
            let hb = self.heartbeat();
            self.send(hb);
        }
        let due: Vec<u32> = self.streams.iter().filter(|(_, (_, next))| t >= *next).map(|(id, _)| *id).collect();
        for id in due {
            if let Some(e) = self.streams.get_mut(&id) {
                e.1 = t + e.0;
            }
            if let Some(m) = self.make(id) {
                self.send(m);
            }
        }
        let texts: Vec<_> = self.fc.status.drain(..).collect();
        for (sev, text) in texts {
            self.send(MavMessage::STATUSTEXT(STATUSTEXT_DATA { severity: sev, text: text.as_str().into(), ..Default::default() }));
        }
        while self.reached_sent < self.fc.reached.len() {
            let seq = self.fc.reached[self.reached_sent];
            self.reached_sent += 1;
            self.send(MavMessage::MISSION_ITEM_REACHED(MISSION_ITEM_REACHED_DATA { seq }));
        }
    }

    fn heartbeat(&self) -> MavMessage {
        let mut base = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | MavModeFlag::MAV_MODE_FLAG_STABILIZE_ENABLED;
        if self.fc.armed {
            base |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
        }
        if matches!(self.fc.mode, FlightMode::Auto | FlightMode::Guided | FlightMode::Rtl) {
            base |= MavModeFlag::MAV_MODE_FLAG_GUIDED_ENABLED | MavModeFlag::MAV_MODE_FLAG_AUTO_ENABLED;
        }
        let status = if self.phys.crashed.is_some() || self.fc.failsafe.is_some() {
            MavState::MAV_STATE_CRITICAL
        } else if self.fc.armed {
            MavState::MAV_STATE_ACTIVE
        } else {
            MavState::MAV_STATE_STANDBY
        };
        MavMessage::HEARTBEAT(HEARTBEAT_DATA {
            custom_mode: self.fc.mode.to_custom(Autopilot::ArduCopter).unwrap_or(0),
            mavtype: MavType::MAV_TYPE_QUADROTOR,
            autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: base,
            system_status: status,
            mavlink_version: 3,
        })
    }

    fn make(&mut self, id: u32) -> Option<MavMessage> {
        let t_ms = (self.time_s * 1000.0) as u32;
        let est = &self.nav.est;
        let frame = self.world.frame();
        let ll = frame.to_latlon(est.pos.x, est.pos.y);
        let up = -est.pos.z;
        let msl = self.world.home_msl_m + up;
        let (roll, pitch, yaw) = self.phys.euler();
        let b = &self.phys.battery;
        Some(match id {
            0 => self.heartbeat(),
            1 => {
                let mut health = MavSysStatusSensor::all();
                if !est.gps_ok {
                    health.remove(MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_GPS);
                }
                MavMessage::SYS_STATUS(SYS_STATUS_DATA {
                    onboard_control_sensors_present: MavSysStatusSensor::all(),
                    onboard_control_sensors_enabled: MavSysStatusSensor::all(),
                    onboard_control_sensors_health: health,
                    load: 250,
                    voltage_battery: (b.voltage * 1000.0) as u16,
                    current_battery: (b.current_a * 100.0) as i16,
                    battery_remaining: b.remaining_pct(),
                    ..Default::default()
                })
            }
            2 => MavMessage::SYSTEM_TIME(SYSTEM_TIME_DATA { time_unix_usec: 0, time_boot_ms: t_ms }),
            24 => {
                let g = frame.to_latlon(est.gps_pos.x, est.gps_pos.y);
                let v = (self.phys.s.vel.x.hypot(self.phys.s.vel.y) * 100.0) as u16;
                MavMessage::GPS_RAW_INT(GPS_RAW_INT_DATA {
                    time_usec: (self.time_s * 1e6) as u64,
                    lat: g.lat_e7(),
                    lon: g.lon_e7(),
                    alt: ((self.world.home_msl_m - est.gps_pos.z) * 1000.0) as i32,
                    eph: (est.hdop * 100.0) as u16,
                    epv: (est.hdop * 150.0) as u16,
                    vel: v,
                    cog: ((self.phys.s.vel.y.atan2(self.phys.s.vel.x).to_degrees().rem_euclid(360.0)) * 100.0) as u16,
                    fix_type: if est.fix_type >= 3 { GpsFixType::GPS_FIX_TYPE_3D_FIX } else { GpsFixType::GPS_FIX_TYPE_NO_FIX },
                    satellites_visible: est.satellites,
                    ..Default::default()
                })
            }
            30 => MavMessage::ATTITUDE(ATTITUDE_DATA {
                time_boot_ms: t_ms,
                roll: roll as f32,
                pitch: pitch as f32,
                yaw: yaw as f32,
                rollspeed: self.phys.s.rates.x as f32,
                pitchspeed: self.phys.s.rates.y as f32,
                yawspeed: self.phys.s.rates.z as f32,
            }),
            33 => MavMessage::GLOBAL_POSITION_INT(GLOBAL_POSITION_INT_DATA {
                time_boot_ms: t_ms,
                lat: ll.lat_e7(),
                lon: ll.lon_e7(),
                alt: (msl * 1000.0) as i32,
                relative_alt: (up * 1000.0) as i32,
                vx: (est.vel.x * 100.0) as i16,
                vy: (est.vel.y * 100.0) as i16,
                vz: (est.vel.z * 100.0) as i16,
                hdg: ((yaw.to_degrees().rem_euclid(360.0)) * 100.0) as u16,
            }),
            42 => MavMessage::MISSION_CURRENT(MISSION_CURRENT_DATA {
                seq: self.fc.mission_current,
                total: self.mission.mission.len() as u16,
                mission_state: if self.fc.mode == FlightMode::Auto { MissionState::MISSION_STATE_ACTIVE } else { MissionState::DEFAULT },
                ..Default::default()
            }),
            74 => MavMessage::VFR_HUD(VFR_HUD_DATA {
                airspeed: (self.phys.s.vel - self.last_wind).length() as f32,
                groundspeed: est.vel.x.hypot(est.vel.y) as f32,
                alt: msl as f32,
                climb: -est.vel.z as f32,
                heading: (yaw.to_degrees().rem_euclid(360.0)) as i16,
                throttle: (self.phys.w.iter().map(|w| w * w).sum::<f64>() / 4.0 * 100.0) as u16,
            }),
            109 => {
                let d = est.pos.length().max(1.0);
                let rssi = (230.0 - 22.0 * d.log10()).clamp(0.0, 254.0) as u8;
                MavMessage::RADIO_STATUS(RADIO_STATUS_DATA {
                    rxerrors: 0,
                    fixed: 0,
                    rssi,
                    remrssi: rssi.saturating_sub(3),
                    txbuf: 100,
                    noise: 40,
                    remnoise: 42,
                })
            }
            132 => MavMessage::DISTANCE_SENSOR(DISTANCE_SENSOR_DATA {
                time_boot_ms: t_ms,
                min_distance: 20,
                max_distance: 4000,
                current_distance: (self.phys.height_agl(&self.world).clamp(0.2, 40.0) * 100.0) as u16,
                mavtype: MavDistanceSensor::MAV_DISTANCE_SENSOR_LASER,
                orientation: MavSensorOrientation::MAV_SENSOR_ROTATION_PITCH_270,
                ..Default::default()
            }),
            147 => {
                let mut voltages = [u16::MAX; 10];
                voltages[0] = (b.voltage * 1000.0) as u16;
                MavMessage::BATTERY_STATUS(BATTERY_STATUS_DATA {
                    current_consumed: b.consumed_mah as i32,
                    energy_consumed: -1,
                    temperature: i16::MAX,
                    voltages,
                    current_battery: (b.current_a * 100.0) as i16,
                    battery_remaining: b.remaining_pct(),
                    ..Default::default()
                })
            }
            148 => MavMessage::AUTOPILOT_VERSION(AUTOPILOT_VERSION_DATA {
                capabilities: MavProtocolCapability::MAV_PROTOCOL_CAPABILITY_MAVLINK2
                    | MavProtocolCapability::MAV_PROTOCOL_CAPABILITY_MISSION_INT
                    | MavProtocolCapability::MAV_PROTOCOL_CAPABILITY_MISSION_FENCE
                    | MavProtocolCapability::MAV_PROTOCOL_CAPABILITY_TERRAIN,
                flight_sw_version: (4 << 24) | (6 << 16),
                ..Default::default()
            }),
            193 => {
                let mut f = EkfStatusFlags::EKF_ATTITUDE | EkfStatusFlags::EKF_VELOCITY_VERT | EkfStatusFlags::EKF_POS_VERT_ABS;
                if est.gps_ok {
                    f |= EkfStatusFlags::EKF_VELOCITY_HORIZ
                        | EkfStatusFlags::EKF_POS_HORIZ_ABS
                        | EkfStatusFlags::EKF_POS_HORIZ_REL
                        | EkfStatusFlags::EKF_PRED_POS_HORIZ_ABS;
                } else {
                    f |= EkfStatusFlags::EKF_CONST_POS_MODE;
                }
                MavMessage::EKF_STATUS_REPORT(EKF_STATUS_REPORT_DATA {
                    velocity_variance: est.horiz_variance as f32,
                    pos_horiz_variance: est.horiz_variance as f32,
                    pos_vert_variance: 0.05,
                    compass_variance: 0.05,
                    terrain_alt_variance: 0.0,
                    flags: f,
                    airspeed_variance: 0.0,
                })
            }
            242 => {
                let h = self.world.home;
                MavMessage::HOME_POSITION(HOME_POSITION_DATA {
                    latitude: h.lat_e7(),
                    longitude: h.lon_e7(),
                    altitude: (self.world.home_msl_m * 1000.0) as i32,
                    q: [1.0, 0.0, 0.0, 0.0],
                    ..Default::default()
                })
            }
            330 => {
                let mut d = [u16::MAX; 72];
                self.world.proximity(self.phys.s.pos, yaw, &mut d);
                self.proximity = d;
                MavMessage::OBSTACLE_DISTANCE(OBSTACLE_DISTANCE_DATA {
                    time_usec: (self.time_s * 1e6) as u64,
                    distances: d,
                    min_distance: 20,
                    max_distance: (self.world.proximity_range_m * 100.0) as u16,
                    sensor_type: MavDistanceSensor::MAV_DISTANCE_SENSOR_LASER,
                    increment: 5,
                    frame: MavFrame::MAV_FRAME_BODY_FRD,
                    ..Default::default()
                })
            }
            _ => return None,
        })
    }

    /// Ground-truth for the 3D/2D views and for scoring (never sent over MAVLink).
    pub fn truth(&self) -> crate::runner::RenderState {
        let q = self.phys.s.att;
        crate::runner::RenderState {
            t: self.time_s,
            pos: self.phys.s.pos.to_array(),
            vel: self.phys.s.vel.to_array(),
            att: [q.w, q.x, q.y, q.z],
            motors: self.phys.w,
            armed: self.fc.armed,
            crashed: self.phys.crashed.is_some(),
            wind: self.last_wind.to_array(),
        }
    }
}
