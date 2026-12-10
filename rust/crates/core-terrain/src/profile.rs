//! Route elevation profile for the mission chart (ground vs planned altitude, low points highlighted).

use core_proto::geo::LatLon;
use serde::{Deserialize, Serialize};

use crate::TerrainSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfilePoint {
    pub distance_m: f64,
    pub ground_msl_m: Option<f32>,
    pub planned_msl_m: f32,
    pub clearance_m: Option<f32>,
    pub low: bool,
}

/// `legs` are (position, altitude above home); `home_msl` is home ground elevation.
pub fn route_profile(t: &TerrainSet, legs: &[(LatLon, f32)], home_msl: f32, step_m: f64, min_clearance_m: f32) -> Vec<ProfilePoint> {
    let mut out = vec![];
    let mut dist = 0.0;
    for w in legs.windows(2) {
        let ((a, za), (b, zb)) = (w[0], w[1]);
        let leg = a.distance_m(&b);
        let n = (leg / step_m).ceil().max(1.0) as usize;
        for k in 0..n {
            let f = k as f64 / n as f64;
            let p = LatLon::new(a.lat + (b.lat - a.lat) * f, a.lon + (b.lon - a.lon) * f);
            let planned = home_msl + za + (zb - za) * f as f32;
            let g = t.elevation(&p);
            let c = g.map(|g| planned - g);
            out.push(ProfilePoint {
                distance_m: dist + leg * f,
                ground_msl_m: g,
                planned_msl_m: planned,
                clearance_m: c,
                low: c.is_some_and(|c| c < min_clearance_m),
            });
        }
        dist += leg;
    }
    if let Some(&(b, zb)) = legs.last() {
        let g = t.elevation(&b);
        let planned = home_msl + zb;
        out.push(ProfilePoint {
            distance_m: dist,
            ground_msl_m: g,
            planned_msl_m: planned,
            clearance_m: g.map(|g| planned - g),
            low: g.is_some_and(|g| planned - g < min_clearance_m),
        });
    }
    out
}

/// Downsample for the chart (Largest-Triangle-Three-Buckets-lite: keep every k-th + all low points).
pub fn decimate(points: &[ProfilePoint], max_points: usize) -> Vec<ProfilePoint> {
    if points.len() <= max_points {
        return points.to_vec();
    }
    let k = points.len().div_ceil(max_points);
    points.iter().enumerate().filter(|(i, p)| i % k == 0 || p.low || *i == points.len() - 1).map(|(_, p)| p.clone()).collect()
}
