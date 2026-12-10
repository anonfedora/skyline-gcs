//! Geofence (inclusion/exclusion polygons and circles) and rally points, with conversion to and
//! from MAVLink fence mission items. The fence is enforced **on the drone** (FENCE_ENABLE,
//! FENCE_ACTION, FENCE_ALT_MAX); the app uses [`Geofence::check`] only for pre-upload
//! validation and on-map warnings.

use serde::{Deserialize, Serialize};

use crate::dialect::*;
use crate::geo::{LatLon, LocalFrame, point_in_polygon};
use crate::mission::MissionItem;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Zone {
    InclusionPolygon(Vec<LatLon>),
    ExclusionPolygon(Vec<LatLon>),
    InclusionCircle { center: LatLon, radius_m: f32 },
    ExclusionCircle { center: LatLon, radius_m: f32 },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Geofence {
    pub zones: Vec<Zone>,
    /// Altitude ceiling (m, relative to home). Written to FENCE_ALT_MAX.
    pub max_alt_m: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Breach {
    OutsideInclusion,
    InsideExclusion(usize),
    AboveCeiling { alt_m: f32, max_m: f32 },
}

impl Zone {
    fn contains(&self, p: &LatLon) -> bool {
        match self {
            Zone::InclusionPolygon(v) | Zone::ExclusionPolygon(v) => {
                let f = LocalFrame::new(v[0]);
                let poly: Vec<_> = v.iter().map(|q| f.to_ne(q)).collect();
                point_in_polygon(f.to_ne(p), &poly)
            }
            Zone::InclusionCircle { center, radius_m } | Zone::ExclusionCircle { center, radius_m } => {
                center.distance_m(p) <= *radius_m as f64
            }
        }
    }
    fn is_inclusion(&self) -> bool {
        matches!(self, Zone::InclusionPolygon(_) | Zone::InclusionCircle { .. })
    }
}

impl Geofence {
    pub fn check(&self, p: &LatLon, alt_rel_m: f32) -> Result<(), Breach> {
        if let Some(max) = self.max_alt_m
            && alt_rel_m > max
        {
            return Err(Breach::AboveCeiling { alt_m: alt_rel_m, max_m: max });
        }
        let incl: Vec<_> = self.zones.iter().filter(|z| z.is_inclusion()).collect();
        if !incl.is_empty() && !incl.iter().any(|z| z.contains(p)) {
            return Err(Breach::OutsideInclusion);
        }
        for (i, z) in self.zones.iter().enumerate() {
            if !z.is_inclusion() && z.contains(p) {
                return Err(Breach::InsideExclusion(i));
            }
        }
        Ok(())
    }

    /// Encode as MAV_MISSION_TYPE_FENCE items (ArduPilot/PX4 format).
    pub fn to_items(&self) -> Vec<MissionItem> {
        let mut out = vec![];
        for (group, z) in self.zones.iter().enumerate() {
            match z {
                Zone::InclusionPolygon(v) | Zone::ExclusionPolygon(v) => {
                    let cmd = if z.is_inclusion() {
                        MavCmd::MAV_CMD_NAV_FENCE_POLYGON_VERTEX_INCLUSION
                    } else {
                        MavCmd::MAV_CMD_NAV_FENCE_POLYGON_VERTEX_EXCLUSION
                    };
                    for p in v {
                        out.push(MissionItem::new(
                            cmd,
                            MavFrame::MAV_FRAME_GLOBAL,
                            [v.len() as f32, group as f32, 0.0, 0.0],
                            Some(*p),
                            0.0,
                        ));
                    }
                }
                Zone::InclusionCircle { center, radius_m } | Zone::ExclusionCircle { center, radius_m } => {
                    let cmd = if z.is_inclusion() {
                        MavCmd::MAV_CMD_NAV_FENCE_CIRCLE_INCLUSION
                    } else {
                        MavCmd::MAV_CMD_NAV_FENCE_CIRCLE_EXCLUSION
                    };
                    out.push(MissionItem::new(cmd, MavFrame::MAV_FRAME_GLOBAL, [*radius_m, group as f32, 0.0, 0.0], Some(*center), 0.0));
                }
            }
        }
        out
    }

    pub fn from_items(items: &[MissionItem]) -> Self {
        let mut zones = vec![];
        let mut i = 0;
        while i < items.len() {
            let it = &items[i];
            let p = it.position().unwrap_or_default();
            match it.command {
                MavCmd::MAV_CMD_NAV_FENCE_POLYGON_VERTEX_INCLUSION | MavCmd::MAV_CMD_NAV_FENCE_POLYGON_VERTEX_EXCLUSION => {
                    let n = (it.params[0] as usize).max(1);
                    let verts: Vec<_> = items[i..(i + n).min(items.len())].iter().filter_map(|x| x.position()).collect();
                    zones.push(if it.command == MavCmd::MAV_CMD_NAV_FENCE_POLYGON_VERTEX_INCLUSION {
                        Zone::InclusionPolygon(verts)
                    } else {
                        Zone::ExclusionPolygon(verts)
                    });
                    i += n;
                    continue;
                }
                MavCmd::MAV_CMD_NAV_FENCE_CIRCLE_INCLUSION => zones.push(Zone::InclusionCircle { center: p, radius_m: it.params[0] }),
                MavCmd::MAV_CMD_NAV_FENCE_CIRCLE_EXCLUSION => zones.push(Zone::ExclusionCircle { center: p, radius_m: it.params[0] }),
                _ => {}
            }
            i += 1;
        }
        Self { zones, max_alt_m: None }
    }
}

/// Rally (alternative landing) points.
pub fn rally_items(points: &[(LatLon, f32)]) -> Vec<MissionItem> {
    points
        .iter()
        .map(|(p, alt)| {
            MissionItem::new(MavCmd::MAV_CMD_NAV_RALLY_POINT, MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT, [0.0; 4], Some(*p), *alt)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breach_detection_and_roundtrip() {
        let h = LatLon::new(9.0, 7.0);
        let fence = Geofence {
            zones: vec![
                Zone::InclusionPolygon(vec![
                    h.offset(-200.0, -200.0),
                    h.offset(-200.0, 200.0),
                    h.offset(200.0, 200.0),
                    h.offset(200.0, -200.0),
                ]),
                Zone::ExclusionCircle { center: h.offset(100.0, 100.0), radius_m: 30.0 },
            ],
            max_alt_m: Some(120.0),
        };
        assert_eq!(fence.check(&h, 50.0), Ok(()));
        assert_eq!(fence.check(&h.offset(300.0, 0.0), 50.0), Err(Breach::OutsideInclusion));
        assert_eq!(fence.check(&h.offset(100.0, 100.0), 50.0), Err(Breach::InsideExclusion(1)));
        assert!(matches!(fence.check(&h, 130.0), Err(Breach::AboveCeiling { .. })));

        let items = fence.to_items();
        assert_eq!(items.len(), 5);
        let back = Geofence::from_items(&items);
        assert_eq!(back.zones.len(), 2);
        assert_eq!(back.check(&h.offset(300.0, 0.0), 0.0), Err(Breach::OutsideInclusion));
    }
}
