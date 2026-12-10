//! Airport and restricted zones.
//!
//! * Airports come from the public-domain **OurAirports** `airports.csv`, filtered by country
//!   and type and shipped/downloaded per region. Buffer radii below are app defaults, not law:
//!   users must confirm current NCAA restrictions for their permit.
//! * User-editable restricted zones (polygons/circles): military sites, prisons, events, etc.
//! * A coarse 0.1° grid index keeps lookups O(1) even with thousands of zones.

use std::collections::HashMap;

use core_proto::geo::{LatLon, LocalFrame, point_in_polygon};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Circle { center: LatLon, radius_m: f64 },
    Polygon(Vec<LatLon>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ZoneSource {
    Airport { ident: String, kind: String },
    User,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RestrictedZone {
    pub name: String,
    pub shape: Shape,
    pub source: ZoneSource,
    /// Hard block (true) or warning only.
    pub blocking: bool,
}

impl RestrictedZone {
    pub fn contains(&self, p: &LatLon) -> bool {
        match &self.shape {
            Shape::Circle { center, radius_m } => center.distance_m(p) <= *radius_m,
            Shape::Polygon(v) => {
                let f = LocalFrame::new(v[0]);
                let poly: Vec<_> = v.iter().map(|q| f.to_ne(q)).collect();
                point_in_polygon(f.to_ne(p), &poly)
            }
        }
    }

    fn bbox(&self) -> (f64, f64, f64, f64) {
        match &self.shape {
            Shape::Circle { center, radius_m } => {
                let dlat = radius_m / 111_000.0;
                let dlon = dlat / center.lat.to_radians().cos().max(0.01);
                (center.lat - dlat, center.lon - dlon, center.lat + dlat, center.lon + dlon)
            }
            Shape::Polygon(v) => v
                .iter()
                .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.lat), b.1.min(p.lon), b.2.max(p.lat), b.3.max(p.lon))),
        }
    }
}

/// Default buffer radius by OurAirports `type`.
pub fn default_radius_m(kind: &str) -> Option<f64> {
    match kind {
        "large_airport" => Some(9_000.0),
        "medium_airport" => Some(5_000.0),
        "small_airport" => Some(3_000.0),
        "heliport" => Some(1_000.0),
        "seaplane_base" => Some(1_000.0),
        _ => None, // closed, balloonport
    }
}

fn split_csv(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    for c in line.chars() {
        match c {
            '"' => q = !q,
            ',' if !q => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Parse OurAirports airports.csv, keeping rows whose `iso_country` is in `countries` (e.g. ["NG"]).
pub fn parse_ourairports(csv: &str, countries: &[&str]) -> Vec<RestrictedZone> {
    let mut lines = csv.lines();
    let Some(header) = lines.next() else { return vec![] };
    let h = split_csv(header);
    let col = |name: &str| h.iter().position(|c| c == name);
    let (Some(ci), Some(ct), Some(cn), Some(clat), Some(clon), Some(cc)) =
        (col("ident"), col("type"), col("name"), col("latitude_deg"), col("longitude_deg"), col("iso_country"))
    else {
        return vec![];
    };
    lines
        .filter_map(|l| {
            let r = split_csv(l);
            let country = r.get(cc)?;
            if !countries.is_empty() && !countries.contains(&country.as_str()) {
                return None;
            }
            let kind = r.get(ct)?.clone();
            let radius = default_radius_m(&kind)?;
            let center = LatLon::new(r.get(clat)?.parse().ok()?, r.get(clon)?.parse().ok()?);
            Some(RestrictedZone {
                name: r.get(cn)?.clone(),
                shape: Shape::Circle { center, radius_m: radius },
                source: ZoneSource::Airport { ident: r.get(ci)?.clone(), kind: kind.clone() },
                blocking: kind != "heliport",
            })
        })
        .collect()
}

#[derive(Default)]
pub struct ZoneIndex {
    zones: Vec<RestrictedZone>,
    grid: HashMap<(i32, i32), Vec<usize>>,
}

const CELL_DEG: f64 = 0.1;

fn cell(lat: f64, lon: f64) -> (i32, i32) {
    ((lat / CELL_DEG).floor() as i32, (lon / CELL_DEG).floor() as i32)
}

impl ZoneIndex {
    pub fn new(zones: Vec<RestrictedZone>) -> Self {
        let mut idx = Self { zones: vec![], grid: HashMap::new() };
        for z in zones {
            idx.add(z);
        }
        idx
    }

    pub fn add(&mut self, z: RestrictedZone) {
        let i = self.zones.len();
        let (a, b, c, d) = z.bbox();
        let (c0, c1) = (cell(a, b), cell(c, d));
        for la in c0.0..=c1.0 {
            for lo in c0.1..=c1.1 {
                self.grid.entry((la, lo)).or_default().push(i);
            }
        }
        self.zones.push(z);
    }

    pub fn zones_at(&self, p: &LatLon) -> Vec<&RestrictedZone> {
        self.grid
            .get(&cell(p.lat, p.lon))
            .map(|ids| ids.iter().map(|&i| &self.zones[i]).filter(|z| z.contains(p)).collect())
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.zones.len()
    }

    pub fn all(&self) -> &[RestrictedZone] {
        &self.zones
    }

    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "\"id\",\"ident\",\"type\",\"name\",\"latitude_deg\",\"longitude_deg\",\"elevation_ft\",\"continent\",\"iso_country\"\n\
1,\"DNAA\",\"large_airport\",\"Nnamdi Azikiwe International Airport\",9.006790,7.263170,1123,\"AF\",\"NG\"\n\
2,\"DNKA\",\"medium_airport\",\"Kaduna Airport\",10.696,7.320,2073,\"AF\",\"NG\"\n\
3,\"XXXX\",\"closed\",\"Old strip\",9.5,7.5,0,\"AF\",\"NG\"\n\
4,\"DGAA\",\"large_airport\",\"Kotoka, Accra\",5.605,-0.167,205,\"AF\",\"GH\"\n";

    /// Real OurAirports extract (public domain) bundled with the app.
    #[test]
    fn real_nigeria_extract() {
        let csv = include_str!("../testdata/airports_NG.csv");
        let zones = parse_ourairports(csv, &["NG"]);
        assert!(zones.len() >= 60, "{}", zones.len());
        let idx = ZoneIndex::new(zones);
        // Nnamdi Azikiwe International (Abuja) and Murtala Muhammed (Lagos) must be covered.
        assert!(idx.zones_at(&LatLon::new(9.0068, 7.2632)).iter().any(|z| z.name.contains("Azikiwe")));
        assert!(idx.zones_at(&LatLon::new(6.5774, 3.3212)).iter().any(|z| z.name.contains("Murtala")));
    }

    #[test]
    fn parse_filter_and_lookup() {
        let zones = parse_ourairports(CSV, &["NG"]);
        assert_eq!(zones.len(), 2, "closed + foreign filtered");
        let idx = ZoneIndex::new(zones);
        let near_abuja = LatLon::new(9.006790, 7.263170).offset(4000.0, 0.0);
        let hits = idx.zones_at(&near_abuja);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].name.contains("Azikiwe"));
        assert!(idx.zones_at(&LatLon::new(9.2, 7.6)).is_empty());
    }
}
