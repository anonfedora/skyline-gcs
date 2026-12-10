//! Simulated flight controller with ArduPilot Copter semantics:
//! modes Stabilize / AltHold / Loiter / PosHold / Guided / Auto / RTL / Land,
//! arming checks, and failsafes (GCS link loss, RC/manual-control loss, low/critical battery,
//! geofence, EKF/GPS loss) driven by the same parameters a real ArduPilot uses.

use glam::{DVec2, DVec3};

use core_proto::dialect::{MavCmd, MavFrame, MavSeverity};
use core_proto::fence::Geofence;
use core_proto::mission::MissionItem;
use core_proto::modes::FlightMode;

use crate::control::{Controller, mix};
use crate::estimator::Estimate;
use crate::params::Params;
use crate::physics::Physics;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failsafe {
    Gcs,
    Radio,
    BatteryLow,
    BatteryCritical,
    Fence,
    Ekf,
}

#[derive(Clone, Debug, Default)]
struct AutoExec {
    idx: usize,
    hold_until: Option<f64>,
    orbit_angle: Option<f64>,
    orbit_travel: f64,
    started: bool,
    land_xy: Option<DVec2>,
}

#[derive(Clone, Debug, PartialEq)]
enum RtlPhase {
    Climb,
    Return,
    Descend,
}

pub struct FlightController {
    pub mode: FlightMode,
    pub armed: bool,
    pub ctrl: Controller,
    pub failsafe: Option<Failsafe>,
    pub landed: bool,
    pub status: Vec<(MavSeverity, String)>,
    pub reached: Vec<u16>,
    pub mission_current: u16,
    pub photos: u32,
    pub fence: Geofence,
    /// Normalised sticks: roll, pitch (fwd +), throttle 0..1, yaw. Updated by MANUAL_CONTROL.
    pub sticks: (f64, f64, f64, f64),
    pub last_manual_s: Option<f64>,
    pub last_gcs_s: Option<f64>,
    pub speed_ms: f64,
    target_xy: DVec2,
    target_up: f64,
    target_yaw: f64,
    guided: Option<DVec3>,
    auto: AutoExec,
    rtl: RtlPhase,
    landed_timer: f64,
    batt_filt_v: Option<f64>,
    cam_trigger_m: f64,
    cam_travel: f64,
    last_xy: DVec2,
}

impl Default for FlightController {
    fn default() -> Self {
        Self {
            mode: FlightMode::Stabilize,
            armed: false,
            ctrl: Controller::default(),
            failsafe: None,
            landed: true,
            status: vec![],
            reached: vec![],
            mission_current: 0,
            photos: 0,
            fence: Geofence::default(),
            sticks: (0.0, 0.0, 0.0, 0.0),
            last_manual_s: None,
            last_gcs_s: None,
            speed_ms: 10.0,
            target_xy: DVec2::ZERO,
            target_up: 0.0,
            target_yaw: 0.0,
            guided: None,
            auto: AutoExec::default(),
            rtl: RtlPhase::Climb,
            landed_timer: 0.0,
            batt_filt_v: None,
            cam_trigger_m: 0.0,
            cam_travel: 0.0,
            last_xy: DVec2::ZERO,
        }
    }
}

fn manual_mode(m: FlightMode) -> bool {
    matches!(m, FlightMode::Stabilize | FlightMode::AltHold | FlightMode::Loiter | FlightMode::PosHold | FlightMode::Acro)
}

impl FlightController {
    fn say(&mut self, sev: MavSeverity, s: impl Into<String>) {
        self.status.push((sev, s.into()));
    }

    pub fn arm(&mut self, est: &Estimate, phys: &Physics, params: &Params, force: bool) -> Result<(), String> {
        if self.armed {
            return Ok(());
        }
        if !force {
            if phys.crashed.is_some() {
                return Err("PreArm: vehicle crashed, reset simulator".into());
            }
            if !matches!(
                self.mode,
                FlightMode::Stabilize | FlightMode::AltHold | FlightMode::Loiter | FlightMode::PosHold | FlightMode::Guided
            ) {
                return Err(format!("Arm: mode {} not armable", self.mode.label()));
            }
            if self.mode.needs_position() && !est.gps_ok {
                return Err("PreArm: need 3D fix".into());
            }
            if phys.battery.voltage < params.get("BATT_LOW_VOLT") as f64 {
                return Err("PreArm: battery below failsafe voltage".into());
            }
            if self.sticks.2 > 0.2 && self.mode == FlightMode::Stabilize && self.last_manual_s.is_some() {
                return Err("Arm: throttle too high".into());
            }
        }
        self.armed = true;
        self.landed = true;
        self.failsafe = None;
        self.target_xy = DVec2::new(est.pos.x, est.pos.y);
        self.target_up = -est.pos.z;
        self.target_yaw = est.yaw;
        self.ctrl.reset();
        self.say(MavSeverity::MAV_SEVERITY_INFO, "Arming motors");
        Ok(())
    }

