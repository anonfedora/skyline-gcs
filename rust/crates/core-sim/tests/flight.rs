//! End-to-end simulator flights through real MAVLink bytes.

use core_proto::dialect::MavResult;
use core_proto::fence::{Geofence, Zone};
use core_proto::mission::{MissionItem, MissionKind, TransferState};
use core_proto::modes::FlightMode;
use core_sim::harness::Harness;
use core_sim::vehicle::SimConfig;
use core_sim::wind::WindConfig;
use core_sim::world::World;

fn guided_takeoff(h: &mut Harness, alt: f32) {
    h.set_mode(FlightMode::Guided);
    assert!(h.arm(), "arm failed: {:?}", h.texts);
    h.takeoff(alt);
    assert!(h.run_until(30.0, |h| (h.up() - alt as f64).abs() < 0.5), "never reached {alt} m; at {:.1}", h.up());
}

#[test]
fn takeoff_and_hover_holds_position() {
    let mut h = Harness::new(SimConfig::default());
    guided_takeoff(&mut h, 20.0);
    h.run(15.0);
    assert!((h.up() - 20.0).abs() < 1.0, "alt {:.2}", h.up());
    assert!(h.dist_home() < 2.0, "drift {:.2}", h.dist_home());
    assert!(h.state.snap.armed && h.state.snap.mode == FlightMode::Guided);
    assert!(h.acks.iter().all(|(_, r)| *r == MavResult::MAV_RESULT_ACCEPTED), "{:?}", h.acks);
}

#[test]
fn hover_in_gusty_wind() {
    let cfg = SimConfig { wind: WindConfig { speed_ms: 7.0, from_deg: 45.0, turbulence: 0.25 }, ..Default::default() };
    let mut h = Harness::new(cfg);
    guided_takeoff(&mut h, 15.0);
    // Gusts reach ~12 m/s here, so judge the RMS and worst-case drift over 40 s.
    let (mut sq, mut worst, mut n) = (0.0, 0.0f64, 0);
    for _ in 0..80 {
        h.run(0.5);
        let d = h.dist_home();
        sq += d * d;
        worst = worst.max(d);
        n += 1;
        assert!((h.up() - 15.0).abs() < 3.0, "alt {:.1}", h.up());
    }
    let rms = (sq / n as f64).sqrt();
    assert!(rms < 2.5 && worst < 8.0, "rms {rms:.2} worst {worst:.2}");
}

#[test]
fn auto_mission_then_rtl_lands_and_disarms() {
    let mut h = Harness::new(SimConfig::default());
    let home = h.v.world.home;
    let items = vec![
        MissionItem::home_placeholder(home),
        MissionItem::takeoff(15.0),
        MissionItem::change_speed(6.0),
        MissionItem::waypoint(home.offset(60.0, 0.0), 20.0, 1.0),
        MissionItem::waypoint(home.offset(60.0, 60.0), 20.0, 0.0),
        MissionItem::rtl(),
    ];
    assert_eq!(h.upload(MissionKind::Mission, items), TransferState::Done);
    h.set_mode(FlightMode::Loiter);
    assert!(h.arm());
    h.set_mode(FlightMode::Auto);
    h.send(&core_proto::commands::mission_start(1));
    assert!(h.run_until(60.0, |h| h.v.fc.reached.contains(&4)), "WP2 not reached; reached={:?} pos={:?}", h.v.fc.reached, h.v.phys.s.pos);
    assert!(h.run_until(120.0, |h| !h.v.fc.armed), "did not land+disarm; mode {:?} up {:.1}", h.v.fc.mode, h.up());
    assert!(h.dist_home() < 3.0, "landed {:.1} m from home", h.dist_home());
    assert!(h.v.phys.crashed.is_none());
    assert!(h.state.snap.mission_total == 6);
    assert!(h.texts.iter().any(|t| t.contains("Landed")));
}

