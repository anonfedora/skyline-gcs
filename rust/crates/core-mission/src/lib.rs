//! `core-mission`: planning and validation. Pure functions over `core-proto` types; no I/O.

pub mod energy;
pub mod nofly;
pub mod patterns;
pub mod survey;
pub mod validate;

/// Terrain lookup used by validation and terrain-follow (implemented by `core-terrain`).
pub trait TerrainSampler {
    /// Ground height above mean sea level in metres, or None if no tile is loaded.
    fn elevation_m(&self, p: &core_proto::geo::LatLon) -> Option<f32>;
}

/// NCAA small-UAS ceiling: 400 ft AGL ≈ 122 m. Configurable in settings; verify with current NCAA rules.
pub const DEFAULT_ALTITUDE_CEILING_M: f32 = 122.0;
