//! Latest-state vehicle model. Rust owns high-rate state; the UI reads a `Copy` [`Snapshot`]
//! at most 30 Hz, so Compose never recomposes per MAVLink message.

use serde::{Deserialize, Serialize};

use crate::MavMessage;
use crate::dialect::*;
use crate::geo::LatLon;
use crate::modes::{Autopilot, FlightMode};

/// Number of 5° sectors in OBSTACLE_DISTANCE (72 × 5° = 360°).
pub const PROXIMITY_SECTORS: usize = 72;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub connected: bool,
    pub system_id: u8,
    pub armed: bool,
    pub mode: FlightMode,
    pub autopilot: Autopilot,
    pub roll_deg: f32,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub position: Option<LatLon>,
    pub alt_rel_m: f32,
    pub alt_msl_m: f32,
    pub ground_speed_ms: f32,
    pub climb_ms: f32,
    pub heading_deg: f32,
    pub throttle_pct: u16,
    pub battery_v: f32,
    pub battery_a: f32,
    pub battery_pct: i8,
    pub gps_fix: u8,
    pub satellites: u8,
    pub hdop: f32,
    pub ekf_ok: bool,
    pub home: Option<LatLon>,
    pub distance_home_m: f32,
    pub mission_seq: u16,
    pub mission_total: u16,
    pub link_loss_pct: f32,
    pub rssi: u8,
    pub remote_rssi: u8,
    pub noise: u8,
    pub last_heartbeat_ms: u64,
    pub nearest_obstacle_m: f32,
    pub nearest_obstacle_bearing_deg: f32,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            connected: false,
            system_id: 0,
            armed: false,
            mode: FlightMode::Unknown(0),
            autopilot: Autopilot::ArduCopter,
            roll_deg: 0.0,
            pitch_deg: 0.0,
            yaw_deg: 0.0,
            position: None,
            alt_rel_m: 0.0,
            alt_msl_m: 0.0,
            ground_speed_ms: 0.0,
            climb_ms: 0.0,
            heading_deg: 0.0,
            throttle_pct: 0,
            battery_v: 0.0,
            battery_a: 0.0,
            battery_pct: -1,
            gps_fix: 0,
            satellites: 0,
            hdop: 99.9,
            ekf_ok: false,
            home: None,
            distance_home_m: 0.0,
            mission_seq: 0,
            mission_total: 0,
            link_loss_pct: 0.0,
            rssi: 0,
            remote_rssi: 0,
            noise: 0,
            last_heartbeat_ms: 0,
            nearest_obstacle_m: f32::INFINITY,
            nearest_obstacle_bearing_deg: 0.0,
        }
    }
}

/// Edge-triggered alerts for spoken (TTS) + haptic warnings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Alert {
    LowBattery { pct: i8 },
    CriticalBattery { pct: i8 },
    GpsLost,
    GpsRecovered,
    Failsafe { text: String },
    ReturningHome,
    Landing,
    ObstacleNear { metres: f32, bearing_deg: f32 },
    LinkLost,
    LinkRestored,
    StatusText { severity: u8, text: String },
}

#[derive(Clone, Debug, Default)]
pub struct VehicleState {
    pub snap: Snapshot,
    /// cm per 5° sector, `u16::MAX` = no data.
    pub proximity_cm: Vec<u16>,
    pub thresholds: AlertThresholds,
    prev_fix: u8,
    prev_mode: Option<FlightMode>,
    low_batt_warned: bool,
    crit_batt_warned: bool,
    obstacle_warned: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct AlertThresholds {
    pub low_battery_pct: i8,
    pub critical_battery_pct: i8,
    pub obstacle_warn_m: f32,
}

impl Default for AlertThresholds {
    fn default() -> Self {
        Self { low_battery_pct: 25, critical_battery_pct: 12, obstacle_warn_m: 5.0 }
    }
}

impl VehicleState {
    pub fn new() -> Self {
        Self { proximity_cm: vec![u16::MAX; PROXIMITY_SECTORS], ..Default::default() }
    }

