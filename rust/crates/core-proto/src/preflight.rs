//! Pre-flight checklist. Arming is blocked until every `Block` item passes.
//!
//! The permit requirement is a *policy input* ([`PermitPolicy`]) chosen from the link profile,
//! not an `if simulator` branch: simulated links pass `WarnOnly`, real links `Required`.

use serde::{Deserialize, Serialize};

use crate::params::{ARDUCOPTER_SAFETY_PARAMS, ParamCache};
use crate::vehicle::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Pass,
    Warn,
    Block,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckItem {
    pub id: String,
    pub label: String,
    pub level: Level,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermitPolicy {
    Required,
    WarnOnly,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreflightConfig {
    pub min_sats: u8,
    pub max_hdop: f32,
    pub min_battery_pct: i8,
    pub min_battery_v_per_cell: f32,
    pub cells: u8,
    pub permit_policy: PermitPolicy,
}

impl Default for PreflightConfig {
    fn default() -> Self {
        Self {
            min_sats: 8,
            max_hdop: 1.4,
            min_battery_pct: 80,
            min_battery_v_per_cell: 3.7,
            cells: 4,
            permit_policy: PermitPolicy::Required,
        }
    }
}

pub struct PreflightInput<'a> {
    pub snap: &'a Snapshot,
    pub params: &'a ParamCache,
    pub fence_uploaded: bool,
    pub permit_on_file: bool,
    pub link_loss_pct: f32,
}

fn item(id: &str, label: &str, ok: bool, fail_level: Level, detail: String) -> CheckItem {
    CheckItem { id: id.into(), label: label.into(), level: if ok { Level::Pass } else { fail_level }, detail }
}

pub fn evaluate(cfg: &PreflightConfig, i: &PreflightInput) -> Vec<CheckItem> {
    let s = i.snap;
    let mut out = vec![
        item(
            "link",
            "Telemetry link",
            s.connected && i.link_loss_pct < 20.0,
            Level::Block,
            format!("{}; loss {:.0}%", if s.connected { "connected" } else { "no heartbeat" }, i.link_loss_pct),
        ),
        item(
            "gps",
            "GPS 3D fix",
            s.gps_fix >= 3 && s.satellites >= cfg.min_sats,
            Level::Block,
            format!("fix {} with {} sats (need ≥{})", s.gps_fix, s.satellites, cfg.min_sats),
        ),
        item("hdop", "GPS accuracy (HDOP)", s.hdop <= cfg.max_hdop, Level::Block, format!("HDOP {:.1} (max {:.1})", s.hdop, cfg.max_hdop)),
        item(
            "ekf",
            "EKF / compass health",
            s.ekf_ok,
            Level::Block,
            "EKF attitude, velocity and absolute position good; compass variance OK".into(),
        ),
        item(
            "batt",
            "Battery charge",
            s.battery_pct >= cfg.min_battery_pct && s.battery_v >= cfg.min_battery_v_per_cell * cfg.cells as f32,
            Level::Block,
            format!("{}% at {:.2} V", s.battery_pct, s.battery_v),
        ),
        item("home", "Home position set", s.home.is_some(), Level::Block, "vehicle reported HOME_POSITION".into()),
        item(
            "fence",
            "Geofence uploaded to drone",
            i.fence_uploaded,
            Level::Block,
            "inclusion/exclusion zones on the flight controller".into(),
        ),
    ];

    if !i.params.complete() {
        out.push(item("params", "Onboard parameters downloaded", false, Level::Block, "waiting for full parameter list".into()));
    }
    for p in ARDUCOPTER_SAFETY_PARAMS {
        let v = i.params.get(p.id);
        let ok = v.map(p.ok).unwrap_or(false);
        out.push(item(
            &format!("param:{}", p.id),
            p.what,
            ok,
            Level::Block,
            match v {
                Some(v) => format!("{} = {}", p.id, v),
                None => format!("{} not reported", p.id),
            },
        ));
    }

    let permit_level = match cfg.permit_policy {
        PermitPolicy::Required => Level::Block,
        PermitPolicy::WarnOnly => Level::Warn,
    };
    out.push(item(
        "permit",
        "NCAA / ONSA permit on file",
        i.permit_on_file,
        permit_level,
        "permit reference stored for this flight".into(),
    ));
    out
}

pub fn can_arm(items: &[CheckItem]) -> bool {
    items.iter().all(|c| c.level != Level::Block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::LatLon;

    fn good_snap() -> Snapshot {
        Snapshot {
            connected: true,
            gps_fix: 3,
            satellites: 14,
            hdop: 0.8,
            ekf_ok: true,
            battery_pct: 100,
            battery_v: 16.6,
            home: Some(LatLon::new(9.0, 7.0)),
            ..Default::default()
        }
    }

    fn good_params() -> ParamCache {
        let mut p = ParamCache { expected_count: ARDUCOPTER_SAFETY_PARAMS.len() as u16, ..Default::default() };
        for (id, v) in [
            ("FS_THR_ENABLE", 1.0),
            ("FS_GCS_ENABLE", 1.0),
            ("BATT_FS_LOW_ACT", 2.0),
            ("BATT_FS_CRT_ACT", 1.0),
            ("FENCE_ENABLE", 1.0),
            ("FENCE_ALT_MAX", 120.0),
            ("FENCE_ACTION", 1.0),
            ("RTL_ALT", 1500.0),
        ] {
            p.values.insert(id.into(), v);
        }
        p
    }

    #[test]
    fn blocks_without_failsafes_and_permit_policy() {
        let snap = good_snap();
        let params = good_params();
        let mut cfg = PreflightConfig::default();
        let input = PreflightInput { snap: &snap, params: &params, fence_uploaded: true, permit_on_file: false, link_loss_pct: 1.0 };
        assert!(!can_arm(&evaluate(&cfg, &input)), "no permit on a real link blocks");
        cfg.permit_policy = PermitPolicy::WarnOnly;
        assert!(can_arm(&evaluate(&cfg, &input)), "simulated link: permit is a warning");

        let mut bad = good_params();
        bad.values.insert("FS_GCS_ENABLE".into(), 0.0);
        let input = PreflightInput { params: &bad, ..input };
        assert!(!can_arm(&evaluate(&cfg, &input)), "GCS failsafe disabled on drone blocks arming");
    }
}
