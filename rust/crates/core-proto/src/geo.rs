//! Geodesy helpers. Long distances use haversine; local work (survey grids, fences, physics)
//! uses a local tangent plane (equirectangular about an origin), accurate to centimetres
//! within the tens of kilometres a multirotor covers.

use serde::{Deserialize, Serialize};

pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

impl LatLon {
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }

    pub fn from_e7(lat: i32, lon: i32) -> Self {
        Self { lat: lat as f64 * 1e-7, lon: lon as f64 * 1e-7 }
    }

    pub fn lat_e7(&self) -> i32 {
        (self.lat * 1e7).round() as i32
    }

    pub fn lon_e7(&self) -> i32 {
        (self.lon * 1e7).round() as i32
    }

    /// Great-circle distance in metres.
    pub fn distance_m(&self, o: &LatLon) -> f64 {
        let (p1, p2) = (self.lat.to_radians(), o.lat.to_radians());
        let dp = p2 - p1;
        let dl = (o.lon - self.lon).to_radians();
        let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
        2.0 * EARTH_RADIUS_M * a.sqrt().asin()
    }

    /// Initial bearing in degrees [0, 360).
    pub fn bearing_deg(&self, o: &LatLon) -> f64 {
        let (p1, p2) = (self.lat.to_radians(), o.lat.to_radians());
        let dl = (o.lon - self.lon).to_radians();
        let y = dl.sin() * p2.cos();
        let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
        (y.atan2(x).to_degrees() + 360.0) % 360.0
    }

    /// Small offset (metres north/east) from this point.
    pub fn offset(&self, north_m: f64, east_m: f64) -> LatLon {
        LocalFrame::new(*self).to_latlon(north_m, east_m)
    }
}

/// Local north/east frame anchored at `origin`.
#[derive(Clone, Copy, Debug)]
pub struct LocalFrame {
    pub origin: LatLon,
    m_per_deg_lat: f64,
    m_per_deg_lon: f64,
}

impl LocalFrame {
    pub fn new(origin: LatLon) -> Self {
        let m_per_deg_lat = EARTH_RADIUS_M.to_radians();
        let m_per_deg_lon = m_per_deg_lat * origin.lat.to_radians().cos();
        Self { origin, m_per_deg_lat, m_per_deg_lon: m_per_deg_lon.max(1e-6) }
    }

    /// Returns (north, east) metres.
    pub fn to_ne(&self, p: &LatLon) -> (f64, f64) {
        ((p.lat - self.origin.lat) * self.m_per_deg_lat, (p.lon - self.origin.lon) * self.m_per_deg_lon)
    }

    pub fn to_latlon(&self, north_m: f64, east_m: f64) -> LatLon {
        LatLon { lat: self.origin.lat + north_m / self.m_per_deg_lat, lon: self.origin.lon + east_m / self.m_per_deg_lon }
    }
}

/// Ray-casting point-in-polygon on (north, east) coordinates.
pub fn point_in_polygon(p: (f64, f64), poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (yi, xi) = poly[i];
        let (yj, xj) = poly[j];
        if ((yi > p.0) != (yj > p.0)) && (p.1 < (xj - xi) * (p.0 - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Distance from point to segment (all in local metres).
pub fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_abuja_kaduna() {
        // Abuja (9.0765, 7.3986) to Kaduna (10.5105, 7.4165): ~159 km
        let d = LatLon::new(9.0765, 7.3986).distance_m(&LatLon::new(10.5105, 7.4165));
        assert!((d - 159_500.0).abs() < 1_500.0, "{d}");
    }

    #[test]
    fn local_frame_roundtrip() {
        let f = LocalFrame::new(LatLon::new(9.05, 7.49));
        let p = f.to_latlon(1234.5, -678.9);
        let (n, e) = f.to_ne(&p);
        assert!((n - 1234.5).abs() < 1e-6 && (e + 678.9).abs() < 1e-6);
        let d = f.origin.distance_m(&p);
        assert!((d - (1234.5f64.hypot(678.9))).abs() < 0.5, "{d}");
    }

    #[test]
    fn bearing_cardinal() {
        let a = LatLon::new(0.0, 0.0);
        assert!((a.bearing_deg(&LatLon::new(1.0, 0.0)) - 0.0).abs() < 1e-6);
        assert!((a.bearing_deg(&LatLon::new(0.0, 1.0)) - 90.0).abs() < 1e-6);
    }

    #[test]
    fn pip() {
        let sq = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)];
        assert!(point_in_polygon((5.0, 5.0), &sq));
        assert!(!point_in_polygon((15.0, 5.0), &sq));
    }
}