    /// Apply one message. Returns alerts raised by this message (usually none).
    pub fn apply(&mut self, sysid: u8, msg: &MavMessage, now_ms: u64, alerts: &mut Vec<Alert>) {
        let s = &mut self.snap;
        match msg {
            MavMessage::HEARTBEAT(h) => {
                if h.mavtype == MavType::MAV_TYPE_GCS {
                    return;
                }
                s.connected = true;
                s.system_id = sysid;
                s.last_heartbeat_ms = now_ms;
                s.autopilot = match h.autopilot {
                    MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA => Autopilot::ArduCopter,
                    MavAutopilot::MAV_AUTOPILOT_PX4 => Autopilot::Px4,
                    _ => Autopilot::Other,
                };
                s.armed = h.base_mode.contains(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED);
                let mode = FlightMode::from_custom(s.autopilot, h.custom_mode);
                if self.prev_mode != Some(mode) {
                    match mode {
                        FlightMode::Rtl | FlightMode::SmartRtl => alerts.push(Alert::ReturningHome),
                        FlightMode::Land => alerts.push(Alert::Landing),
                        _ => {}
                    }
                    self.prev_mode = Some(mode);
                }
                s.mode = mode;
            }
            MavMessage::ATTITUDE(a) => {
                s.roll_deg = a.roll.to_degrees();
                s.pitch_deg = a.pitch.to_degrees();
                s.yaw_deg = a.yaw.to_degrees();
            }
            MavMessage::GLOBAL_POSITION_INT(p) => {
                let pos = LatLon::from_e7(p.lat, p.lon);
                s.position = Some(pos);
                s.alt_rel_m = p.relative_alt as f32 / 1000.0;
                s.alt_msl_m = p.alt as f32 / 1000.0;
                if p.hdg != u16::MAX {
                    s.heading_deg = p.hdg as f32 / 100.0;
                }
                if let Some(h) = s.home {
                    s.distance_home_m = h.distance_m(&pos) as f32;
                }
            }
            MavMessage::VFR_HUD(v) => {
                s.ground_speed_ms = v.groundspeed;
                s.climb_ms = v.climb;
                s.throttle_pct = v.throttle;
            }
            MavMessage::SYS_STATUS(st) => {
                s.battery_v = st.voltage_battery as f32 / 1000.0;
                s.battery_a = if st.current_battery >= 0 { st.current_battery as f32 / 100.0 } else { 0.0 };
                s.battery_pct = st.battery_remaining;
                self.battery_alerts(alerts);
            }
            MavMessage::GPS_RAW_INT(g) => {
                let fix = g.fix_type as u8;
                s.gps_fix = fix;
                s.satellites = g.satellites_visible;
                s.hdop = if g.eph == u16::MAX { 99.9 } else { g.eph as f32 / 100.0 };
                if self.prev_fix >= 3 && fix < 3 {
                    alerts.push(Alert::GpsLost);
                } else if self.prev_fix < 3 && fix >= 3 && self.prev_fix != 0 {
                    alerts.push(Alert::GpsRecovered);
                }
                self.prev_fix = fix;
            }
            MavMessage::EKF_STATUS_REPORT(e) => {
                let need = EkfStatusFlags::EKF_ATTITUDE | EkfStatusFlags::EKF_VELOCITY_HORIZ | EkfStatusFlags::EKF_POS_HORIZ_ABS;
                s.ekf_ok = e.flags.contains(need)
                    && !e.flags.contains(EkfStatusFlags::EKF_GPS_GLITCHING)
                    && e.compass_variance < 0.8
                    && e.pos_horiz_variance < 0.8;
            }
            MavMessage::HOME_POSITION(h) => s.home = Some(LatLon::from_e7(h.latitude, h.longitude)),
            MavMessage::MISSION_CURRENT(m) => {
                s.mission_seq = m.seq;
                s.mission_total = m.total;
            }
            MavMessage::RADIO_STATUS(r) => {
                s.rssi = r.rssi;
                s.remote_rssi = r.remrssi;
                s.noise = r.noise;
            }
            MavMessage::OBSTACLE_DISTANCE(o) => {
                let inc = if o.increment == 0 { 5 } else { o.increment as usize };
                for (i, d) in o.distances.iter().enumerate() {
                    let sector = (i * inc / 5) % PROXIMITY_SECTORS;
                    self.proximity_cm[sector] = if *d == u16::MAX || *d > o.max_distance { u16::MAX } else { *d };
                }
                self.proximity_alerts(alerts);
            }
            MavMessage::DISTANCE_SENSOR(d) => {
                // Orientation 0..7 are yaw 0..315° in 45° steps (MAV_SENSOR_ROTATION_YAW_*).
                let o = d.orientation as usize;
                if o < 8 {
                    self.proximity_cm[(o * 9) % PROXIMITY_SECTORS] = d.current_distance;
                    self.proximity_alerts(alerts);
                }
            }
            MavMessage::STATUSTEXT(t) => {
                let text = t.text.to_str().unwrap_or("").trim_end_matches('\0').to_string();
                let severity = t.severity as u8;
                if text.to_ascii_lowercase().contains("failsafe") {
                    alerts.push(Alert::Failsafe { text: text.clone() });
                }
                alerts.push(Alert::StatusText { severity, text });
            }
            _ => {}
        }
    }

