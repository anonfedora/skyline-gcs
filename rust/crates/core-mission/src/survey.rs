//! Survey (lawn-mower) grid generator.
//!
//! Line spacing comes from the camera footprint and side overlap; trigger distance from the
//! footprint and front overlap. Outputs waypoints plus flight time, photo and battery counts.

use core_proto::geo::{LatLon, LocalFrame};
use core_proto::mission::MissionItem;
use serde::{Deserialize, Serialize};

use crate::energy::EnergyModel;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Camera {
    pub name: String,
    pub sensor_w_mm: f64,
    pub sensor_h_mm: f64,
    pub focal_mm: f64,
    pub image_w_px: u32,
    pub image_h_px: u32,
    /// Minimum seconds between shots the camera can sustain.
    pub min_interval_s: f64,
}

impl Camera {
    /// DJI-Mavic-3E-class 4/3" 20 MP example; users add their own in the camera library.
    pub fn example_4_3() -> Self {
        Self {
            name: "4/3in 20MP".into(),
            sensor_w_mm: 17.3,
            sensor_h_mm: 13.0,
            focal_mm: 12.29,
            image_w_px: 5280,
            image_h_px: 3956,
            min_interval_s: 0.7,
        }
    }

    /// Ground footprint (across-track width, along-track height) in metres at `alt_m`.
    pub fn footprint_m(&self, alt_m: f64) -> (f64, f64) {
        (self.sensor_w_mm * alt_m / self.focal_mm, self.sensor_h_mm * alt_m / self.focal_mm)
    }

    /// Ground sample distance in cm/pixel.
    pub fn gsd_cm(&self, alt_m: f64) -> f64 {
        self.footprint_m(alt_m).0 / self.image_w_px as f64 * 100.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SurveyParams {
    pub polygon: Vec<LatLon>,
    pub alt_m: f64,
    pub speed_ms: f64,
    pub front_overlap: f64,
    pub side_overlap: f64,
    /// Line heading in degrees (0 = north-south lines). Use [`best_angle`] to auto-pick.
    pub angle_deg: f64,
    pub camera: Camera,
    /// Extend lines past the boundary so the drone is straight and level when shooting.
    pub turnaround_m: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SurveyPlan {
    pub waypoints: Vec<LatLon>,
    pub line_spacing_m: f64,
    pub trigger_distance_m: f64,
    pub gsd_cm: f64,
    pub distance_m: f64,
    pub flight_time_s: f64,
    pub photo_count: u32,
    pub battery_count: u32,
    /// Speed actually used, possibly reduced so the camera can keep up.
    pub speed_ms: f64,
    pub items: Vec<MissionItem>,
}

fn rotate((n, e): (f64, f64), a: f64) -> (f64, f64) {
    let (s, c) = a.sin_cos();
    (n * c - e * s, n * s + e * c)
}

/// Picks the line angle that minimises the number of lines (longest polygon edge direction).
pub fn best_angle(poly: &[LatLon]) -> f64 {
    if poly.len() < 2 {
        return 0.0;
    }
    let f = LocalFrame::new(poly[0]);
    let pts: Vec<_> = poly.iter().map(|p| f.to_ne(p)).collect();
    let mut best = (0.0, 0.0);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len > best.0 {
            best = (len, (b.1 - a.1).atan2(b.0 - a.0).to_degrees());
        }
    }
    best.1.rem_euclid(180.0)
}

pub fn generate(p: &SurveyParams, energy: &EnergyModel) -> Result<SurveyPlan, String> {
    if p.polygon.len() < 3 {
        return Err("survey polygon needs at least 3 points".into());
    }
    if !(0.0..0.95).contains(&p.front_overlap) || !(0.0..0.95).contains(&p.side_overlap) {
        return Err("overlap must be between 0% and 95%".into());
    }
    let (fw, fh) = p.camera.footprint_m(p.alt_m);
    let spacing = fw * (1.0 - p.side_overlap);
    let trigger = fh * (1.0 - p.front_overlap);
    // Camera must keep up: speed <= trigger / min_interval.
    let speed = p.speed_ms.min(trigger / p.camera.min_interval_s).max(1.0);

    let f = LocalFrame::new(p.polygon[0]);
    let a = -p.angle_deg.to_radians();
    // Rotate polygon so survey lines become vertical (constant east coordinate).
    let poly: Vec<(f64, f64)> = p.polygon.iter().map(|q| rotate(f.to_ne(q), a)).collect();
    let (min_e, max_e) = poly.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));

