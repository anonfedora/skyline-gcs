//! Pre-upload mission validation. Every issue carries a plain-language reason and the mission
//! item it refers to, so the UI can highlight it on the map. `Block` prevents upload.

use core_proto::dialect::{MavCmd, MavFrame};
use core_proto::fence::Geofence;
use core_proto::geo::LatLon;
use core_proto::mission::MissionItem;
use serde::{Deserialize, Serialize};

use crate::TerrainSampler;
use crate::energy::EnergyModel;
use crate::nofly::ZoneIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Warn,
    Block,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    pub item: Option<usize>,
    pub reason: String,
}

/// A tall structure (mast, tower, building) the user or a dataset marked on the map.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Structure {
    pub name: String,
    pub pos: LatLon,
    pub height_agl_m: f32,
    pub radius_m: f32,
}

pub struct ValidationInput<'a> {
    pub items: &'a [MissionItem],
    pub home: LatLon,
    pub home_elevation_m: Option<f32>,
    pub energy: &'a EnergyModel,
    pub battery_pct_now: f32,
    pub cruise_speed_ms: f32,
    pub max_distance_m: f64,
    pub altitude_ceiling_m: f32,
    pub min_terrain_clearance_m: f32,
    pub fence: Option<&'a Geofence>,
    pub zones: Option<&'a ZoneIndex>,
    pub terrain: Option<&'a dyn TerrainSampler>,
    pub structures: &'a [Structure],
    pub mass_kg: f64,
}

/// Altitude of an item above home, resolving terrain frames when terrain data is available.
fn alt_above_home(it: &MissionItem, i: &ValidationInput, p: &LatLon) -> Option<f32> {
    match it.frame {
        MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT => {
            let ground = i.terrain?.elevation_m(p)?;
            Some(ground + it.z - i.home_elevation_m?)
        }
        MavFrame::MAV_FRAME_GLOBAL => Some(it.z - i.home_elevation_m?),
        _ => Some(it.z),
    }
}

pub fn validate(i: &ValidationInput) -> Vec<Issue> {
    let mut out = vec![];
    let push = |out: &mut Vec<Issue>, s, item, r: String| out.push(Issue { severity: s, item, reason: r });

    if i.items.is_empty() {
        push(&mut out, Severity::Block, None, "mission is empty".into());
        return out;
    }
    if !i.items.iter().any(|it| matches!(it.command, MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH | MavCmd::MAV_CMD_NAV_LAND)) {
        push(&mut out, Severity::Warn, None, "mission does not end with RTL or LAND; the drone will hover at the last waypoint".into());
    }

    let mut prev = i.home;
    let mut prev_alt = 0.0f32;
    let mut path_m = 0.0;
    let mut climb_m = 0.0f64;
    let mut hover_s = 0.0f64;
    let mut speed = i.cruise_speed_ms.max(1.0);

    for (idx, it) in i.items.iter().enumerate().skip(1) {
        if it.command == MavCmd::MAV_CMD_DO_CHANGE_SPEED && it.params[1] > 0.0 {
            speed = it.params[1];
        }
        if it.command == MavCmd::MAV_CMD_NAV_TAKEOFF {
            climb_m += it.z as f64;
            prev_alt = it.z;
        }
        if it.command == MavCmd::MAV_CMD_NAV_WAYPOINT && it.params[0] > 0.0 {
            hover_s += it.params[0] as f64;
        }
        let Some(p) = it.position() else { continue };
        if !it.is_nav_with_position() {
            continue;
        }
        let leg = prev.distance_m(&p);
        path_m += leg;
        let alt = alt_above_home(it, i, &p);

        let dist_home = i.home.distance_m(&p);
        if dist_home > i.max_distance_m {
            push(
                &mut out,
                Severity::Block,
                Some(idx),
                format!("waypoint is {:.0} m from home; limit is {:.0} m (keep visual line of sight)", dist_home, i.max_distance_m),
            );
        }
        match alt {
            Some(a) if a > i.altitude_ceiling_m => {
                push(&mut out, Severity::Block, Some(idx), format!("altitude {:.0} m exceeds the {:.0} m ceiling", a, i.altitude_ceiling_m))
            }
            None => push(
                &mut out,
                Severity::Warn,
                Some(idx),
                "terrain-relative altitude cannot be checked: download terrain for this area".into(),
            ),
            _ => {}
        }
        if let Some(a) = alt {
            climb_m += (a - prev_alt).max(0.0) as f64;
            prev_alt = a;
        }

        // Terrain clearance sampled along the leg every 30 m.
        if let (Some(t), Some(home_elev), Some(a1)) = (i.terrain, i.home_elevation_m, alt) {
            let n = (leg / 30.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                let f = k as f64 / n as f64;
                let q = LatLon::new(prev.lat + (p.lat - prev.lat) * f, prev.lon + (p.lon - prev.lon) * f);
                if let Some(g) = t.elevation_m(&q) {
                    let clearance = home_elev + a1 - g;
                    if clearance < i.min_terrain_clearance_m {
                        push(
                            &mut out,
                            Severity::Block,
                            Some(idx),
                            format!(
                                "only {:.0} m above terrain on the leg to this waypoint (minimum {:.0} m)",
                                clearance, i.min_terrain_clearance_m
                            ),
                        );
                        break;
                    }
                }
            }
        }

        for s in i.structures {
            let d = core_proto::geo::point_segment_distance(
                core_proto::geo::LocalFrame::new(prev).to_ne(&s.pos),
                (0.0, 0.0),
                core_proto::geo::LocalFrame::new(prev).to_ne(&p),
            );
            if d < s.radius_m as f64 + 15.0 && alt.unwrap_or(0.0) < s.height_agl_m + 10.0 {
                push(&mut out, Severity::Warn, Some(idx), format!("passes within {:.0} m of {} ({:.0} m tall)", d, s.name, s.height_agl_m));
            }
        }

        if let Some(f) = i.fence
            && let Err(b) = f.check(&p, alt.unwrap_or(0.0))
        {
            push(&mut out, Severity::Block, Some(idx), format!("outside the geofence: {b:?}"));
        }
        if let Some(z) = i.zones {
            for zone in z.zones_at(&p) {
                let sev = if zone.blocking { Severity::Block } else { Severity::Warn };
                push(&mut out, sev, Some(idx), format!("inside restricted zone: {}", zone.name));
            }
        }
        prev = p;
    }
    path_m += prev.distance_m(&i.home); // return leg

    let cruise_s = path_m / speed as f64;
    let need_wh = i.energy.energy_wh(cruise_s, hover_s, climb_m, i.mass_kg);
    let have_wh = i.energy.usable_wh() * (i.battery_pct_now as f64 / 100.0);
    if need_wh > have_wh {
        push(
            &mut out,
            Severity::Block,
            None,
            format!("needs about {:.0} Wh but only {:.0} Wh is usable at {:.0}% battery", need_wh, have_wh, i.battery_pct_now),
        );
    } else if need_wh > have_wh * 0.8 {
        push(&mut out, Severity::Warn, None, format!("uses {:.0}% of usable battery; little reserve for wind", need_wh / have_wh * 100.0));
    }
    out
}

