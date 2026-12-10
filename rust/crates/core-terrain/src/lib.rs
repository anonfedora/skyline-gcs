//! `core-terrain`: offline terrain from **Copernicus DEM GLO-30** (≈30 m, free, global).
//!
//! * [`download`]  – which 1°×1° tiles cover an area, their URLs, resumable-download bookkeeping.
//! * [`ingest`]    – GeoTIFF (float32, DEFLATE, floating-point predictor) → our compact tile.
//! * [`tile`]      – `.skt` tile: i16 metres in 256×256 LZ4 chunks, decompressed lazily into a
//!   small LRU so a 3600×3600 tile costs ~10-15 MB on disk and ~1 MB in RAM.
//! * [`TerrainSet`]– bilinear sampling across tiles; implements `core_mission::TerrainSampler`.
//! * [`profile`]   – route elevation profile with low-clearance points for the chart.
//! * [`follow`]    – constant-AGL (terrain-follow) mission generation.
//! * [`ardupilot`] – answers `TERRAIN_REQUEST` with `TERRAIN_DATA` so the drone holds terrain onboard.

pub mod ardupilot;
pub mod download;
pub mod follow;
pub mod ingest;
pub mod profile;
pub mod tile;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use core_proto::geo::LatLon;

pub use tile::Tile;

#[derive(Debug, thiserror::Error)]
pub enum TerrainError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("tiff: {0}")]
    Tiff(#[from] tiff::TiffError),
    #[error("bad tile: {0}")]
    Format(String),
}

/// All loaded tiles; cheap to clone and share between the session (TERRAIN_DATA) and planner.
type TileMap = HashMap<(i32, i32), Arc<Tile>>;

#[derive(Clone, Default)]
pub struct TerrainSet {
    tiles: Arc<RwLock<TileMap>>,
    dir: Option<PathBuf>,
}

impl TerrainSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tiles are lazily loaded from `dir` (`N09E007.skt`) on first use.
    pub fn with_dir(dir: impl AsRef<Path>) -> Self {
        Self { tiles: Default::default(), dir: Some(dir.as_ref().to_path_buf()) }
    }

    pub fn insert(&self, t: Tile) {
        self.tiles.write().unwrap().insert((t.sw_lat, t.sw_lon), Arc::new(t));
    }

    fn tile_for(&self, lat: f64, lon: f64) -> Option<Arc<Tile>> {
        let key = (lat.floor() as i32, lon.floor() as i32);
        if let Some(t) = self.tiles.read().unwrap().get(&key) {
            return Some(t.clone());
        }
        let dir = self.dir.as_ref()?;
        let path = dir.join(tile::file_name(key.0, key.1));
        let t = Arc::new(Tile::load(&path).ok()?);
        self.tiles.write().unwrap().insert(key, t.clone());
        Some(t)
    }

    pub fn elevation(&self, p: &LatLon) -> Option<f32> {
        self.tile_for(p.lat, p.lon)?.sample(p.lat, p.lon)
    }

    pub fn has_coverage(&self, p: &LatLon) -> bool {
        self.tile_for(p.lat, p.lon).is_some()
    }
}

impl core_mission::TerrainSampler for TerrainSet {
    fn elevation_m(&self, p: &LatLon) -> Option<f32> {
        self.elevation(p)
    }
}