    let mut wps_local = vec![];
    let mut e = min_e + spacing / 2.0;
    let mut flip = false;
    while e <= max_e {
        // Intersections of the line east=e with each edge.
        let mut ns = vec![];
        for i in 0..poly.len() {
            let (p1, p2) = (poly[i], poly[(i + 1) % poly.len()]);
            if (p1.1 <= e && p2.1 > e) || (p2.1 <= e && p1.1 > e) {
                let t = (e - p1.1) / (p2.1 - p1.1);
                ns.push(p1.0 + t * (p2.0 - p1.0));
            }
        }
        ns.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if ns.len() >= 2 {
            let (lo, hi) = (ns[0] - p.turnaround_m, ns[ns.len() - 1] + p.turnaround_m);
            let (s, t) = if flip { (hi, lo) } else { (lo, hi) };
            wps_local.push((s, e));
            wps_local.push((t, e));
            flip = !flip;
        }
        e += spacing;
    }
    if wps_local.is_empty() {
        return Err("polygon is narrower than one line spacing; lower the altitude or overlap".into());
    }

    let waypoints: Vec<LatLon> = wps_local
        .iter()
        .map(|&q| {
            let (n, e) = rotate(q, -a);
            f.to_latlon(n, e)
        })
        .collect();
    let mut distance = 0.0;
    let mut shooting = 0.0;
    for (i, w) in waypoints.windows(2).enumerate() {
        let d = w[0].distance_m(&w[1]);
        distance += d;
        if i % 2 == 0 {
            shooting += (d - 2.0 * p.turnaround_m).max(0.0);
        }
    }
    let turns = waypoints.len() as f64 / 2.0;
    let flight_time = distance / speed + turns * 4.0; // ~4 s to decelerate/turn/accelerate per line
    let photo_count = (shooting / trigger).ceil() as u32 + turns as u32;
    let battery_count = energy.batteries_needed(flight_time);

    let mut items = vec![MissionItem::change_speed(speed as f32), MissionItem::camera_trigger_distance(trigger as f32)];
    items.extend(waypoints.iter().map(|w| MissionItem::waypoint(*w, p.alt_m as f32, 0.0)));
    items.push(MissionItem::camera_trigger_distance(0.0));

    Ok(SurveyPlan {
        waypoints,
        line_spacing_m: spacing,
        trigger_distance_m: trigger,
        gsd_cm: p.camera.gsd_cm(p.alt_m),
        distance_m: distance,
        flight_time_s: flight_time,
        photo_count,
        battery_count,
        speed_ms: speed,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_proto::geo::point_in_polygon;

    fn square(side: f64) -> Vec<LatLon> {
        let o = LatLon::new(9.0, 7.0);
        vec![o, o.offset(side, 0.0), o.offset(side, side), o.offset(0.0, side)]
    }

    fn params(angle: f64) -> SurveyParams {
        SurveyParams {
            polygon: square(300.0),
            alt_m: 80.0,
            speed_ms: 10.0,
            front_overlap: 0.75,
            side_overlap: 0.65,
            angle_deg: angle,
            camera: Camera::example_4_3(),
            turnaround_m: 0.0,
        }
    }

    #[test]
    fn spacing_matches_footprint_and_lines_cover_area() {
        let p = params(0.0);
        let plan = generate(&p, &EnergyModel::default()).unwrap();
        let (fw, fh) = p.camera.footprint_m(80.0);
        assert!((plan.line_spacing_m - fw * 0.35).abs() < 1e-9);
        assert!((plan.trigger_distance_m - fh * 0.25).abs() < 1e-9);
        let expected_lines = (300.0 / plan.line_spacing_m).floor() as usize;
        let lines = plan.waypoints.len() / 2;
        assert!(lines == expected_lines || lines == expected_lines + 1, "{lines} vs {expected_lines}");
        // All waypoints on/inside the polygon (no turnaround).
        let f = LocalFrame::new(p.polygon[0]);
        let poly: Vec<_> = p.polygon.iter().map(|q| f.to_ne(q)).collect();
        for w in &plan.waypoints {
            let (n, e) = f.to_ne(w);
            assert!(point_in_polygon((n.clamp(0.01, 299.99), e), &poly));
        }
        assert!(plan.gsd_cm > 1.5 && plan.gsd_cm < 2.5, "{}", plan.gsd_cm);
        assert!(plan.speed_ms <= 10.0);
        assert!(plan.photo_count > 50);
        assert!(plan.battery_count >= 1);
    }

    #[test]
    fn rotated_grid_same_area_similar_distance() {
        let a = generate(&params(0.0), &EnergyModel::default()).unwrap();
        let b = generate(&params(90.0), &EnergyModel::default()).unwrap();
        assert!((a.distance_m - b.distance_m).abs() / a.distance_m < 0.1);
    }

    #[test]
    fn best_angle_follows_long_edge() {
        let o = LatLon::new(9.0, 7.0);
        let rect = vec![o, o.offset(0.0, 1000.0), o.offset(100.0, 1000.0), o.offset(100.0, 0.0)];
        let a = best_angle(&rect);
        assert!((a - 90.0).abs() < 0.5, "{a}");
    }
}
