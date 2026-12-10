//! Terrain following (constant AGL).
//!
//! Preferred: `MAV_FRAME_GLOBAL_TERRAIN_ALT` items — the drone follows its onboard terrain
//! database (which we fill via TERRAIN_DATA). Fallback for autopilots without terrain support:
//! densify legs and convert each point to a home-relative altitude from our DEM.

use core_proto::geo::LatLon;
use core_proto::mission::MissionItem;

use crate::TerrainSet;

pub fn terrain_frame_items(waypoints: &[LatLon], agl_m: f32) -> Vec<MissionItem> {
    waypoints.iter().map(|p| MissionItem::waypoint_terrain(*p, agl_m)).collect()
}

/// Densified relative-altitude waypoints. Returns None if any point lacks terrain coverage.
pub fn densified_relative(t: &TerrainSet, waypoints: &[LatLon], agl_m: f32, home_msl: f32, step_m: f64) -> Option<Vec<MissionItem>> {
    let mut out = vec![];
    for (i, w) in waypoints.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let n = (a.distance_m(&b) / step_m).ceil().max(1.0) as usize;
        let start = if i == 0 { 0 } else { 1 };
        for k in start..=n {
            let f = k as f64 / n as f64;
            let p = LatLon::new(a.lat + (b.lat - a.lat) * f, a.lon + (b.lon - a.lon) * f);
            // Look ahead half a step so the drone climbs before a rising slope, not on it.
            let ahead = LatLon::new(
                a.lat + (b.lat - a.lat) * (f + 0.5 / n as f64).min(1.0),
                a.lon + (b.lon - a.lon) * (f + 0.5 / n as f64).min(1.0),
            );
            let g = t.elevation(&p)?.max(t.elevation(&ahead)?);
            out.push(MissionItem::waypoint(p, g + agl_m - home_msl, 0.0));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::synthetic;

    #[test]
    fn follows_slope() {
        let t = TerrainSet::new();
        t.insert(synthetic(9, 7, 600)); // rises eastward ~1 m per 185 m pixel
        let a = LatLon::new(9.5, 7.1);
        let b = LatLon::new(9.5, 7.9);
        let items = densified_relative(&t, &[a, b], 50.0, 500.0, 2000.0).unwrap();
        assert!(items.len() > 10);
        assert!(items.last().unwrap().z > items[0].z + 400.0, "altitude rises with terrain");
        for it in &items {
            let p = it.position().unwrap();
            let agl = 500.0 + it.z - t.elevation(&p).unwrap();
            assert!((49.0..60.0).contains(&agl), "{agl}");
        }
    }
}
