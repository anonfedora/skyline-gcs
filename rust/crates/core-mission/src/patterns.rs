//! Simple patterns: orbit (point of interest), corridor (roads, pipelines, power lines), and
//! waypoint lists from map taps.

use core_proto::geo::{LatLon, LocalFrame};
use core_proto::mission::MissionItem;

/// Orbit as a native LOITER_TURNS item (vehicle flies the circle; smooth, low uplink use).
pub fn orbit(center: LatLon, alt_m: f32, radius_m: f32, turns: f32) -> Vec<MissionItem> {
    vec![MissionItem::orbit(center, alt_m, radius_m, turns)]
}

/// Orbit as N waypoints (for autopilots without LOITER_TURNS radius support).
pub fn orbit_waypoints(center: LatLon, alt_m: f32, radius_m: f64, n: usize) -> Vec<MissionItem> {
    (0..=n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            MissionItem::waypoint(center.offset(radius_m * a.cos(), radius_m * a.sin()), alt_m, 0.0)
        })
        .collect()
}

/// Corridor: parallel offset passes along a polyline, `passes` wide, `spacing_m` apart.
pub fn corridor(path: &[LatLon], alt_m: f32, spacing_m: f64, passes: usize) -> Vec<MissionItem> {
    if path.len() < 2 || passes == 0 {
        return vec![];
    }
    let f = LocalFrame::new(path[0]);
    let pts: Vec<_> = path.iter().map(|p| f.to_ne(p)).collect();
    let mut out = vec![];
    for k in 0..passes {
        let off = (k as f64 - (passes as f64 - 1.0) / 2.0) * spacing_m;
        let mut line: Vec<LatLon> = (0..pts.len())
            .map(|i| {
                let (a, b) = if i + 1 < pts.len() { (pts[i], pts[i + 1]) } else { (pts[i - 1], pts[i]) };
                let (dn, de) = (b.0 - a.0, b.1 - a.1);
                let len = (dn * dn + de * de).sqrt().max(1e-9);
                // left-hand normal
                f.to_latlon(pts[i].0 - de / len * off, pts[i].1 + dn / len * off)
            })
            .collect();
        if k % 2 == 1 {
            line.reverse();
        }
        out.extend(line.into_iter().map(|p| MissionItem::waypoint(p, alt_m, 0.0)));
    }
    out
}

/// Standard mission wrapper: home placeholder, takeoff, body, RTL.
pub fn wrap(home: LatLon, takeoff_alt_m: f32, body: Vec<MissionItem>) -> Vec<MissionItem> {
    let mut v = vec![MissionItem::home_placeholder(home), MissionItem::takeoff(takeoff_alt_m)];
    v.extend(body);
    v.push(MissionItem::rtl());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orbit_radius() {
        let c = LatLon::new(9.0, 7.0);
        for it in orbit_waypoints(c, 30.0, 50.0, 12) {
            assert!((it.position().unwrap().distance_m(&c) - 50.0).abs() < 0.5);
        }
    }
    #[test]
    fn corridor_offsets() {
        let a = LatLon::new(9.0, 7.0);
        let path = vec![a, a.offset(500.0, 0.0)];
        let items = corridor(&path, 40.0, 20.0, 3);
        assert_eq!(items.len(), 6);
        let east = |i: usize| LocalFrame::new(a).to_ne(&items[i].position().unwrap()).1;
        assert!((east(0) + 20.0).abs() < 0.1 && east(2).abs() < 0.1 && (east(4) - 20.0).abs() < 0.1);
    }
}
