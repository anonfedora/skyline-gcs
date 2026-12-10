//! Download planning. The HTTP transfer itself runs on Android in WorkManager + OkHttp
//! (constraints: unmetered/charging optional, exponential backoff, HTTP Range resume), because
//! that survives app restarts and Doze. Rust decides *what* to fetch and validates the result.

use serde::{Deserialize, Serialize};

pub const COPERNICUS_BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

/// Copernicus product name for the 1°×1° tile whose south-west corner is (lat, lon).
pub fn copernicus_name(sw_lat: i32, sw_lon: i32) -> String {
    format!(
        "Copernicus_DSM_COG_10_{}{:02}_00_{}{:03}_00_DEM",
        if sw_lat >= 0 { 'N' } else { 'S' },
        sw_lat.abs(),
        if sw_lon >= 0 { 'E' } else { 'W' },
        sw_lon.abs()
    )
}

pub fn copernicus_url(sw_lat: i32, sw_lon: i32) -> String {
    let n = copernicus_name(sw_lat, sw_lon);
    format!("{COPERNICUS_BASE}/{n}/{n}.tif")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileJob {
    pub sw_lat: i32,
    pub sw_lon: i32,
    pub url: String,
    /// Bytes already on disk in the `.part` file (for `Range: bytes=N-`).
    pub resume_from: u64,
    pub done: bool,
}

/// Tiles covering a bounding box (plus a margin so RTL paths near edges are covered).
pub fn plan_bbox(min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64, margin_deg: f64) -> Vec<TileJob> {
    let (a, b) = ((min_lat - margin_deg).floor() as i32, (min_lon - margin_deg).floor() as i32);
    let (c, d) = ((max_lat + margin_deg).floor() as i32, (max_lon + margin_deg).floor() as i32);
    let mut out = vec![];
    for lat in a..=c {
        for lon in b..=d {
            out.push(TileJob { sw_lat: lat, sw_lon: lon, url: copernicus_url(lat, lon), resume_from: 0, done: false });
        }
    }
    out
}

/// Some ocean tiles do not exist (HTTP 404): treat as "sea level / no data", not as a failure.
pub fn is_missing_tile_status(http_status: u16) -> bool {
    http_status == 404 || http_status == 403
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_plan() {
        assert_eq!(copernicus_name(9, 7), "Copernicus_DSM_COG_10_N09_00_E007_00_DEM");
        assert_eq!(copernicus_name(-1, -45), "Copernicus_DSM_COG_10_S01_00_W045_00_DEM");
        assert!(copernicus_url(9, 7).ends_with("N09_00_E007_00_DEM/Copernicus_DSM_COG_10_N09_00_E007_00_DEM.tif"));
        let p = plan_bbox(9.05, 7.40, 9.10, 7.55, 0.0);
        assert_eq!(p.len(), 1);
        let p = plan_bbox(9.95, 7.95, 10.05, 8.05, 0.0);
        assert_eq!(p.len(), 4);
    }
}
