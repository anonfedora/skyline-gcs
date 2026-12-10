//! 2D top-down debug view (Milestone 1): flies a scripted mission in the simulator through real
//! MAVLink and renders trajectory, waypoints, fence, obstacles and home to an SVG.
//!
//! ```sh
//! cargo run -p core-sim --example topdown --release -- out.svg
//! ```

use std::fmt::Write as _;

use core_proto::fence::{Geofence, Zone};
use core_proto::mission::{MissionItem, MissionKind, TransferState};
use core_proto::modes::FlightMode;
use core_sim::harness::Harness;
use core_sim::vehicle::SimConfig;
use core_sim::wind::WindConfig;
use core_sim::world::{ObstacleKind, World};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "topdown.svg".into());
    let cfg = SimConfig {
        world: World::training_field(),
        wind: WindConfig { speed_ms: 4.0, from_deg: 300.0, turbulence: 0.15 },
        ..Default::default()
    };
    let mut h = Harness::new(cfg);
    let home = h.v.world.home;
    let wps = [(40.0, 0.0), (40.0, 80.0), (-30.0, 80.0), (-30.0, 0.0)];
    let mut items = vec![MissionItem::home_placeholder(home), MissionItem::takeoff(20.0), MissionItem::change_speed(7.0)];
    items.extend(wps.iter().map(|(n, e)| MissionItem::waypoint(home.offset(*n, *e), 25.0, 0.0)));
    items.push(MissionItem::orbit(home.offset(5.0, 40.0), 30.0, 20.0, 1.0));
    items.push(MissionItem::rtl());
    let fence = Geofence { zones: vec![Zone::InclusionCircle { center: home, radius_m: 150.0 }], max_alt_m: None };
    assert_eq!(h.upload(MissionKind::Fence, fence.to_items()), TransferState::Done);
    assert_eq!(h.upload(MissionKind::Mission, items), TransferState::Done);
    h.set_mode(FlightMode::Loiter);
    assert!(h.arm(), "arm failed: {:?}", h.texts);
    h.set_mode(FlightMode::Auto);
    h.send(&core_proto::commands::mission_start(1));
    let landed = h.run_until(400.0, |h| !h.v.fc.armed);

    // ---- SVG (north up, east right; 1 px = 1 m, centred on home) ----
    let (w, hgt, s) = (420.0, 420.0, 1.4);
    let x = |e: f64| w / 2.0 + e * s;
    let y = |n: f64| hgt / 2.0 - n * s;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {hgt}" font-family="sans-serif" font-size="10"><rect width="100%" height="100%" fill="#0f1720"/>"##
    );
    let _ =
        write!(svg, r##"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="#f59e0b" stroke-dasharray="4 3"/>"##, x(0.0), y(0.0), 150.0 * s);
    for o in &h.v.world.obstacles {
        let c = match o.kind {
            ObstacleKind::Tree => "#16a34a",
            ObstacleKind::Building => "#64748b",
            ObstacleKind::Mast => "#ef4444",
        };
        let _ =
            write!(svg, r#"<circle cx="{}" cy="{}" r="{}" fill="{c}" opacity="0.8"/>"#, x(o.east), y(o.north), (o.radius_m * s).max(2.0));
    }
    let pts: String = h.trace.iter().map(|t| format!("{:.1},{:.1} ", x(t.pos[1]), y(t.pos[0]))).collect();
    let _ = write!(svg, r##"<polyline points="{pts}" fill="none" stroke="#38bdf8" stroke-width="1.5"/>"##);
    for (i, (n, e)) in wps.iter().enumerate() {
        let _ = write!(
            svg,
            r##"<circle cx="{}" cy="{}" r="4" fill="#fff"/><text x="{}" y="{}" fill="#fff">WP{}</text>"##,
            x(*e),
            y(*n),
            x(*e) + 6.0,
            y(*n) - 6.0,
            i + 1
        );
    }
    let _ = write!(svg, r##"<text x="{}" y="{}" fill="#facc15" text-anchor="middle">H</text>"##, x(0.0), y(0.0) + 4.0);
    let last = h.trace.last().copied().unwrap_or_default();
    let _ = write!(
        svg,
        r##"<text x="8" y="16" fill="#e2e8f0">Skyline sim · {:.0} s · landed={} · photos={} · final {:.1} m from home · crashed={}</text></svg>"##,
        h.v.time_s,
        landed,
        h.v.fc.photos,
        (last.pos[0].hypot(last.pos[1])),
        last.crashed
    );
    std::fs::write(&out, svg).expect("write svg");
    println!("wrote {out}: flight {:.0} s, landed={landed}, trace points={}", h.v.time_s, h.trace.len());
}
