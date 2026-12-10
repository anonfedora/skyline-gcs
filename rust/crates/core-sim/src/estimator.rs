//! Sensors + a small complementary-filter navigator, so the simulated autopilot flies on
//! *noisy estimates* (GPS 5 Hz with drift, baro noise/drift, IMU noise), not on ground truth.
//! GPS-loss drills therefore behave like the real thing: position slowly walks off.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::physics::BodyState;
use crate::rng::Rng;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SensorConfig {
    pub gps_hz: f64,
    pub gps_noise_m: f64,
    /// Random-walk drift (m per √s) — the slow wander of a real receiver.
    pub gps_drift: f64,
    pub gps_vel_noise: f64,
    pub baro_noise_m: f64,
    pub baro_drift: f64,
    pub accel_noise: f64,
    pub compass_noise_deg: f64,
    pub satellites: u8,
    pub hdop: f64,
}

impl Default for SensorConfig {
    fn default() -> Self {
        Self {
            gps_hz: 5.0,
            gps_noise_m: 0.3,
            gps_drift: 0.03,
            gps_vel_noise: 0.08,
            baro_noise_m: 0.15,
            baro_drift: 0.005,
            accel_noise: 0.08,
            compass_noise_deg: 0.5,
            satellites: 16,
            hdop: 0.7,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Estimate {
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f64,
    pub gps_ok: bool,
    pub fix_type: u8,
    pub satellites: u8,
    pub hdop: f64,
    pub horiz_variance: f64,
    /// Last raw GPS fix (NED) — what GPS_RAW_INT reports.
    pub gps_pos: DVec3,
    pub baro_alt: f64,
}

pub struct Navigator {
    pub cfg: SensorConfig,
    pub est: Estimate,
    pub gps_fault: bool,
    gps_timer: f64,
    gps_bias: DVec3,
    baro_bias: f64,
    since_gps: f64,
}

impl Navigator {
    pub fn new(cfg: SensorConfig) -> Self {
        Self {
            cfg,
            est: Estimate { gps_ok: true, fix_type: 3, ..Default::default() },
            gps_fault: false,
            gps_timer: 0.0,
            gps_bias: DVec3::ZERO,
            baro_bias: 0.0,
            since_gps: 0.0,
        }
    }

    pub fn reset(&mut self, truth: &BodyState) {
        self.est.pos = truth.pos;
        self.est.vel = truth.vel;
        self.gps_bias = DVec3::ZERO;
        self.baro_bias = 0.0;
    }

    pub fn update(&mut self, truth: &BodyState, dt: f64, rng: &mut Rng) {
        let c = &self.cfg;
        // Predict with noisy accelerometer (already rotated to NED; gravity removed).
        let acc = truth.accel + DVec3::new(rng.gauss(), rng.gauss(), rng.gauss()) * c.accel_noise;
        self.est.vel += acc * dt;
        self.est.pos += self.est.vel * dt;

        // Baro every step (it's cheap) with slow drift.
        self.baro_bias += rng.gauss() * c.baro_drift * dt.sqrt();
        let baro = -truth.pos.z + self.baro_bias + rng.gauss() * c.baro_noise_m;
        self.est.baro_alt = baro;
        // Second-order complementary filter on baro (ωn ≈ 1 rad/s, ζ ≈ 0.7): corrects both
        // altitude and climb rate, so vertical velocity stays bounded without GPS.
        let e = -baro - self.est.pos.z;
        self.est.pos.z += e * 1.4 * dt;
        self.est.vel.z += e * 1.0 * dt;

        self.since_gps += dt;
        self.gps_timer += dt;
        if self.gps_timer >= 1.0 / c.gps_hz {
            self.gps_timer = 0.0;
            if self.gps_fault {
                self.est.fix_type = 0;
                self.est.satellites = 0;
                self.est.hdop = 99.9;
            } else {
                self.gps_bias += DVec3::new(rng.gauss(), rng.gauss(), rng.gauss() * 1.5) * c.gps_drift * (1.0 / c.gps_hz).sqrt();
                let gp = truth.pos + self.gps_bias + DVec3::new(rng.gauss(), rng.gauss(), rng.gauss() * 1.5) * c.gps_noise_m;
                let gv = truth.vel + DVec3::new(rng.gauss(), rng.gauss(), rng.gauss()) * c.gps_vel_noise;
                self.est.gps_pos = gp;
                let (kp, kv) = (0.25, 0.35);
                self.est.pos.x += (gp.x - self.est.pos.x) * kp;
                self.est.pos.y += (gp.y - self.est.pos.y) * kp;
                self.est.pos.z += (gp.z - self.est.pos.z) * 0.05;
                self.est.vel += (gv - self.est.vel) * kv;
                self.est.fix_type = 3;
                self.est.satellites = c.satellites;
                self.est.hdop = c.hdop;
                self.since_gps = 0.0;
            }
        }
        if self.since_gps > 1.0 {
            // Without GPS, damp horizontal velocity estimate toward 0 (no drift explosion), like
            // EKF "constant position" mode; position estimate is now unreliable.
            self.est.vel.x *= 1.0 - 0.5 * dt;
            self.est.vel.y *= 1.0 - 0.5 * dt;
        }
        self.est.gps_ok = self.since_gps < 2.0;
        self.est.horiz_variance = if self.est.gps_ok { 0.1 } else { (0.1 + self.since_gps * 0.1).min(1.0) };
        let (yaw, _, _) = truth.att.to_euler(glam::EulerRot::ZYX);
        self.est.yaw = yaw + (rng.gauss() * c.compass_noise_deg).to_radians() * 0.1;
    }
}
