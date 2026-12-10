//! Wind: steady component plus Dryden-style gusts. Each axis is a first-order Gauss-Markov
//! process (the Dryden low-altitude spectrum's dominant pole), with turbulence intensity and
//! length scales that grow with height above ground as in MIL-F-8785C.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::rng::Rng;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WindConfig {
    /// Mean wind speed at 6 m (m/s) and the direction it blows FROM (deg, like SIM_WIND_DIR).
    pub speed_ms: f64,
    pub from_deg: f64,
    /// Turbulence intensity as a fraction of mean speed (0 = calm, 0.3 = gusty).
    pub turbulence: f64,
}

impl Default for WindConfig {
    fn default() -> Self {
        Self { speed_ms: 0.0, from_deg: 0.0, turbulence: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Wind {
    pub cfg: WindConfig,
    gust: DVec3,
}

impl Wind {
    pub fn new(cfg: WindConfig) -> Self {
        Self { cfg, gust: DVec3::ZERO }
    }

    /// Wind velocity (NED, m/s) at height `h_agl` metres.
    pub fn step(&mut self, h_agl: f64, airspeed: f64, dt: f64, rng: &mut Rng) -> DVec3 {
        let h = h_agl.clamp(1.0, 300.0);
        // Log-profile shear relative to 6 m reference.
        let shear = ((h / 0.05).ln() / (6.0f64 / 0.05).ln()).clamp(0.3, 1.6);
        let mean_speed = self.cfg.speed_ms * shear;
        let to = (self.cfg.from_deg + 180.0).to_radians();
        let mean = DVec3::new(mean_speed * to.cos(), mean_speed * to.sin(), 0.0);

        let sigma_w = self.cfg.turbulence * self.cfg.speed_ms.max(0.5);
        let sigma_uv = sigma_w / (0.177 + 0.000823 * h).powf(0.4);
        let (l_uv, l_w) = (h / (0.177 + 0.000823 * h).powf(1.2), h);
        let v = (airspeed + mean_speed).max(1.0);
        let sig = DVec3::new(sigma_uv, sigma_uv, sigma_w);
        let l = DVec3::new(l_uv, l_uv, l_w);
        for k in 0..3 {
            let a = v / l[k];
            let n = rng.gauss();
            self.gust[k] += -a * self.gust[k] * dt + sig[k] * (2.0 * a * dt).sqrt() * n;
        }
        mean + self.gust
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mean_direction_and_gust_variance() {
        let mut w = Wind::new(WindConfig { speed_ms: 5.0, from_deg: 270.0, turbulence: 0.2 });
        let mut r = Rng::new(1);
        let mut sum = DVec3::ZERO;
        let mut var = 0.0;
        let n = 400 * 600;
        for _ in 0..n {
            let v = w.step(6.0, 0.0, 1.0 / 400.0, &mut r);
            sum += v;
            var += (v.y - 5.0).powi(2);
        }
        let m = sum / n as f64;
        // From the west -> blows toward east (+y).
        assert!((m.y - 5.0).abs() < 0.6 && m.x.abs() < 0.6, "{m:?}");
        let sd = (var / n as f64).sqrt();
        assert!(sd > 0.3 && sd < 3.0, "{sd}");
    }
}
