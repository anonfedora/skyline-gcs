//! PID with integrator clamp, derivative on measurement with low-pass, and reset. Like AC_PID.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pid {
    pub kp: f64,
    pub ki: f64,
    pub kd: f64,
    pub imax: f64,
    pub d_filter_hz: f64,
    #[serde(skip)]
    integ: f64,
    #[serde(skip)]
    prev_meas: Option<f64>,
    #[serde(skip)]
    d: f64,
}

impl Pid {
    pub fn new(kp: f64, ki: f64, kd: f64, imax: f64) -> Self {
        Self { kp, ki, kd, imax, d_filter_hz: 20.0, integ: 0.0, prev_meas: None, d: 0.0 }
    }

    pub fn update(&mut self, target: f64, meas: f64, dt: f64, allow_integrate: bool) -> f64 {
        let err = target - meas;
        if allow_integrate {
            self.integ = (self.integ + err * self.ki * dt).clamp(-self.imax, self.imax);
        }
        if self.kd != 0.0 {
            if let Some(p) = self.prev_meas {
                let raw = -(meas - p) / dt;
                let a = dt / (dt + 1.0 / (std::f64::consts::TAU * self.d_filter_hz));
                self.d += (raw - self.d) * a;
            }
            self.prev_meas = Some(meas);
        }
        self.kp * err + self.integ + self.kd * self.d
    }

    pub fn reset(&mut self) {
        self.integ = 0.0;
        self.prev_meas = None;
        self.d = 0.0;
    }

    pub fn integrator(&self) -> f64 {
        self.integ
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integrator_clamps_and_removes_steady_error() {
        let mut p = Pid::new(1.0, 2.0, 0.0, 0.5);
        for _ in 0..1000 {
            p.update(1.0, 0.0, 0.01, true);
        }
        assert!((p.integrator() - 0.5).abs() < 1e-9);
        // First-order plant x' = u - 0.3: PI removes the constant disturbance.
        let mut p = Pid::new(2.0, 1.0, 0.0, 10.0);
        let mut x = 0.0;
        for _ in 0..5000 {
            let u = p.update(1.0, x, 0.01, true);
            x += (u - 0.3) * 0.01;
        }
        assert!((x - 1.0).abs() < 1e-3, "{x}");
    }
}
