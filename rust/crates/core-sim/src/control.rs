//! Cascaded controllers, structured like ArduPilot Copter:
//! position (P) → velocity (PID) → acceleration → lean angles → attitude (P on quaternion
//! error) → body rates (PID) → torques → motor mixer (with yaw-last saturation handling).

use glam::{DQuat, DVec2, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::G;
use crate::airframe::Airframe;
use crate::pid::Pid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Limits {
    pub angle_max_rad: f64,
    pub rate_max_rp: f64,
    pub rate_max_y: f64,
    pub accel_max_xy: f64,
    pub speed_up: f64,
    pub speed_down: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            angle_max_rad: 30f64.to_radians(),
            rate_max_rp: 220f64.to_radians(),
            rate_max_y: 90f64.to_radians(),
            accel_max_xy: 5.0,
            speed_up: 2.5,
            speed_down: 1.5,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Controller {
    pub lim: Limits,
    pub ang_p: DVec3,
    pub rate: [Pid; 3],
    pub pos_xy_p: f64,
    pub vel_xy: [Pid; 2],
    pub pos_z_p: f64,
    pub vel_z: Pid,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            lim: Limits::default(),
            ang_p: DVec3::new(4.5, 4.5, 4.5),
            rate: [Pid::new(18.0, 6.0, 0.0, 6.0), Pid::new(18.0, 6.0, 0.0, 6.0), Pid::new(8.0, 1.0, 0.0, 2.0)],
            pos_xy_p: 1.0,
            vel_xy: [Pid::new(2.0, 1.0, 0.0, 5.0), Pid::new(2.0, 1.0, 0.0, 5.0)],
            pos_z_p: 1.0,
            vel_z: Pid::new(4.0, 2.0, 0.0, 6.0),
        }
    }
}

impl Controller {
    pub fn reset(&mut self) {
        for p in self.rate.iter_mut().chain(self.vel_xy.iter_mut()) {
            p.reset();
        }
        self.vel_z.reset();
    }

    /// Desired body rates from attitude error (body frame), plus yaw-rate feed-forward.
    pub fn attitude(&self, q: DQuat, q_des: DQuat, yaw_rate_ff: f64) -> DVec3 {
        let mut e = q.conjugate() * q_des;
        if e.w < 0.0 {
            e = -e;
        }
        let err = DVec3::new(e.x, e.y, e.z) * 2.0;
        let mut r = err * self.ang_p;
        r.z += yaw_rate_ff;
        DVec3::new(
            r.x.clamp(-self.lim.rate_max_rp, self.lim.rate_max_rp),
            r.y.clamp(-self.lim.rate_max_rp, self.lim.rate_max_rp),
            r.z.clamp(-self.lim.rate_max_y * 2.0, self.lim.rate_max_y * 2.0),
        )
    }

    /// Body torques from rate error (angular-acceleration PID × inertia).
    pub fn rates(&mut self, des: DVec3, meas: DVec3, inertia: DVec3, dt: f64, integrate: bool) -> DVec3 {
        DVec3::new(
            self.rate[0].update(des.x, meas.x, dt, integrate),
            self.rate[1].update(des.y, meas.y, dt, integrate),
            self.rate[2].update(des.z, meas.z, dt, integrate),
        ) * inertia
    }

    pub fn pos_to_vel_xy(&self, target: DVec2, pos: DVec2, max_speed: f64) -> DVec2 {
        let v = (target - pos) * self.pos_xy_p;
        // sqrt controller near the target would be nicer; a capped P is enough at these gains.
        if v.length() > max_speed { v.normalize() * max_speed } else { v }
    }

    pub fn vel_to_accel_xy(&mut self, des: DVec2, meas: DVec2, dt: f64, integrate: bool) -> DVec2 {
        let a = DVec2::new(self.vel_xy[0].update(des.x, meas.x, dt, integrate), self.vel_xy[1].update(des.y, meas.y, dt, integrate));
        if a.length() > self.lim.accel_max_xy { a.normalize() * self.lim.accel_max_xy } else { a }
    }

    /// NE acceleration → (roll, pitch) for the current yaw.
    pub fn accel_to_lean(&self, a: DVec2, yaw: f64) -> (f64, f64) {
        let (s, c) = yaw.sin_cos();
        let fwd = a.x * c + a.y * s;
        let right = -a.x * s + a.y * c;
        let pitch = (-fwd / G).atan();
        let roll = (right * pitch.cos() / G).atan();
        let m = self.lim.angle_max_rad;
        // Limit total lean, keeping direction.
        let total = (roll * roll + pitch * pitch).sqrt();
        if total > m { (roll * m / total, pitch * m / total) } else { (roll, pitch) }
    }

    pub fn alt_to_climb(&self, target_up: f64, up: f64) -> f64 {
        ((target_up - up) * self.pos_z_p).clamp(-self.lim.speed_down, self.lim.speed_up)
    }

    /// Climb rate (up +) → total thrust (N) for current lean.
    #[allow(clippy::too_many_arguments)]
    pub fn climb_to_thrust(&mut self, climb_des: f64, climb: f64, roll: f64, pitch: f64, mass: f64, dt: f64, integrate: bool) -> f64 {
        let a_up = self.vel_z.update(climb_des, climb, dt, integrate);
        let tilt = (roll.cos() * pitch.cos()).max(0.5);
        mass * (G + a_up) / tilt
    }

    pub fn q_from(roll: f64, pitch: f64, yaw: f64) -> DQuat {
        DQuat::from_euler(EulerRot::ZYX, yaw, pitch, roll)
    }
}

/// Mixer for quad-X: total thrust (N) + body torques → normalised motor speed commands.
/// Roll/pitch have priority over yaw when saturating, like AP_MotorsMatrix.
#[allow(clippy::needless_range_loop)] // four motors indexed in parallel arrays
pub fn mix(frame: &Airframe, thrust_n: f64, torque: DVec3, tmax_per_motor: f64, idle: f64) -> [f64; 4] {
    let m = frame.motors();
    let d = frame.arm_m / std::f64::consts::SQRT_2;
    let base = thrust_n / 4.0;
    let rp = |i: usize| -torque.x * m[i].1.signum() / (4.0 * d) + torque.y * m[i].0.signum() / (4.0 * d);
    let yw = |i: usize| torque.z * m[i].2 / (4.0 * frame.yaw_torque_per_n);
    let mut yaw_scale = 1.0;
    for _ in 0..4 {
        let t: Vec<f64> = (0..4).map(|i| base + rp(i) + yw(i) * yaw_scale).collect();
        let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        if lo >= 0.0 && hi <= tmax_per_motor {
            break;
        }
        yaw_scale *= 0.5;
    }
    let idle_t = tmax_per_motor * idle * idle;
    let mut out = [0.0; 4];
    for i in 0..4 {
        let t = (base + rp(i) + yw(i) * yaw_scale).clamp(idle_t, tmax_per_motor);
        out[i] = (t / tmax_per_motor).sqrt();
    }
    out
}
