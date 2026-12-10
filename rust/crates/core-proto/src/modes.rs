//! Flight modes, mapped per autopilot. The UI only deals with [`FlightMode`]; the wire value
//! (`custom_mode`) differs between ArduPilot Copter and PX4.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlightMode {
    Stabilize,
    Acro,
    AltHold,
    Auto,
    Guided,
    Loiter,
    PosHold,
    Rtl,
    SmartRtl,
    Circle,
    Land,
    Brake,
    Unknown(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Autopilot {
    ArduCopter,
    Px4,
    Other,
}

impl FlightMode {
    /// Buttons shown in the controller UI, in order.
    pub const UI_MODES: [FlightMode; 6] =
        [FlightMode::Stabilize, FlightMode::AltHold, FlightMode::Loiter, FlightMode::Rtl, FlightMode::Land, FlightMode::Auto];

    pub fn label(&self) -> &'static str {
        match self {
            FlightMode::Stabilize => "STABILIZE",
            FlightMode::Acro => "ACRO",
            FlightMode::AltHold => "ALT HOLD",
            FlightMode::Auto => "AUTO",
            FlightMode::Guided => "GUIDED",
            FlightMode::Loiter => "LOITER",
            FlightMode::PosHold => "POSHOLD",
            FlightMode::Rtl => "RTL",
            FlightMode::SmartRtl => "SMART RTL",
            FlightMode::Circle => "CIRCLE",
            FlightMode::Land => "LAND",
            FlightMode::Brake => "BRAKE",
            FlightMode::Unknown(_) => "UNKNOWN",
        }
    }

    /// Whether the mode needs a good position estimate (GPS) to engage.
    pub fn needs_position(&self) -> bool {
        matches!(
            self,
            FlightMode::Auto
                | FlightMode::Guided
                | FlightMode::Loiter
                | FlightMode::PosHold
                | FlightMode::Rtl
                | FlightMode::SmartRtl
                | FlightMode::Circle
                | FlightMode::Brake
        )
    }

    pub fn from_custom(ap: Autopilot, custom_mode: u32) -> FlightMode {
        match ap {
            Autopilot::ArduCopter | Autopilot::Other => match custom_mode {
                0 => FlightMode::Stabilize,
                1 => FlightMode::Acro,
                2 => FlightMode::AltHold,
                3 => FlightMode::Auto,
                4 => FlightMode::Guided,
                5 => FlightMode::Loiter,
                6 => FlightMode::Rtl,
                7 => FlightMode::Circle,
                9 => FlightMode::Land,
                16 => FlightMode::PosHold,
                17 => FlightMode::Brake,
                21 => FlightMode::SmartRtl,
                m => FlightMode::Unknown(m),
            },
            Autopilot::Px4 => {
                let main = (custom_mode >> 16) & 0xFF;
                let sub = (custom_mode >> 24) & 0xFF;
                match (main, sub) {
                    (1, _) => FlightMode::Stabilize, // MANUAL
                    (7, _) => FlightMode::Stabilize,
                    (2, _) => FlightMode::AltHold, // ALTCTL
                    (3, _) => FlightMode::PosHold, // POSCTL
                    (4, 3) => FlightMode::Loiter,
                    (4, 4) => FlightMode::Auto, // MISSION
                    (4, 5) => FlightMode::Rtl,
                    (4, 6) => FlightMode::Land,
                    _ => FlightMode::Unknown(custom_mode),
                }
            }
        }
    }

    pub fn to_custom(&self, ap: Autopilot) -> Option<u32> {
        match ap {
            Autopilot::ArduCopter | Autopilot::Other => Some(match self {
                FlightMode::Stabilize => 0,
                FlightMode::Acro => 1,
                FlightMode::AltHold => 2,
                FlightMode::Auto => 3,
                FlightMode::Guided => 4,
                FlightMode::Loiter => 5,
                FlightMode::Rtl => 6,
                FlightMode::Circle => 7,
                FlightMode::Land => 9,
                FlightMode::PosHold => 16,
                FlightMode::Brake => 17,
                FlightMode::SmartRtl => 21,
                FlightMode::Unknown(m) => *m,
            }),
            Autopilot::Px4 => {
                let (main, sub) = match self {
                    FlightMode::Stabilize => (7, 0),
                    FlightMode::AltHold => (2, 0),
                    FlightMode::PosHold => (3, 0),
                    FlightMode::Loiter => (4, 3),
                    FlightMode::Auto => (4, 4),
                    FlightMode::Rtl => (4, 5),
                    FlightMode::Land => (4, 6),
                    _ => return None,
                };
                Some((main << 16) | (sub << 24))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_all_ui_modes() {
        for ap in [Autopilot::ArduCopter, Autopilot::Px4] {
            for m in FlightMode::UI_MODES {
                let c = m.to_custom(ap).unwrap();
                assert_eq!(FlightMode::from_custom(ap, c), m, "{ap:?} {m:?}");
            }
        }
    }
}