#[test]
fn gcs_link_loss_triggers_rtl() {
    let mut h = Harness::new(SimConfig::default());
    guided_takeoff(&mut h, 10.0);
    h.send(&core_proto::commands::fly_here(1, h.v.world.home.offset(50.0, 0.0).lat, h.v.world.home.offset(50.0, 0.0).lon, 10.0));
    h.run(15.0);
    h.gcs_heartbeat = false; // phone loses link
    assert!(h.run_until(10.0, |h| h.v.fc.mode == FlightMode::Rtl), "no RTL after link loss");
    assert!(h.run_until(120.0, |h| !h.v.fc.armed));
    assert!(h.dist_home() < 3.0);
}

#[test]
fn low_battery_failsafe_rtl() {
    let mut h = Harness::new(SimConfig::default());
    guided_takeoff(&mut h, 10.0);
    h.v.set_battery_soc(0.06); // ~3.5 V/cell under load
    assert!(h.run_until(20.0, |h| matches!(h.v.fc.mode, FlightMode::Rtl | FlightMode::Land)), "batt {:.2} V", h.v.phys.battery.voltage);
    assert!(
        h.alerts
            .iter()
            .any(|a| matches!(a, core_proto::vehicle::Alert::LowBattery { .. } | core_proto::vehicle::Alert::CriticalBattery { .. }))
    );
}

#[test]
fn gps_loss_in_loiter_lands() {
    let mut h = Harness::new(SimConfig::default());
    guided_takeoff(&mut h, 12.0);
    h.set_mode(FlightMode::Loiter);
    h.manual = Some((0, 0, 500, 0));
    h.run(2.0);
    h.v.set_gps_fault(true);
    assert!(h.run_until(10.0, |h| h.v.fc.mode == FlightMode::Land), "mode {:?}", h.v.fc.mode);
    assert!(h.run_until(60.0, |h| !h.v.fc.armed));
    assert!(h.v.phys.crashed.is_none(), "{:?}", h.v.phys.crashed);
    assert!(h.alerts.contains(&core_proto::vehicle::Alert::GpsLost));
}

#[test]
fn polygon_fence_breach_rtl() {
    let mut h = Harness::new(SimConfig::default());
    let home = h.v.world.home;
    let fence = Geofence { zones: vec![Zone::InclusionCircle { center: home, radius_m: 40.0 }], max_alt_m: None };
    assert_eq!(h.upload(MissionKind::Fence, fence.to_items()), TransferState::Done);
    guided_takeoff(&mut h, 10.0);
    let tgt = home.offset(100.0, 0.0);
    h.send(&core_proto::commands::fly_here(1, tgt.lat, tgt.lon, 10.0));
    assert!(h.run_until(30.0, |h| h.v.fc.mode == FlightMode::Rtl), "no fence RTL; dist {:.1}", h.dist_home());
    assert!(h.dist_home() < 50.0);
}

#[test]
fn stabilize_sticks_climb_and_obstacle_proximity() {
    let mut h = Harness::new(SimConfig { world: World::training_field(), ..Default::default() });
    h.manual = Some((0, 0, 0, 0));
    h.run(0.5);
    assert!(h.arm(), "{:?}", h.texts);
    h.manual = Some((0, 0, 700, 0));
    h.run(2.0);
    assert!(h.up() > 3.0, "climbs on throttle: {:.1}", h.up());
    // AltHold: descend to tree height, then fly toward the tree line (60 m north).
    h.set_mode(FlightMode::AltHold);
    h.manual = Some((0, 0, 250, 0));
    assert!(h.run_until(20.0, |h| h.up() < 7.0), "alt {:.1}", h.up());
    h.manual = Some((0, 0, 500, 0));
    h.run(2.0);
    h.set_mode(FlightMode::Loiter);
    h.manual = Some((600, 0, 500, 0));
    let warned = h.run_until(20.0, |h| h.state.snap.nearest_obstacle_m < 10.0);
    assert!(warned, "no proximity data; pos {:?}", h.v.phys.s.pos);
}

#[test]
fn arming_refused_in_auto() {
    let mut h = Harness::new(SimConfig::default());
    h.set_mode(FlightMode::Auto);
    assert!(!h.arm());
    assert!(h.acks.iter().any(|(_, r)| *r == MavResult::MAV_RESULT_FAILED));
}