pub fn blocks(issues: &[Issue]) -> bool {
    issues.iter().any(|i| i.severity == Severity::Block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nofly::{RestrictedZone, Shape, ZoneSource};
    use crate::patterns::wrap;

    struct Hill;
    impl TerrainSampler for Hill {
        fn elevation_m(&self, p: &LatLon) -> Option<f32> {
            // 60 m hill 400 m north of origin
            let d = LatLon::new(9.0, 7.0).offset(400.0, 0.0).distance_m(p);
            Some(500.0 + if d < 50.0 { 60.0 } else { 0.0 })
        }
    }

    fn base<'a>(items: &'a [MissionItem], e: &'a EnergyModel) -> ValidationInput<'a> {
        ValidationInput {
            items,
            home: LatLon::new(9.0, 7.0),
            home_elevation_m: Some(500.0),
            energy: e,
            battery_pct_now: 100.0,
            cruise_speed_ms: 8.0,
            max_distance_m: 1500.0,
            altitude_ceiling_m: 122.0,
            min_terrain_clearance_m: 20.0,
            fence: None,
            zones: None,
            terrain: None,
            structures: &[],
            mass_kg: 1.5,
        }
    }

    #[test]
    fn ok_mission_passes() {
        let h = LatLon::new(9.0, 7.0);
        let items = wrap(h, 30.0, vec![MissionItem::waypoint(h.offset(200.0, 0.0), 40.0, 0.0)]);
        let e = EnergyModel::default();
        assert!(!blocks(&validate(&base(&items, &e))));
    }

    #[test]
    fn ceiling_distance_terrain_zone_battery() {
        let h = LatLon::new(9.0, 7.0);
        let items = wrap(
            h,
            30.0,
            vec![
                MissionItem::waypoint(h.offset(800.0, 0.0), 70.0, 0.0), // crosses hill: 570-560 = 10 m clearance
                MissionItem::waypoint(h.offset(2000.0, 0.0), 150.0, 0.0), // too far + too high
            ],
        );
        let e = EnergyModel::default();
        let zones = ZoneIndex::new(vec![RestrictedZone {
            name: "Test airport".into(),
            shape: Shape::Circle { center: h.offset(2000.0, 0.0), radius_m: 300.0 },
            source: ZoneSource::User,
            blocking: true,
        }]);
        let mut inp = base(&items, &e);
        inp.terrain = Some(&Hill);
        inp.zones = Some(&zones);
        inp.battery_pct_now = 5.0;
        let issues = validate(&inp);
        let text: Vec<_> = issues.iter().map(|i| i.reason.as_str()).collect();
        assert!(text.iter().any(|t| t.contains("above terrain")), "{text:?}");
        assert!(text.iter().any(|t| t.contains("ceiling")));
        assert!(text.iter().any(|t| t.contains("from home")));
        assert!(text.iter().any(|t| t.contains("restricted zone")));
        assert!(text.iter().any(|t| t.contains("Wh")));
        assert!(blocks(&issues));
    }
}
