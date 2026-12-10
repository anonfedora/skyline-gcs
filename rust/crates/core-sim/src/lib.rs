//! `core-sim`: a realistic multirotor simulator that *is* a MAVLink vehicle.
//!
//! The app talks to it through the internal link with exactly the same code it uses for a real
//! drone (no `if simulator` branches). Architecture:
//!
//! ```text
//!  Session (core-link) ──bytes──▶ SimVehicle::handle_bytes ─▶ FlightController (modes, mission, failsafes)
//!                                         │                         │ motor commands
//!                                         ▼                         ▼
//!                               telemetry streams ◀── Sensors ◀── Physics (400 Hz, 6-DOF) ◀── Wind, Battery, World
//! ```
//!
//! * Fixed-step physics at 400 Hz on its own thread ([`runner`]); rendering interpolates
//!   between the last two physics states ([`runner::RenderBuffer`]).
//! * Lockstep mode ([`vehicle::SimVehicle::advance`]) runs faster than real time for tests.

pub mod airframe;
pub mod battery;
pub mod control;
pub mod estimator;
pub mod fc;
pub mod harness;
pub mod params;
pub mod physics;
pub mod pid;
pub mod rng;
pub mod runner;
pub mod training;
pub mod vehicle;
pub mod wind;
pub mod world;

pub const PHYSICS_HZ: f64 = 400.0;
pub const DT: f64 = 1.0 / PHYSICS_HZ;
pub const G: f64 = 9.80665;
