//! 6-DOF rigid-body multirotor at a fixed 400 Hz step.
//!
//! * World frame NED, body frame FRD (ArduPilot conventions).
//! * Quadratic thrust `T = T_max(V) · w²` with first-order motor lag; `T_max` scales with
//!   battery voltage squared (motor speed ∝ voltage).
//! * Rotor reaction yaw torque, translational drag against the *air* (wind), rotational damping.
//! * Ground effect (Cheeseman–Bennett), ground contact, crash detection (hard landing, flip,
//!   obstacle/terrain strike).
//! * Momentum-theory power model drives the battery.

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::G;
use crate::airframe::Airframe;
use crate::battery::Battery;
use crate::world::World;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct BodyState {
    pub pos: DVec3,
    pub vel: DVec3,
    pub att: DQuat,
    pub rates: DVec3,
    pub accel: DVec3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CrashReason {
    HardLanding { vz_ms: f64 },
    Flipped,
    Obstacle(String),
}

pub struct Physics {
    pub frame: Airframe,
    pub s: BodyState,
    /// Normalised motor speeds 0..1.
    pub w: [f64; 4],
    pub thrust: [f64; 4],
    pub on_ground: bool,
    pub crashed: Option<CrashReason>,
    pub battery: Battery,
    pub time_s: f64,
}

const AIR_DENSITY: f64 = 1.225;

impl Physics {
    pub fn new(frame: Airframe) -> Self {
        Self {
            frame,
            s: BodyState { att: DQuat::IDENTITY, ..Default::default() },
            w: [0.0; 4],
            thrust: [0.0; 4],
            on_ground: true,
            crashed: None,
            battery: Battery::default(),
            time_s: 0.0,
        }
    }

    /// Max thrust per motor right now (voltage-dependent).
    pub fn max_thrust_now(&self) -> f64 {
        self.frame.max_thrust_n * (self.battery.voltage / self.battery.full_voltage()).powi(2)
    }

    pub fn height_agl(&self, world: &World) -> f64 {
        -self.s.pos.z - world.ground(self.s.pos.x, self.s.pos.y)
    }

    /// One fixed step. `cmd` are target normalised motor speeds (0..1).
    #[allow(clippy::needless_range_loop)]
    pub fn step(&mut self, cmd: [f64; 4], wind: DVec3, world: &World, dt: f64) {
        self.time_s += dt;
        if self.crashed.is_some() {
            self.w = [0.0; 4];
            self.thrust = [0.0; 4];
            self.battery.step(0.0, dt);
            return;
        }
        let f = &self.frame;
        let alpha = (dt / f.motor_tau_s).min(1.0);
        let tmax = self.max_thrust_now();
        let mut power = 0.0;
        let disk = std::f64::consts::PI * f.rotor_radius_m * f.rotor_radius_m;
        for i in 0..4 {
            self.w[i] += (cmd[i].clamp(0.0, 1.0) - self.w[i]) * alpha;
            self.thrust[i] = tmax * self.w[i] * self.w[i];
            power += self.thrust[i].powf(1.5) / (2.0 * AIR_DENSITY * disk).sqrt() / f.figure_of_merit;
        }
        self.battery.step(power / f.efficiency + 3.0 /* avionics */, dt);

        // Ground effect on total thrust.
        let h = self.height_agl(world).max(f.rotor_radius_m * 1.5);
        let ge = (1.0 / (1.0 - (f.rotor_radius_m / (4.0 * h)).powi(2))).min(1.25);
        let total: f64 = self.thrust.iter().sum::<f64>() * ge;

        // Forces (world NED).
        let thrust_w = self.s.att * DVec3::new(0.0, 0.0, -total);
        let v_air = self.s.vel - wind;
        let drag = -f.drag_lin * v_air - f.drag_quad * v_air.length() * v_air;
        let mut force = thrust_w + drag + DVec3::new(0.0, 0.0, f.mass_kg * G);

        // Torques (body FRD).
        let mut tau = DVec3::ZERO;
        for (i, (x, y, spin)) in f.motors().iter().enumerate() {
            let t = self.thrust[i] * ge;
            tau += DVec3::new(-y * t, x * t, spin * f.yaw_torque_per_n * t);
        }
        tau -= f.rot_damping * self.s.rates;

        // Ground: normal force + friction while resting.
        let ground_z = -world.ground(self.s.pos.x, self.s.pos.y);
        let touching = self.s.pos.z >= ground_z - 1e-3;
        if touching && force.z > 0.0 {
            force.z = 0.0;
            force.x -= self.s.vel.x * f.mass_kg * 20.0;
            force.y -= self.s.vel.y * f.mass_kg * 20.0;
        }

        let acc = force / f.mass_kg;
        let i = f.inertia;
        let w = self.s.rates;
        let wdot = (tau - w.cross(i * w)) / i;

        self.s.accel = acc;
        self.s.vel += acc * dt;
        self.s.pos += self.s.vel * dt;
        self.s.rates += wdot * dt;
        let dq = DQuat::from_scaled_axis(self.s.rates * dt);
        self.s.att = (self.s.att * dq).normalize();

        // Contact resolution + crash detection.
        if self.s.pos.z >= ground_z {
            let vz = self.s.vel.z;
            let up = self.s.att * DVec3::NEG_Z;
            let tilt = up.dot(DVec3::NEG_Z).clamp(-1.0, 1.0).acos().to_degrees();
            if vz > 3.0 {
                self.crashed = Some(CrashReason::HardLanding { vz_ms: vz });
            } else if tilt > 60.0 {
                self.crashed = Some(CrashReason::Flipped);
            }
            self.s.pos.z = ground_z;
            if self.s.vel.z > 0.0 {
                self.s.vel.z = 0.0;
            }
            if total < f.weight_n() {
                // Settle flat: kill roll/pitch, keep yaw.
                let (yaw, _, _) = self.s.att.to_euler(glam::EulerRot::ZYX);
                self.s.att = DQuat::from_euler(glam::EulerRot::ZYX, yaw, 0.0, 0.0);
                self.s.rates = DVec3::new(0.0, 0.0, self.s.rates.z * 0.9);
                self.s.vel.x *= 0.9;
                self.s.vel.y *= 0.9;
            }
            self.on_ground = true;
        } else {
            self.on_ground = false;
        }
        if let Some(o) = world.collision(self.s.pos, self.frame.arm_m) {
            self.crashed = Some(CrashReason::Obstacle(format!("{:?}", o.kind)));
        }
    }

    pub fn euler(&self) -> (f64, f64, f64) {
        let (yaw, pitch, roll) = self.s.att.to_euler(glam::EulerRot::ZYX);
        (roll, pitch, yaw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_equilibrium_open_loop() {
        // Command the exact hover speed: vehicle must stay (nearly) still once off the ground.
        let mut p = Physics::new(Airframe::default());
        let world = World::default();
        p.s.pos.z = -20.0;
        p.on_ground = false;
        let hover_w = (p.frame.weight_n() / 4.0 / p.max_thrust_now()).sqrt();
        p.w = [hover_w; 4];
        for _ in 0..400 {
            let w = (p.frame.weight_n() / 4.0 / p.max_thrust_now()).sqrt(); // track voltage sag
            p.step([w; 4], DVec3::ZERO, &world, crate::DT);
        }
        assert!(p.s.vel.length() < 0.2, "{:?}", p.s.vel);
        assert!(p.s.rates.length() < 1e-6);
    }

    #[test]
    fn free_fall_and_hard_landing_crash() {
        let mut p = Physics::new(Airframe::default());
        let world = World::default();
        p.s.pos.z = -10.0;
        for _ in 0..800 {
            p.step([0.0; 4], DVec3::ZERO, &world, crate::DT);
        }
        assert!(matches!(p.crashed, Some(CrashReason::HardLanding { .. })), "{:?}", p.crashed);
    }

    #[test]
    fn drag_limits_speed_in_wind() {
        // Unpowered body on the ground isn't useful; check terminal drift in wind while hovering.
        let mut p = Physics::new(Airframe::default());
        let world = World::default();
        p.s.pos.z = -30.0;
        for _ in 0..(400 * 60) {
            let w = (p.frame.weight_n() / 4.0 / p.max_thrust_now()).sqrt();
            p.step([w; 4], DVec3::new(0.0, 5.0, 0.0), &world, crate::DT);
        }
        assert!((p.s.vel.y - 5.0).abs() < 0.3, "drifts with the air mass: {:?}", p.s.vel);
    }

    #[test]
    fn differential_thrust_rolls_correct_way() {
        let mut p = Physics::new(Airframe::default());
        let world = World::default();
        p.s.pos.z = -20.0;
        // Left motors (y<0: idx 1, 2) higher -> roll right (positive).
        for _ in 0..40 {
            p.step([0.6, 0.7, 0.7, 0.6], DVec3::ZERO, &world, crate::DT);
        }
        assert!(p.s.rates.x > 0.0, "{:?}", p.s.rates);
    }
}
