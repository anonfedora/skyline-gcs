//! Airframe description. Defaults: a 1.5 kg, 500 mm-class 4S quad-X (typical survey/mapping
//! frame in the region). Presets let training mimic small/large craft.

use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Airframe {
    pub name: String,
    pub mass_kg: f64,
    /// Diagonal inertia (kg·m²), FRD body axes.
    pub inertia: DVec3,
    /// Motor distance from centre (m).
    pub arm_m: f64,
    pub rotor_radius_m: f64,
    /// Static thrust per motor at full throttle and full battery (N).
    pub max_thrust_n: f64,
    /// First-order motor/ESC time constant (s).
    pub motor_tau_s: f64,
    /// Yaw reaction torque per newton of thrust (m).
    pub yaw_torque_per_n: f64,
    /// Linear and quadratic translational drag coefficients.
    pub drag_lin: f64,
    pub drag_quad: f64,
    /// Rotational damping (N·m per rad/s).
    pub rot_damping: f64,
    /// Idle spin when armed (fraction of max speed), like MOT_SPIN_ARM.
    pub spin_arm: f64,
    /// Electrical efficiency (ESC × motor) and rotor figure of merit for the power model.
    pub efficiency: f64,
    pub figure_of_merit: f64,
}

impl Default for Airframe {
    fn default() -> Self {
        Self {
            name: "Quad X 500 / 4S".into(),
            mass_kg: 1.5,
            inertia: DVec3::new(0.015, 0.015, 0.026),
            arm_m: 0.25,
            rotor_radius_m: 0.12,
            max_thrust_n: 9.0,
            motor_tau_s: 0.04,
            yaw_torque_per_n: 0.016,
            drag_lin: 0.15,
            drag_quad: 0.04,
            rot_damping: 0.002,
            spin_arm: 0.1,
            efficiency: 0.8,
            figure_of_merit: 0.6,
        }
    }
}

impl Airframe {
    pub fn small_5in() -> Self {
        Self {
            name: "5in quad / 4S".into(),
            mass_kg: 0.65,
            inertia: DVec3::new(0.0025, 0.0025, 0.0045),
            arm_m: 0.11,
            rotor_radius_m: 0.0635,
            max_thrust_n: 12.0,
            motor_tau_s: 0.02,
            yaw_torque_per_n: 0.012,
            ..Default::default()
        }
    }

    pub fn weight_n(&self) -> f64 {
        self.mass_kg * crate::G
    }

    /// Motor positions (x fwd, y right) and spin direction (+1/-1), quad-X.
    pub fn motors(&self) -> [(f64, f64, f64); 4] {
        let d = self.arm_m / std::f64::consts::SQRT_2;
        [(d, d, 1.0), (-d, -d, 1.0), (d, -d, -1.0), (-d, d, -1.0)]
    }
}
