//! Runs every `sim-tests/scenarios/*.json` against the built-in simulator through real MAVLink.
//! The same files run against ArduPilot SITL via `sim-tests/sitl/run_scenarios.py` in CI, so
//! both vehicles must satisfy identical expectations. Checks use what the GCS sees over MAVLink
//! (telemetry snapshot), except `not_crashed`, which also consults simulator ground truth.

use std::path::PathBuf;

use core_proto::commands;
use core_proto::fence::{Geofence, Zone};
use core_proto::geo::LatLon;
use core_proto::mission::{MissionItem, MissionKind, TransferState};
use core_proto::modes::{Autopilot, FlightMode};
use core_sim::harness::Harness;
use core_sim::vehicle::SimConfig;
use serde_json::Value;

fn mode(name: &str) -> FlightMode {
    match name {
        "STABILIZE" => FlightMode::Stabilize,
        "ALT_HOLD" | "ALTHOLD" => FlightMode::AltHold,
        "LOITER" => FlightMode::Loiter,
        "GUIDED" => FlightMode::Guided,
        "AUTO" => FlightMode::Auto,
        "RTL" => FlightMode::Rtl,
        "LAND" => FlightMode::Land,
        "POSHOLD" => FlightMode::PosHold,
        other => panic!("unknown mode {other}"),
    }
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or_else(|| panic!("missing number '{k}' in {v}"))
}

fn mission(home: LatLon, spec: &[Value]) -> Vec<MissionItem> {
    let mut out = vec![MissionItem::home_placeholder(home)];
    for it in spec {
        out.push(match it["cmd"].as_str().unwrap() {
            "takeoff" => MissionItem::takeoff(f(it, "alt") as f32),
            "speed" => MissionItem::change_speed(f(it, "ms") as f32),
            "waypoint" => MissionItem::waypoint(
                home.offset(f(it, "north"), f(it, "east")),
                f(it, "alt") as f32,
                it.get("hold").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            ),
            "rtl" => MissionItem::rtl(),
            "land" => MissionItem::land(None),
            c => panic!("unknown mission cmd {c}"),
        });
    }
    out
}

fn dist_home(h: &Harness) -> f64 {
    h.state.snap.position.map(|p| p.distance_m(&h.v.world.home)).unwrap_or(f64::MAX)
}

fn run(path: &PathBuf) -> Result<(), String> {
    let sc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut h = Harness::new(SimConfig::default());
    let home = h.v.world.home;
    h.run(2.0); // let telemetry flow
    for step in sc["steps"].as_array().unwrap() {
        let ctx = format!("{} @ {step}", sc["name"]);
        if let Some(d) = step.get("do").and_then(Value::as_str) {
            match d {
                "mode" => h.set_mode(mode(step["mode"].as_str().unwrap())),
                "arm" => {
                    if !h.arm() {
                        return Err(format!("{ctx}: arm refused: {:?}", h.texts));
                    }
                }
                "takeoff" => h.takeoff(f(step, "alt") as f32),
                "upload" => {
                    let items = mission(home, sc["mission"].as_array().unwrap());
                    if h.upload(MissionKind::Mission, items) != TransferState::Done {
                        return Err(format!("{ctx}: mission upload failed"));
                    }
                }
                "upload_fence" => {
                    let r = f(&sc["fence"], "inclusion_circle_m") as f32;
                    let fence = Geofence { zones: vec![Zone::InclusionCircle { center: home, radius_m: r }], max_alt_m: None };
                    if h.upload(MissionKind::Fence, fence.to_items()) != TransferState::Done {
                        return Err(format!("{ctx}: fence upload failed"));
                    }
                }
                "mission_start" => h.send(&commands::mission_start(1)),
                "fly_to" => {
                    let p = home.offset(f(step, "north"), f(step, "east"));
                    h.send(&commands::fly_here(1, p.lat, p.lon, f(step, "alt") as f32));
                }
                "gcs_heartbeat" => h.gcs_heartbeat = step["on"].as_bool().unwrap(),
                "set_param" => h.send(&core_proto::params::set(1, step["name"].as_str().unwrap(), f(step, "value") as f32)),
                "sticks" => h.manual = Some((f(step, "x") as i16, f(step, "y") as i16, f(step, "z") as i16, f(step, "r") as i16)),
                "fault" => {
                    if step.get("gps").and_then(Value::as_bool) == Some(true) {
                        h.v.set_gps_fault(true);
                    }
                    if let Some(s) = step.get("battery_soc").and_then(Value::as_f64) {
                        h.v.set_battery_soc(s);
                    }
                }
                other => return Err(format!("{ctx}: unknown action {other}")),
            }
            h.run(0.2);
        } else if let Some(w) = step.get("wait").and_then(Value::as_str) {
            let timeout = step.get("timeout").and_then(Value::as_f64).unwrap_or(30.0);
            let ok = match w {
                "seconds" => {
                    h.run(f(step, "value"));
                    true
                }
                "alt_above" => {
                    let v = f(step, "value") as f32;
                    h.run_until(timeout, |h| h.state.snap.alt_rel_m > v)
                }
                "mode" => {
                    let m = mode(step["value"].as_str().unwrap());
                    h.run_until(timeout, |h| h.state.snap.mode == m)
                }
                "mode_in" => {
                    let ms: Vec<_> = step["values"].as_array().unwrap().iter().map(|v| mode(v.as_str().unwrap())).collect();
                    h.run_until(timeout, |h| ms.contains(&h.state.snap.mode))
                }
                "disarmed" => h.run_until(timeout, |h| !h.state.snap.armed),
                "reached" => {
                    let seq = f(step, "seq") as u16;
                    h.run_until(timeout, |h| h.v.fc.reached.contains(&seq) || h.state.snap.mission_seq > seq)
                }
                other => return Err(format!("{ctx}: unknown wait {other}")),
            };
            if !ok {
                return Err(format!(
                    "{ctx}: timed out (mode {:?}, alt {:.1}, armed {}, texts {:?})",
                    h.state.snap.mode, h.state.snap.alt_rel_m, h.state.snap.armed, h.texts
                ));
            }
        } else if let Some(a) = step.get("assert").and_then(Value::as_str) {
            let ok = match a {
                "alt_near" => (h.state.snap.alt_rel_m as f64 - f(step, "value")).abs() <= f(step, "tol"),
                "dist_home_below" => dist_home(&h) < f(step, "value"),
                "not_crashed" => h.v.phys.crashed.is_none() && !h.texts.iter().any(|t| t.starts_with("Crash")),
                other => return Err(format!("{ctx}: unknown assert {other}")),
            };
            if !ok {
                return Err(format!("{ctx}: assertion failed (alt {:.1}, dist {:.1})", h.state.snap.alt_rel_m, dist_home(&h)));
            }
        }
    }
    Ok(())
}

#[test]
fn all_scenarios_pass_on_builtin_simulator() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sim-tests/scenarios");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("scenario dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 6, "expected scenario files in {}", dir.display());
    let mut failures = vec![];
    for p in &files {
        match run(p) {
            Ok(()) => println!("PASS {}", p.file_name().unwrap().to_string_lossy()),
            Err(e) => {
                println!("FAIL {e}");
                failures.push(e)
            }
        }
    }
    assert!(failures.is_empty(), "{} scenario(s) failed:\n{}", failures.len(), failures.join("\n"));
    let _ = Autopilot::ArduCopter;
}