    pub fn disarm(&mut self, reason: &str) {
        if self.armed {
            self.armed = false;
            self.guided = None;
            self.say(MavSeverity::MAV_SEVERITY_INFO, format!("Disarming motors ({reason})"));
        }
    }

    pub fn set_mode(&mut self, m: FlightMode, est: &Estimate) -> Result<(), String> {
        if m.needs_position() && !est.gps_ok {
            return Err(format!("Mode change to {} failed: requires position", m.label()));
        }
        if matches!(m, FlightMode::Unknown(_) | FlightMode::Circle | FlightMode::Brake | FlightMode::SmartRtl) {
            return Err("mode not supported by simulator".into());
        }
        if m != self.mode {
            self.mode = m;
            self.target_xy = DVec2::new(est.pos.x, est.pos.y);
            self.target_up = -est.pos.z;
            self.target_yaw = est.yaw;
            if m == FlightMode::Rtl {
                self.rtl = RtlPhase::Climb;
            }
            if m == FlightMode::Auto {
                self.auto = AutoExec::default();
            }
        }
        Ok(())
    }

    pub fn takeoff(&mut self, alt_m: f64, est: &Estimate) -> Result<(), String> {
        if !self.armed {
            return Err("Takeoff: not armed".into());
        }
        if self.mode != FlightMode::Guided {
            return Err("Takeoff: switch to GUIDED".into());
        }
        self.guided = Some(DVec3::new(est.pos.x, est.pos.y, -alt_m));
        self.landed = false;
        Ok(())
    }

    pub fn fly_to(&mut self, ned: DVec3) {
        self.guided = Some(ned);
    }

    pub fn mission_start(&mut self) {
        self.auto = AutoExec { idx: 1, started: true, ..Default::default() };
    }

    fn trigger_failsafe(&mut self, fs: Failsafe, action: FlightMode, est: &Estimate) {
        if self.failsafe == Some(fs) {
            return;
        }
        self.failsafe = Some(fs);
        if self.landed {
            self.disarm("failsafe on ground");
            return;
        }
        let act = if action.needs_position() && !est.gps_ok { FlightMode::Land } else { action };
        if self.mode == FlightMode::Land && act == FlightMode::Rtl {
            return; // already landing; don't climb back up
        }
        let _ = self.set_mode(act, est);
        self.say(MavSeverity::MAV_SEVERITY_CRITICAL, format!("Failsafe {fs:?}: {}", act.label()));
    }