    fn battery_alerts(&mut self, alerts: &mut Vec<Alert>) {
        let pct = self.snap.battery_pct;
        if pct < 0 {
            return;
        }
        if pct <= self.thresholds.critical_battery_pct && !self.crit_batt_warned {
            self.crit_batt_warned = true;
            alerts.push(Alert::CriticalBattery { pct });
        } else if pct <= self.thresholds.low_battery_pct && !self.low_batt_warned {
            self.low_batt_warned = true;
            alerts.push(Alert::LowBattery { pct });
        }
    }

    fn proximity_alerts(&mut self, alerts: &mut Vec<Alert>) {
        let (idx, cm) = self.proximity_cm.iter().enumerate().min_by_key(|(_, d)| **d).map(|(i, d)| (i, *d)).unwrap_or((0, u16::MAX));
        let m = if cm == u16::MAX { f32::INFINITY } else { cm as f32 / 100.0 };
        self.snap.nearest_obstacle_m = m;
        self.snap.nearest_obstacle_bearing_deg = idx as f32 * 5.0;
        let warn = m < self.thresholds.obstacle_warn_m;
        if warn && !self.obstacle_warned {
            alerts.push(Alert::ObstacleNear { metres: m, bearing_deg: idx as f32 * 5.0 });
        }
        self.obstacle_warned = warn;
    }

    /// Call periodically; detects heartbeat loss (link lost) on the GCS side.
    pub fn check_link(&mut self, now_ms: u64, timeout_ms: u64, alerts: &mut Vec<Alert>) {
        let was = self.snap.connected;
        let alive = now_ms.saturating_sub(self.snap.last_heartbeat_ms) < timeout_ms && self.snap.last_heartbeat_ms > 0;
        if was && !alive {
            alerts.push(Alert::LinkLost);
        } else if !was && alive {
            alerts.push(Alert::LinkRestored);
        }
        self.snap.connected = alive;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_alert_edges_fire_once() {
        let mut v = VehicleState::new();
        let mut alerts = vec![];
        for pct in [50i8, 24, 23, 11, 10] {
            let m = MavMessage::SYS_STATUS(SYS_STATUS_DATA { battery_remaining: pct, voltage_battery: 15000, ..Default::default() });
            v.apply(1, &m, 0, &mut alerts);
        }
        assert_eq!(alerts, vec![Alert::LowBattery { pct: 24 }, Alert::CriticalBattery { pct: 11 }]);
    }

    #[test]
    fn proximity_nearest() {
        let mut v = VehicleState::new();
        let mut d = [u16::MAX; 72];
        d[18] = 300; // 90° (east), 3 m
        let m = MavMessage::OBSTACLE_DISTANCE(OBSTACLE_DISTANCE_DATA {
            distances: d,
            increment: 5,
            max_distance: 4000,
            min_distance: 20,
            ..Default::default()
        });
        let mut alerts = vec![];
        v.apply(1, &m, 0, &mut alerts);
        assert!((v.snap.nearest_obstacle_m - 3.0).abs() < 1e-6);
        assert_eq!(v.snap.nearest_obstacle_bearing_deg, 90.0);
        assert!(matches!(alerts[0], Alert::ObstacleNear { .. }));
    }
}
