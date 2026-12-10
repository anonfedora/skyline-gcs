//! UniFFI records/enums: the Kotlin-facing data model. Plain data, no references into Rust.

use core_proto::mission::{MissionItem, TransferState};
use core_proto::modes::FlightMode;
use core_proto::preflight::{CheckItem, Level};
use core_proto::vehicle::{Alert, Snapshot};

#[derive(uniffi::Record, Clone, Debug)]
pub struct VehicleSnapshot {
    pub connected: bool,
    pub armed: bool,
    pub mode: UiMode,
    pub mode_label: String,
    pub roll_deg: f32,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt_rel_m: f32,
    pub alt_msl_m: f32,
    pub ground_speed_ms: f32,
    pub climb_ms: f32,
    pub heading_deg: f32,
    pub throttle_pct: u16,
    pub battery_v: f32,
    pub battery_a: f32,
    pub battery_pct: i8,
    pub gps_fix: u8,
    pub satellites: u8,
    pub hdop: f32,
    pub ekf_ok: bool,
    pub home_lat: Option<f64>,
    pub home_lon: Option<f64>,
    pub distance_home_m: f32,
    pub mission_seq: u16,
    pub mission_total: u16,
    pub link_loss_pct: f32,
    pub rssi: u8,
    pub remote_rssi: u8,
    pub nearest_obstacle_m: f32,
    pub nearest_obstacle_bearing_deg: f32,
}