    fn check_failsafes(&mut self, now: f64, est: &Estimate, phys: &Physics, p: &Params) {
        if !self.armed {
            return;
        }
        if p.get("FS_GCS_ENABLE") >= 1.0
            && let Some(t) = self.last_gcs_s
            && now - t > p.get("FS_GCS_TIMEOUT").max(1.0) as f64
        {
            self.trigger_failsafe(Failsafe::Gcs, FlightMode::Rtl, est);
        }
        if p.get("FS_THR_ENABLE") >= 1.0
            && manual_mode(self.mode)
            && let Some(t) = self.last_manual_s
            && now - t > 3.0
        {
            self.trigger_failsafe(Failsafe::Radio, FlightMode::Rtl, est);
        }
        let v = phys.battery.voltage;
        let f = self.batt_filt_v.get_or_insert(v);
        *f += (v - *f) * (crate::DT / 5.0); // ~5 s filter like BATT_LOW_TIMER
        let fv = *f;
        if fv < p.get("BATT_CRT_VOLT") as f64 && p.get("BATT_FS_CRT_ACT") >= 1.0 {
            self.trigger_failsafe(Failsafe::BatteryCritical, FlightMode::Land, est);
        } else if fv < p.get("BATT_LOW_VOLT") as f64 && p.get("BATT_FS_LOW_ACT") >= 1.0 && self.failsafe != Some(Failsafe::BatteryCritical)
        {
            let act = if p.get("BATT_FS_LOW_ACT") == 1.0 { FlightMode::Land } else { FlightMode::Rtl };
            self.trigger_failsafe(Failsafe::BatteryLow, act, est);
        }
        if p.get("FENCE_ENABLE") >= 1.0 && !matches!(self.mode, FlightMode::Rtl | FlightMode::Land) {
            let up = -est.pos.z;
            let dist = DVec2::new(est.pos.x, est.pos.y).length();
            let breach = up > p.get("FENCE_ALT_MAX") as f64 || dist > p.get("FENCE_RADIUS") as f64;
            if breach {
                let act = if p.get("FENCE_ACTION") == 2.0 { FlightMode::Land } else { FlightMode::Rtl };
                self.trigger_failsafe(Failsafe::Fence, act, est);
            }
        }
        if !est.gps_ok && self.mode.needs_position() {
            self.trigger_failsafe(Failsafe::Ekf, FlightMode::Land, est);
        }
    }

    /// Polygon/circle fence from uploaded items (checked by the vehicle with its world frame).
    pub fn fence_breached(&mut self, est: &Estimate, world: &World, p: &Params) {
        if !self.armed
            || p.get("FENCE_ENABLE") < 1.0
            || self.fence.zones.is_empty()
            || matches!(self.mode, FlightMode::Rtl | FlightMode::Land)
        {
            return;
        }
        let ll = world.frame().to_latlon(est.pos.x, est.pos.y);
        if self.fence.check(&ll, -est.pos.z as f32).is_err() {
            let act = if p.get("FENCE_ACTION") == 2.0 { FlightMode::Land } else { FlightMode::Rtl };
            self.trigger_failsafe(Failsafe::Fence, act, est);
        }
    }

    fn item_target(&self, it: &MissionItem, world: &World) -> Option<DVec3> {
        let p = it.position()?;
        let (n, e) = world.frame().to_ne(&p);
        let up = match it.frame {
            MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT => world.ground(n, e) + it.z as f64,
            MavFrame::MAV_FRAME_GLOBAL => it.z as f64 - world.home_msl_m,
            _ => it.z as f64,
        };
        Some(DVec3::new(n, e, -up))
    }

    /// Returns (target NED position or None for climb-only, max horizontal speed).
    fn run_auto(&mut self, now: f64, est: &Estimate, mission: &[MissionItem], world: &World, p: &Params) -> Option<DVec3> {
        if !self.auto.started {
            if self.armed {
                self.mission_start();
            } else {
                return None;
            }
        }
        loop {
            let Some(it) = mission.get(self.auto.idx) else {
                // Mission finished without RTL/LAND: hold position (Loiter-like).
                return Some(DVec3::new(self.target_xy.x, self.target_xy.y, -self.target_up));
            };
            self.mission_current = self.auto.idx as u16;
            let here = est.pos;
            let wp_radius = (p.get("WPNAV_RADIUS") as f64 / 100.0).max(0.5);
            match it.command {
                MavCmd::MAV_CMD_NAV_TAKEOFF => {
                    self.landed = false;
                    let t = DVec3::new(self.target_xy.x, self.target_xy.y, -(it.z as f64));
                    if (-here.z - it.z as f64).abs() < 1.0 {
                        self.advance_item();
                        continue;
                    }
                    return Some(t);
                }
                MavCmd::MAV_CMD_NAV_WAYPOINT | MavCmd::MAV_CMD_NAV_SPLINE_WAYPOINT | MavCmd::MAV_CMD_NAV_LOITER_TIME => {
                    let Some(t) = self.item_target(it, world) else {
                        self.advance_item();
                        continue;
                    };
                    let close = DVec2::new(t.x - here.x, t.y - here.y).length() < wp_radius && (t.z - here.z).abs() < 1.5;
                    if close {
                        let hold = it.params[0] as f64;
                        let until = *self.auto.hold_until.get_or_insert(now + hold);
                        if now >= until {
                            self.advance_item();
                            continue;
                        }
                    }
                    return Some(t);
                }
                MavCmd::MAV_CMD_NAV_LOITER_TURNS => {
                    let Some(c) = self.item_target(it, world) else {
                        self.advance_item();
                        continue;
                    };
                    let r = (it.params[2] as f64).abs().max(5.0);
                    let turns = it.params[0] as f64;
                    let ang = match self.auto.orbit_angle {
                        Some(a) => a,
                        None => {
                            let d = DVec2::new(c.x - here.x, c.y - here.y).length();
                            if d > r + wp_radius * 2.0 {
                                return Some(c - DVec3::new(r, 0.0, 0.0)); // approach the circle
                            }
                            let a = (here.y - c.y).atan2(here.x - c.x);
                            self.auto.orbit_angle = Some(a);
                            a
                        }
                    };
                    let w = (self.speed_ms.min(5.0)) / r * crate::DT;
                    self.auto.orbit_angle = Some(ang + w);
                    self.auto.orbit_travel += w;
                    if self.auto.orbit_travel >= turns * std::f64::consts::TAU {
                        self.advance_item();
                        continue;
                    }
                    return Some(DVec3::new(c.x + r * ang.cos(), c.y + r * ang.sin(), c.z));
                }
                MavCmd::MAV_CMD_DO_CHANGE_SPEED => {
                    if it.params[1] > 0.0 {
                        self.speed_ms = it.params[1] as f64;
                    }
                    self.advance_item_silent();
                }
                MavCmd::MAV_CMD_DO_SET_CAM_TRIGG_DIST => {
                    self.cam_trigger_m = it.params[0] as f64;
                    self.cam_travel = 0.0;
                    self.advance_item_silent();
                }
                MavCmd::MAV_CMD_IMAGE_START_CAPTURE => {
                    self.photos += 1;
                    self.advance_item_silent();
                }
                MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH => {
                    let _ = self.set_mode(FlightMode::Rtl, est);
                    return None;
                }
                MavCmd::MAV_CMD_NAV_LAND => {
                    if let Some(t) = self.item_target(it, world) {
                        self.auto.land_xy.get_or_insert(DVec2::new(t.x, t.y));
                    }
                    let _ = self.set_mode(FlightMode::Land, est);
                    if let Some(xy) = self.auto.land_xy {
                        self.target_xy = xy;
                    }
                    return None;
                }
                _ => self.advance_item_silent(),
            }
        }
    }

    fn advance_item(&mut self) {
        self.reached.push(self.auto.idx as u16);
        self.advance_item_silent();
    }

    fn advance_item_silent(&mut self) {
        self.auto.idx += 1;
        self.auto.hold_until = None;
        self.auto.orbit_angle = None;
        self.auto.orbit_travel = 0.0;
    }