impl From<&Snapshot> for VehicleSnapshot {
    fn from(s: &Snapshot) -> Self {
        Self {
            connected: s.connected,
            armed: s.armed,
            mode: s.mode.into(),
            mode_label: s.mode.label().into(),
            roll_deg: s.roll_deg,
            pitch_deg: s.pitch_deg,
            yaw_deg: s.yaw_deg,
            lat: s.position.map(|p| p.lat),
            lon: s.position.map(|p| p.lon),
            alt_rel_m: s.alt_rel_m,
            alt_msl_m: s.alt_msl_m,
            ground_speed_ms: s.ground_speed_ms,
            climb_ms: s.climb_ms,
            heading_deg: s.heading_deg,
            throttle_pct: s.throttle_pct,
            battery_v: s.battery_v,
            battery_a: s.battery_a,
            battery_pct: s.battery_pct,
            gps_fix: s.gps_fix,
            satellites: s.satellites,
            hdop: s.hdop,
            ekf_ok: s.ekf_ok,
            home_lat: s.home.map(|p| p.lat),
            home_lon: s.home.map(|p| p.lon),
            distance_home_m: s.distance_home_m,
            mission_seq: s.mission_seq,
            mission_total: s.mission_total,
            link_loss_pct: s.link_loss_pct,
            rssi: s.rssi,
            remote_rssi: s.remote_rssi,
            nearest_obstacle_m: if s.nearest_obstacle_m.is_finite() { s.nearest_obstacle_m } else { -1.0 },
            nearest_obstacle_bearing_deg: s.nearest_obstacle_bearing_deg,
        }
    }
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiMode {
    Stabilize,
    AltHold,
    Loiter,
    PosHold,
    Guided,
    Auto,
    Rtl,
    SmartRtl,
    Land,
    Other,
}

impl From<FlightMode> for UiMode {
    fn from(m: FlightMode) -> Self {
        match m {
            FlightMode::Stabilize | FlightMode::Acro => UiMode::Stabilize,
            FlightMode::AltHold => UiMode::AltHold,
            FlightMode::Loiter => UiMode::Loiter,
            FlightMode::PosHold => UiMode::PosHold,
            FlightMode::Guided => UiMode::Guided,
            FlightMode::Auto => UiMode::Auto,
            FlightMode::Rtl => UiMode::Rtl,
            FlightMode::SmartRtl => UiMode::SmartRtl,
            FlightMode::Land => UiMode::Land,
            _ => UiMode::Other,
        }
    }
}

impl UiMode {
    pub fn to_mode(self) -> Option<FlightMode> {
        Some(match self {
            UiMode::Stabilize => FlightMode::Stabilize,
            UiMode::AltHold => FlightMode::AltHold,
            UiMode::Loiter => FlightMode::Loiter,
            UiMode::PosHold => FlightMode::PosHold,
            UiMode::Guided => FlightMode::Guided,
            UiMode::Auto => FlightMode::Auto,
            UiMode::Rtl => FlightMode::Rtl,
            UiMode::SmartRtl => FlightMode::SmartRtl,
            UiMode::Land => FlightMode::Land,
            UiMode::Other => return None,
        })
    }
}

#[derive(uniffi::Enum, Clone, Debug)]
pub enum UiAlert {
    LowBattery { pct: i8 },
    CriticalBattery { pct: i8 },
    GpsLost,
    GpsRecovered,
    Failsafe { text: String },
    ReturningHome,
    Landing,
    ObstacleNear { metres: f32, bearing_deg: f32 },
    LinkLost,
    LinkRestored,
    StatusText { severity: u8, text: String },
}

impl From<&Alert> for UiAlert {
    fn from(a: &Alert) -> Self {
        match a.clone() {
            Alert::LowBattery { pct } => UiAlert::LowBattery { pct },
            Alert::CriticalBattery { pct } => UiAlert::CriticalBattery { pct },
            Alert::GpsLost => UiAlert::GpsLost,
            Alert::GpsRecovered => UiAlert::GpsRecovered,
            Alert::Failsafe { text } => UiAlert::Failsafe { text },
            Alert::ReturningHome => UiAlert::ReturningHome,
            Alert::Landing => UiAlert::Landing,
            Alert::ObstacleNear { metres, bearing_deg } => UiAlert::ObstacleNear { metres, bearing_deg },
            Alert::LinkLost => UiAlert::LinkLost,
            Alert::LinkRestored => UiAlert::LinkRestored,
            Alert::StatusText { severity, text } => UiAlert::StatusText { severity, text },
        }
    }
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanKind {
    Mission,
    Fence,
    Rally,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct TransferStatus {
    pub kind: PlanKind,
    pub upload: bool,
    pub done: u16,
    pub total: u16,
    pub finished: bool,
    pub error: Option<String>,
}

impl TransferStatus {
    pub fn from(kind: PlanKind, upload: bool, s: &TransferState) -> Self {
        let (done, total, finished, error) = match s {
            TransferState::Idle => (0, 0, false, None),
            TransferState::InProgress { done, total } => (*done, *total, false, None),
            TransferState::Done => (0, 0, true, None),
            TransferState::Failed(e) => (0, 0, true, Some(e.clone())),
        };
        Self { kind, upload, done, total, finished, error }
    }
}

/// A mission item as the map editor sees it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PlanItem {
    pub command: u16,
    pub frame: u8,
    pub p1: f32,
    pub p2: f32,
    pub p3: f32,
    pub p4: f32,
    pub lat: f64,
    pub lon: f64,
    pub alt: f32,
}

impl From<&MissionItem> for PlanItem {
    fn from(i: &MissionItem) -> Self {
        let p = i.position().unwrap_or_default();
        Self {
            command: i.command as u16,
            frame: i.frame as u8,
            p1: i.params[0],
            p2: i.params[1],
            p3: i.params[2],
            p4: i.params[3],
            lat: p.lat,
            lon: p.lon,
            alt: i.z,
        }
    }
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct Check {
    pub id: String,
    pub label: String,
    /// 0 pass, 1 warn, 2 block
    pub level: u8,
    pub detail: String,
}

impl From<&CheckItem> for Check {
    fn from(c: &CheckItem) -> Self {
        Self {
            id: c.id.clone(),
            label: c.label.clone(),
            level: match c.level {
                Level::Pass => 0,
                Level::Warn => 1,
                Level::Block => 2,
            },
            detail: c.detail.clone(),
        }
    }
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct Issue {
    pub blocking: bool,
    pub item: Option<u32>,
    pub reason: String,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct ZoneRec {
    pub name: String,
    pub blocking: bool,
    /// Circle zones: centre + radius. Polygon zones: `polygon` non-empty, radius 0.
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
    pub polygon: Vec<LatLonRec>,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct LatLonRec {
    pub lat: f64,
    pub lon: f64,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct CameraRec {
    pub name: String,
    pub sensor_w_mm: f64,
    pub sensor_h_mm: f64,
    pub focal_mm: f64,
    pub image_w_px: u32,
    pub image_h_px: u32,
    pub min_interval_s: f64,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct SurveyRequest {
    pub polygon: Vec<LatLonRec>,
    pub alt_m: f64,
    pub speed_ms: f64,
    pub front_overlap: f64,
    pub side_overlap: f64,
    /// None = auto (along the longest edge)
    pub angle_deg: Option<f64>,
    pub camera: CameraRec,
    pub turnaround_m: f64,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct SurveyResult {
    pub waypoints: Vec<LatLonRec>,
    pub items: Vec<PlanItem>,
    pub line_spacing_m: f64,
    pub trigger_distance_m: f64,
    pub gsd_cm: f64,
    pub distance_m: f64,
    pub flight_time_s: f64,
    pub photo_count: u32,
    pub battery_count: u32,
    pub speed_ms: f64,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct ProfileSample {
    pub distance_m: f64,
    pub ground_msl_m: Option<f32>,
    pub planned_msl_m: f32,
    pub low: bool,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct TileJobRec {
    pub sw_lat: i32,
    pub sw_lon: i32,
    pub url: String,
    pub file_name: String,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct SimRender {
    pub t: f64,
    pub north: f64,
    pub east: f64,
    pub down: f64,
    pub qw: f64,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
    pub motors: Vec<f64>,
    pub armed: bool,
    pub crashed: bool,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct ScoreRec {
    pub points: u32,
    pub stars: u8,
    pub details: Vec<String>,
}

#[derive(uniffi::Enum, Clone, Copy, Debug)]
pub enum LessonKind {
    Hover,
    Square,
    FigureEight,
    PrecisionLanding,
    RtlInWind,
}

#[derive(uniffi::Enum, Clone, Copy, Debug)]
pub enum DrillKind {
    GpsLoss,
    LowBattery,
    LinkLoss,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct LogEntryRec {
    pub id: u16,
    pub size: u32,
    pub time_utc: u32,
}