    /// One control step. Returns normalised motor commands.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        now: f64,
        dt: f64,
        est: &Estimate,
        phys: &Physics,
        params: &Params,
        mission: &[MissionItem],
        world: &World,
    ) -> [f64; 4] {
        self.check_failsafes(now, est, phys, params);
        self.fence_breached(est, world, params);
        if phys.crashed.is_some() && self.armed {
            self.disarm("crash");
            self.say(MavSeverity::MAV_SEVERITY_EMERGENCY, format!("Crash: {:?}", phys.crashed));
        }
        let tmax = phys.max_thrust_now();
        if !self.armed {
            self.ctrl.reset();
            return [0.0; 4];
        }
        let frame = &phys.frame;
        let mass = frame.mass_kg;
        let (roll, pitch, _yaw) = phys.euler();
        let up = -est.pos.z;
        let climb = -est.vel.z;
        let pos_xy = DVec2::new(est.pos.x, est.pos.y);
        let vel_xy = DVec2::new(est.vel.x, est.vel.y);
        let (sr, sp, st, sy) = self.sticks;
        let lim = self.ctrl.lim.clone();
        let speed_xy = (params.get("WPNAV_SPEED") as f64 / 100.0).min(self.speed_ms).max(1.0);

        // Camera distance trigger bookkeeping.
        if self.cam_trigger_m > 0.0 {
            self.cam_travel += (pos_xy - self.last_xy).length();
            if self.cam_travel >= self.cam_trigger_m {
                self.cam_travel -= self.cam_trigger_m;
                self.photos += 1;
            }
        }
        self.last_xy = pos_xy;

        // ---- Mode → (roll, pitch, yaw-rate ff, thrust) ----
        let mut yaw_rate_ff = 0.0;
        let mut want_climb: Option<f64> = None;
        let mut lean: Option<(f64, f64)> = None;
        let mut direct_thrust: Option<f64> = None;
        let mut pos_target: Option<DVec3> = None;
        let mut land_descent = false;

        match self.mode {
            FlightMode::Stabilize | FlightMode::Acro => {
                lean = Some((sr * lim.angle_max_rad, -sp * lim.angle_max_rad));
                yaw_rate_ff = sy * lim.rate_max_y;
                let hover = frame.weight_n();
                let t = if st < 0.5 { hover * st / 0.5 } else { hover + (tmax * 4.0 * 0.95 - hover) * (st - 0.5) / 0.5 };
                direct_thrust = Some(t);
                if st > 0.1 {
                    self.landed = false;
                }
            }
            FlightMode::AltHold => {
                lean = Some((sr * lim.angle_max_rad, -sp * lim.angle_max_rad));
                yaw_rate_ff = sy * lim.rate_max_y;
                want_climb = Some(self.climb_hold(st, up, dt, &lim));
            }
            FlightMode::Loiter | FlightMode::PosHold => {
                yaw_rate_ff = sy * lim.rate_max_y;
                let (s, c) = est.yaw.sin_cos();
                let (fwd, right) = (sp * 5.0, sr * 5.0);
                let v_des = DVec2::new(fwd * c - right * s, fwd * s + right * c);
                if v_des.length() > 0.2 {
                    self.target_xy = pos_xy + v_des / self.ctrl.pos_xy_p;
                }
                want_climb = Some(self.climb_hold(st, up, dt, &lim));
                pos_target = Some(DVec3::new(self.target_xy.x, self.target_xy.y, f64::NAN));
            }
            FlightMode::Guided => {
                if let Some(g) = self.guided {
                    self.landed = false;
                    pos_target = Some(g);
                } else {
                    pos_target = Some(DVec3::new(self.target_xy.x, self.target_xy.y, -self.target_up));
                }
            }
            FlightMode::Auto => {
                if let Some(t) = self.run_auto(now, est, mission, world, params) {
                    pos_target = Some(t);
                }
            }
            FlightMode::Rtl => {
                let rtl_alt = (params.get("RTL_ALT") as f64 / 100.0).max(up.min(120.0));
                let home = DVec2::ZERO;
                match self.rtl {
                    RtlPhase::Climb => {
                        pos_target = Some(DVec3::new(self.target_xy.x, self.target_xy.y, -rtl_alt));
                        if up >= rtl_alt - 1.0 {
                            self.rtl = RtlPhase::Return;
                        }
                    }
                    RtlPhase::Return => {
                        pos_target = Some(DVec3::new(home.x, home.y, -rtl_alt));
                        if (pos_xy - home).length() < 2.0 {
                            self.rtl = RtlPhase::Descend;
                            self.target_xy = home;
                        }
                    }
                    RtlPhase::Descend => land_descent = true,
                }
            }
            FlightMode::Land => land_descent = true,
            _ => {}
        }
        if self.mode == FlightMode::Auto && pos_target.is_none() && !matches!(self.mode, FlightMode::Rtl | FlightMode::Land) {
            pos_target = Some(DVec3::new(self.target_xy.x, self.target_xy.y, -self.target_up));
        }

        if land_descent {
            let ground_up = world.ground(est.pos.x, est.pos.y);
            let agl = up - ground_up;
            let v = if agl > 10.0 { params.get("LAND_SPEED_HIGH") as f64 / 100.0 } else { params.get("LAND_SPEED") as f64 / 100.0 };
            want_climb = Some(-v.max(0.3));
            pos_target = if est.gps_ok { Some(DVec3::new(self.target_xy.x, self.target_xy.y, f64::NAN)) } else { None };
            if !est.gps_ok {
                lean = Some((sr * lim.angle_max_rad * 0.5, -sp * lim.angle_max_rad * 0.5)); // pilot can nudge
            }
        }

        if let Some(t) = pos_target {
            let v_des = self.ctrl.pos_to_vel_xy(DVec2::new(t.x, t.y), pos_xy, speed_xy);
            let a = self.ctrl.vel_to_accel_xy(v_des, vel_xy, dt, !self.landed);
            lean = Some(self.ctrl.accel_to_lean(a, est.yaw));
            if !t.z.is_nan() && want_climb.is_none() {
                want_climb = Some(self.ctrl.alt_to_climb(-t.z, up));
            }
            self.target_xy = if matches!(self.mode, FlightMode::Loiter | FlightMode::PosHold) || land_descent {
                self.target_xy
            } else {
                DVec2::new(t.x, t.y)
            };
            if !t.z.is_nan() {
                self.target_up = -t.z;
            }
            // Point the nose along the track when moving fast in Auto/RTL/Guided.
            if matches!(self.mode, FlightMode::Auto | FlightMode::Rtl | FlightMode::Guided)
                && (DVec2::new(t.x, t.y) - pos_xy).length() > 10.0
            {
                self.target_yaw = v_des.y.atan2(v_des.x);
            }
        }

        // ---- Land detector ----
        let low_demand = direct_thrust.map(|t| t < frame.weight_n() * 0.5).unwrap_or(false) || want_climb.is_some_and(|c| c < 0.0);
        if phys.on_ground && low_demand && climb.abs() < 0.3 {
            self.landed_timer += dt;
            if self.landed_timer > 1.0 && !self.landed {
                self.landed = true;
                self.say(MavSeverity::MAV_SEVERITY_INFO, "Landed");
            }
        } else {
            self.landed_timer = 0.0;
        }
        if want_climb.is_some_and(|c| c > 0.2) {
            self.landed = false;
        }
        if self.landed && (land_descent || (self.mode == FlightMode::Auto && self.auto.idx >= mission.len())) {
            self.disarm("landed");
            return [0.0; 4];
        }

        // ---- Thrust ----
        let (r_des, p_des) = lean.unwrap_or((0.0, 0.0));
        let thrust = match (direct_thrust, want_climb) {
            (Some(t), _) => t,
            (None, Some(c)) => {
                let integrate = !self.landed;
                if self.landed && c <= 0.0 { 0.0 } else { self.ctrl.climb_to_thrust(c, climb, roll, pitch, mass, dt, integrate) }
            }
            (None, None) => frame.weight_n(),
        };
        let thrust = thrust.clamp(0.0, tmax * 4.0 * 0.95);

        // ---- Attitude + rate loops ----
        if yaw_rate_ff != 0.0 {
            self.target_yaw = est.yaw; // pilot is yawing: track current heading
        }
        let yaw_hold = if yaw_rate_ff == 0.0 { self.target_yaw } else { est.yaw };
        let q_des = Controller::q_from(r_des, p_des, yaw_hold);
        let on_ground_idle = self.landed && thrust < frame.weight_n() * 0.3;
        let rate_des = if on_ground_idle { DVec3::ZERO } else { self.ctrl.attitude(phys.s.att, q_des, yaw_rate_ff) };
        let torque = self.ctrl.rates(rate_des, phys.s.rates, frame.inertia, dt, !on_ground_idle);
        if on_ground_idle {
            self.ctrl.reset();
        }
        let idle = params.get("MOT_SPIN_ARM") as f64;
        mix(frame, thrust, if on_ground_idle { DVec3::ZERO } else { torque }, tmax, idle)
    }

    /// Pilot climb-rate input with altitude hold when the stick is centred (like AltHold).
    fn climb_hold(&mut self, st: f64, up: f64, dt: f64, lim: &crate::control::Limits) -> f64 {
        let c = self.stick_climb(st, lim);
        if self.landed && c <= 0.0 {
            self.target_up = up;
            return c;
        }
        self.target_up += c * dt;
        // Don't let the target run away from the vehicle (e.g. thrust-limited climb).
        self.target_up = self.target_up.clamp(up - 3.0, up + 3.0);
        (c + self.ctrl.alt_to_climb(self.target_up, up)).clamp(-lim.speed_down, lim.speed_up)
    }

    fn stick_climb(&self, st: f64, lim: &crate::control::Limits) -> f64 {
        let c = st - 0.5;
        if c.abs() < 0.1 {
            0.0
        } else if c > 0.0 {
            (c - 0.1) / 0.4 * lim.speed_up
        } else {
            (c + 0.1) / 0.4 * lim.speed_down
        }
    }
}
