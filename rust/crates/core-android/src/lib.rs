//! `core-android`: the only crate Kotlin sees.
//!
//! * **UniFFI** (control plane): [`GcsCore`] — connect, commands, missions, validation, terrain,
//!   simulator, training, logs. Called a few times per second at most.
//! * **Raw JNI** (hot paths, [`jni_hot`]): stick input every display frame, USB/Bluetooth bytes,
//!   simulator render state for the 3D view — no allocation, no serialization.
//!
//! The UI never branches on "simulator": `connect_sim` just opens an internal link and starts a
//! `SimVehicle` on the other end; everything else is identical to a real drone.

uniffi::setup_scaffolding!();

pub mod api;
pub mod dji_shim;
pub mod jni_hot;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use api::*;
use core_link::bridge::{BridgeHandle, byte_bridge};
use core_link::replay::{ReplayControl, open_replay};
use core_link::session::{self, SessionCmd, SessionHandle, SessionListener};
use core_link::tcp::TcpLink;
use core_link::udp::UdpLink;
use core_link::{BufPool, Link, LinkIo, LinkKind, internal_pair};
use core_mission::energy::EnergyModel;
use core_mission::nofly::ZoneIndex;
use core_mission::survey::{self, Camera, SurveyParams};
use core_mission::validate::{self, Severity, ValidationInput};
use core_proto::codec::signing_key_from_passphrase;
use core_proto::commands;
use core_proto::fence::Geofence;
use core_proto::geo::LatLon;
use core_proto::logs::LogEntry;
use core_proto::mission::{MissionItem, MissionKind, TransferState};
use core_proto::preflight::{self, PermitPolicy, PreflightConfig, PreflightInput};
use core_proto::streams;
use core_proto::vehicle::{Alert, Snapshot};
use core_sim::runner::{SimControl, SimRunner};
use core_sim::training::{Evaluator, Lesson};
use core_sim::vehicle::SimConfig;
use core_sim::wind::WindConfig;
use core_terrain::TerrainSet;
use core_terrain::ardupilot::ArduPilotTerrain;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum GcsError {
    #[error("not connected")]
    NotConnected,
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Invalid(String),
}

impl From<std::io::Error> for GcsError {
    fn from(e: std::io::Error) -> Self {
        GcsError::Io(e.to_string())
    }
}

/// Implemented in Kotlin. Called from Rust threads; Kotlin must hop to the main thread itself.
#[uniffi::export(with_foreign)]
pub trait GcsListener: Send + Sync {
    /// ≤ 30 Hz, only when something changed.
    fn on_snapshot(&self, snapshot: VehicleSnapshot);
    fn on_alert(&self, alert: UiAlert);
    fn on_transfer(&self, status: TransferStatus);
    fn on_log_list(&self, entries: Vec<LogEntryRec>);
    fn on_log_progress(&self, id: u16, received: u32, total: u32, done: bool);
    fn on_video_stream(&self, name: String, uri: String, h265: bool);
}

struct ListenerBridge {
    inner: Mutex<Option<Arc<dyn GcsListener>>>,
}

impl ListenerBridge {
    fn get(&self) -> Option<Arc<dyn GcsListener>> {
        self.inner.lock().ok()?.clone()
    }
}

impl SessionListener for ListenerBridge {
    fn on_snapshot(&self, s: &Snapshot) {
        if let Some(l) = self.get() {
            l.on_snapshot(s.into());
        }
    }
    fn on_alert(&self, a: &Alert) {
        if let Some(l) = self.get() {
            l.on_alert(a.into());
        }
    }
    fn on_transfer(&self, kind: MissionKind, upload: bool, state: &TransferState) {
        let k = match kind {
            MissionKind::Mission => PlanKind::Mission,
            MissionKind::Fence => PlanKind::Fence,
            MissionKind::Rally => PlanKind::Rally,
        };
        if let Some(l) = self.get() {
            l.on_transfer(TransferStatus::from(k, upload, state));
        }
    }
    fn on_log_list(&self, e: &[LogEntry]) {
        if let Some(l) = self.get() {
            l.on_log_list(e.iter().map(|x| LogEntryRec { id: x.id, size: x.size, time_utc: x.time_utc }).collect());
        }
    }
    fn on_log_progress(&self, id: u16, received: u32, total: u32, done: bool) {
        if let Some(l) = self.get() {
            l.on_log_progress(id, received, total, done);
        }
    }
    fn on_video_stream(&self, name: &str, uri: &str, h265: bool) {
        if let Some(l) = self.get() {
            l.on_video_stream(name.into(), uri.into(), h265);
        }
    }
}

struct Connection {
    session: SessionHandle,
    sim: Option<SimRunner>,
    bridge: Option<Arc<BridgeHandle>>,
    replay: Option<ReplayControl>,
}

#[derive(uniffi::Object)]
pub struct GcsCore {
    rt: tokio::runtime::Runtime,
    listener: Arc<ListenerBridge>,
    conn: Mutex<Option<Connection>>,
    terrain: TerrainSet,
    zones: Mutex<ZoneIndex>,
    energy: Mutex<EnergyModel>,
    lesson: Mutex<Option<Evaluator>>,
    #[allow(dead_code)]
    data_dir: PathBuf,
}

fn to_ll(v: &[LatLonRec]) -> Vec<LatLon> {
    v.iter().map(|p| LatLon::new(p.lat, p.lon)).collect()
}

#[uniffi::export]
impl GcsCore {
    /// `data_dir`: app-private files dir (terrain tiles, logs).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Arc<Self> {
        #[cfg(target_os = "android")]
        android_logger::init_once(android_logger::Config::default().with_tag("skyline-core").with_max_level(log::LevelFilter::Info));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2) // small phones: two Rust I/O threads are plenty
            .thread_name("gcs-io")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let dir = PathBuf::from(&data_dir);
        let _ = std::fs::create_dir_all(dir.join("terrain"));
        Arc::new(Self {
            rt,
            listener: Arc::new(ListenerBridge { inner: Mutex::new(None) }),
            conn: Mutex::new(None),
            terrain: TerrainSet::with_dir(dir.join("terrain")),
            zones: Mutex::new(ZoneIndex::default()),
            energy: Mutex::new(EnergyModel::default()),
            lesson: Mutex::new(None),
            data_dir: dir,
        })
    }

    pub fn set_listener(&self, listener: Arc<dyn GcsListener>) {
        *self.listener.inner.lock().unwrap() = Some(listener);
    }

    // ------------------------------------------------------------ connections

    pub fn connect_udp(&self, port: u16) -> Result<(), GcsError> {
        self.open(Box::new(UdpLink::server(port)))
    }

    pub fn connect_udp_client(&self, host: String, port: u16) -> Result<(), GcsError> {
        let addr = format!("{host}:{port}").parse().map_err(|e| GcsError::Invalid(format!("{e}")))?;
        self.open(Box::new(UdpLink::client(addr)))
    }

    pub fn connect_tcp(&self, host: String, port: u16) -> Result<(), GcsError> {
        let addr = format!("{host}:{port}").parse().map_err(|e| GcsError::Invalid(format!("{e}")))?;
        self.open(Box::new(TcpLink { addr }))
    }

    /// USB serial / Bluetooth SPP. Returns a JNI handle for the Kotlin I/O threads
    /// (`NativeBridge.pushSerial/popSerial`), released by `disconnect`.
    pub fn connect_bridge(&self, bluetooth: bool) -> u64 {
        let kind = if bluetooth { LinkKind::BluetoothSpp } else { LinkKind::UsbSerial };
        let (h, io) = byte_bridge(kind);
        let h = Arc::new(h);
        self.start_session(io, None, Some(h.clone()), None);
        Arc::as_ptr(&h) as u64
    }

    /// Built-in simulator. `training_field` adds trees/building/mast for proximity practice.
    /// `home_lat`/`home_lon`, when given (e.g. the phone's current GPS fix), replace the
    /// default Abuja home so the simulated vehicle takes off from where the pilot actually is.
    pub fn connect_sim(&self, training_field: bool, wind_ms: f64, wind_from_deg: f64, turbulence: f64, home_lat: Option<f64>, home_lon: Option<f64>) {
        let (gcs, veh) = internal_pair(256);
        let mut cfg = SimConfig { wind: WindConfig { speed_ms: wind_ms, from_deg: wind_from_deg, turbulence }, ..Default::default() };
        if training_field {
            cfg.world = core_sim::world::World::training_field();
        }
        if let (Some(lat), Some(lon)) = (home_lat, home_lon) {
            cfg.world.home = core_proto::geo::LatLon::new(lat, lon);
        }
        let sim = SimRunner::start(cfg, veh);
        self.start_session(gcs, Some(sim), None, None);
    }

    /// Replay a `.tlog` through the normal pipeline. Returns duration in seconds.
    pub fn connect_replay(&self, path: String) -> Result<f64, GcsError> {
        let ctl = ReplayControl::default();
        let _g = self.rt.enter();
        let (io, dur) = open_replay(std::path::Path::new(&path), ctl.clone())?;
        self.start_session(io, None, None, Some(ctl));
        Ok(dur as f64 / 1e6)
    }

    pub fn replay_control(&self, speed: f64, seek_fraction: Option<f64>) {
        if let Some(c) = self.conn.lock().unwrap().as_ref().and_then(|c| c.replay.clone()) {
            c.speed_x100.store((speed * 100.0).clamp(0.0, 1600.0) as u32, std::sync::atomic::Ordering::Relaxed);
            if let Some(f) = seek_fraction {
                c.seek_permille.store((f.clamp(0.0, 1.0) * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    pub fn disconnect(&self) {
        if let Some(mut c) = self.conn.lock().unwrap().take() {
            let _ = c.session.cmd.try_send(SessionCmd::Shutdown);
            if let Some(s) = c.sim.as_mut() {
                s.stop();
            }
        }
    }

    pub fn is_simulated(&self) -> bool {
        self.with(|s| s.shared.kind.is_simulated()).unwrap_or(false)
    }

    pub fn snapshot(&self) -> Option<VehicleSnapshot> {
        self.with(|s| (&s.snapshot()).into())
    }

    /// JNI handle for the stick hot path (`NativeBridge.setSticks`). Valid until disconnect.
    pub fn sticks_handle(&self) -> u64 {
        self.with(|s| Arc::as_ptr(&s.shared) as u64).unwrap_or(0)
    }

    /// JNI handle for the simulator render buffer (`NativeBridge.fillRender`), 0 if not simulating.
    pub fn render_handle(&self) -> u64 {
        self.conn.lock().unwrap().as_ref().and_then(|c| c.sim.as_ref().map(|s| Arc::as_ptr(&s.render) as u64)).unwrap_or(0)
    }

    pub fn set_manual_enabled(&self, on: bool) {
        self.with(|s| s.shared.manual.set_enabled(on));
    }

    pub fn set_signing_passphrase(&self, passphrase: Option<String>) {
        let key = passphrase.map(|p| signing_key_from_passphrase(&p));
        self.cmd(SessionCmd::SetSigning(key));
    }

    /// Weak link: halve stream rates to save bandwidth.
    pub fn set_low_bandwidth(&self, on: bool) {
        let plan = streams::plan_for_link(if on { 100.0 } else { 0.0 });
        self.cmd(SessionCmd::SetStreamPlan(plan));
    }

    // ------------------------------------------------------------ commands

    pub fn arm(&self) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::arm(t))
    }

    pub fn disarm(&self) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::disarm(t))
    }

    /// Emergency motor stop in the air. The UI requires hold-to-confirm before calling this.
    pub fn force_disarm(&self) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::force_disarm(t))
    }

    pub fn takeoff(&self, alt_m: f32) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::takeoff(t, alt_m))
    }

    pub fn set_mode(&self, mode: UiMode) -> Result<(), GcsError> {
        let t = self.target()?;
        let ap = self.with(|s| s.snapshot().autopilot).ok_or(GcsError::NotConnected)?;
        let m = mode.to_mode().and_then(|m| commands::set_mode(t, ap, m)).ok_or_else(|| GcsError::Invalid("mode not available".into()))?;
        self.send(m)
    }

    pub fn rtl(&self) -> Result<(), GcsError> {
        self.set_mode(UiMode::Rtl)
    }

    pub fn land(&self) -> Result<(), GcsError> {
        self.set_mode(UiMode::Land)
    }

    pub fn fly_here(&self, lat: f64, lon: f64, alt_m: f32) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::fly_here(t, lat, lon, alt_m))
    }

    pub fn mission_start(&self) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(commands::mission_start(t))
    }

    pub fn param(&self, name: String) -> Option<f32> {
        self.with(|s| s.shared.params.lock().ok()?.get(&name)).flatten()
    }

    pub fn set_param(&self, name: String, value: f32) -> Result<(), GcsError> {
        let t = self.target()?;
        self.send(core_proto::params::set(t, &name, value))
    }

    // ------------------------------------------------------------ planning

    pub fn upload_plan(&self, kind: PlanKind, items: Vec<PlanItem>) -> Result<(), GcsError> {
        let items = items.iter().map(plan_to_item).collect::<Result<Vec<_>, _>>()?;
        let k = match kind {
            PlanKind::Mission => MissionKind::Mission,
            PlanKind::Fence => MissionKind::Fence,
            PlanKind::Rally => MissionKind::Rally,
        };
        self.cmd(SessionCmd::Upload(k, items));
        Ok(())
    }

    pub fn download_plan(&self, kind: PlanKind) {
        let k = match kind {
            PlanKind::Mission => MissionKind::Mission,
            PlanKind::Fence => MissionKind::Fence,
            PlanKind::Rally => MissionKind::Rally,
        };
        self.cmd(SessionCmd::Download(k));
    }

    pub fn survey(&self, req: SurveyRequest) -> Result<SurveyResult, GcsError> {
        let poly = to_ll(&req.polygon);
        let c = req.camera;
        let p = SurveyParams {
            angle_deg: req.angle_deg.unwrap_or_else(|| survey::best_angle(&poly)),
            polygon: poly,
            alt_m: req.alt_m,
            speed_ms: req.speed_ms,
            front_overlap: req.front_overlap,
            side_overlap: req.side_overlap,
            camera: Camera {
                name: c.name,
                sensor_w_mm: c.sensor_w_mm,
                sensor_h_mm: c.sensor_h_mm,
                focal_mm: c.focal_mm,
                image_w_px: c.image_w_px,
                image_h_px: c.image_h_px,
                min_interval_s: c.min_interval_s,
            },
            turnaround_m: req.turnaround_m,
        };
        let e = self.energy.lock().unwrap().clone();
        let r = survey::generate(&p, &e).map_err(GcsError::Invalid)?;
        Ok(SurveyResult {
            waypoints: r.waypoints.iter().map(|w| LatLonRec { lat: w.lat, lon: w.lon }).collect(),
            items: r.items.iter().map(PlanItem::from).collect(),
            line_spacing_m: r.line_spacing_m,
            trigger_distance_m: r.trigger_distance_m,
            gsd_cm: r.gsd_cm,
            distance_m: r.distance_m,
            flight_time_s: r.flight_time_s,
            photo_count: r.photo_count,
            battery_count: r.battery_count,
            speed_ms: r.speed_ms,
        })
    }

    pub fn orbit(&self, center: LatLonRec, alt_m: f32, radius_m: f32, turns: f32) -> Vec<PlanItem> {
        core_mission::patterns::orbit(LatLon::new(center.lat, center.lon), alt_m, radius_m, turns).iter().map(PlanItem::from).collect()
    }

    pub fn corridor(&self, path: Vec<LatLonRec>, alt_m: f32, spacing_m: f64, passes: u32) -> Vec<PlanItem> {
        core_mission::patterns::corridor(&to_ll(&path), alt_m, spacing_m, passes as usize).iter().map(PlanItem::from).collect()
    }

    pub fn waypoint(&self, lat: f64, lon: f64, alt_m: f32, hold_s: f32) -> PlanItem {
        PlanItem::from(&MissionItem::waypoint(LatLon::new(lat, lon), alt_m, hold_s))
    }

    /// Home placeholder + take-off + body + RTL.
    pub fn wrap_mission(&self, home: LatLonRec, takeoff_alt_m: f32, body: Vec<PlanItem>) -> Result<Vec<PlanItem>, GcsError> {
        let b = body.iter().map(plan_to_item).collect::<Result<Vec<_>, _>>()?;
        Ok(core_mission::patterns::wrap(LatLon::new(home.lat, home.lon), takeoff_alt_m, b).iter().map(PlanItem::from).collect())
    }

    /// Terrain-following version of a waypoint list (TERRAIN frame: needs TERRAIN_DATA onboard).
    pub fn terrain_follow(&self, waypoints: Vec<LatLonRec>, agl_m: f32) -> Vec<PlanItem> {
        core_terrain::follow::terrain_frame_items(&to_ll(&waypoints), agl_m).iter().map(PlanItem::from).collect()
    }

    pub fn fence_items(&self, inclusion: Vec<LatLonRec>, exclusions: Vec<LatLonRec>, exclusion_radius_m: f32) -> Vec<PlanItem> {
        use core_proto::fence::Zone;
        let mut zones = vec![];
        if inclusion.len() >= 3 {
            zones.push(Zone::InclusionPolygon(to_ll(&inclusion)));
        }
        for c in exclusions {
            zones.push(Zone::ExclusionCircle { center: LatLon::new(c.lat, c.lon), radius_m: exclusion_radius_m });
        }
        Geofence { zones, max_alt_m: None }.to_items().iter().map(PlanItem::from).collect()
    }

    /// Validates a mission against battery, distance, ceiling, terrain, fence and no-fly zones.
    pub fn validate_plan(
        &self,
        items: Vec<PlanItem>,
        max_distance_m: f64,
        ceiling_m: f32,
        min_clearance_m: f32,
    ) -> Result<Vec<Issue>, GcsError> {
        let items = items.iter().map(plan_to_item).collect::<Result<Vec<_>, _>>()?;
        let snap = self.with(|s| s.snapshot()).unwrap_or_default();
        let home =
            snap.home.or_else(|| items.first().and_then(|i| i.position())).ok_or_else(|| GcsError::Invalid("no home position".into()))?;
        let fence = self.with(|s| Geofence::from_items(&s.shared.missions.lock().unwrap().fence));
        let zones = self.zones.lock().unwrap();
        let energy = self.energy.lock().unwrap().clone();
        let input = ValidationInput {
            items: &items,
            home,
            home_elevation_m: self.terrain.elevation(&home),
            energy: &energy,
            battery_pct_now: if snap.battery_pct >= 0 { snap.battery_pct as f32 } else { 100.0 },
            cruise_speed_ms: 8.0,
            max_distance_m,
            altitude_ceiling_m: ceiling_m,
            min_terrain_clearance_m: min_clearance_m,
            fence: fence.as_ref().filter(|f| !f.zones.is_empty()),
            zones: Some(&zones),
            terrain: Some(&self.terrain),
            structures: &[],
            mass_kg: 1.5,
        };
        Ok(validate::validate(&input)
            .into_iter()
            .map(|i| Issue { blocking: i.severity == Severity::Block, item: i.item.map(|x| x as u32), reason: i.reason })
            .collect())
    }

    pub fn preflight(&self, permit_on_file: bool) -> Vec<Check> {
        let Some(h) = self.handle() else { return vec![] };
        let snap = h.snapshot();
        let params = h.shared.params.lock().unwrap().clone();
        let fence_uploaded = h.shared.missions.lock().unwrap().fence_uploaded;
        let loss = h.shared.quality.lock().map(|q| q.loss_pct()).unwrap_or(0.0);
        let cfg = PreflightConfig {
            permit_policy: if h.shared.kind.is_simulated() { PermitPolicy::WarnOnly } else { PermitPolicy::Required },
            ..Default::default()
        };
        let input = PreflightInput { snap: &snap, params: &params, fence_uploaded, permit_on_file, link_loss_pct: loss };
        preflight::evaluate(&cfg, &input).iter().map(Check::from).collect()
    }

    // ------------------------------------------------------------ no-fly zones

    /// Load OurAirports airports.csv for the given ISO countries (e.g. ["NG"]). Returns zone count.
    pub fn load_airports(&self, csv_path: String, countries: Vec<String>) -> Result<u32, GcsError> {
        let csv = std::fs::read_to_string(csv_path)?;
        let c: Vec<&str> = countries.iter().map(|s| s.as_str()).collect();
        let zones = core_mission::nofly::parse_ourairports(&csv, &c);
        let mut idx = self.zones.lock().unwrap();
        for z in zones {
            idx.add(z);
        }
        Ok(idx.len() as u32)
    }

    pub fn add_restricted_circle(&self, name: String, lat: f64, lon: f64, radius_m: f64, blocking: bool) {
        use core_mission::nofly::{RestrictedZone, Shape, ZoneSource};
        self.zones.lock().unwrap().add(RestrictedZone {
            name,
            shape: Shape::Circle { center: LatLon::new(lat, lon), radius_m },
            source: ZoneSource::User,
            blocking,
        });
    }

    pub fn add_restricted_polygon(&self, name: String, polygon: Vec<LatLonRec>, blocking: bool) {
        use core_mission::nofly::{RestrictedZone, Shape, ZoneSource};
        self.zones.lock().unwrap().add(RestrictedZone { name, shape: Shape::Polygon(to_ll(&polygon)), source: ZoneSource::User, blocking });
    }

    /// All restricted zones for drawing on the map.
    pub fn zones(&self) -> Vec<ZoneRec> {
        use core_mission::nofly::Shape;
        self.zones
            .lock()
            .unwrap()
            .all()
            .iter()
            .map(|z| match &z.shape {
                Shape::Circle { center, radius_m } => ZoneRec {
                    name: z.name.clone(),
                    blocking: z.blocking,
                    lat: center.lat,
                    lon: center.lon,
                    radius_m: *radius_m,
                    polygon: vec![],
                },
                Shape::Polygon(v) => ZoneRec {
                    name: z.name.clone(),
                    blocking: z.blocking,
                    lat: v[0].lat,
                    lon: v[0].lon,
                    radius_m: 0.0,
                    polygon: v.iter().map(|p| LatLonRec { lat: p.lat, lon: p.lon }).collect(),
                },
            })
            .collect()
    }

    pub fn zones_at(&self, lat: f64, lon: f64) -> Vec<String> {
        self.zones.lock().unwrap().zones_at(&LatLon::new(lat, lon)).iter().map(|z| z.name.clone()).collect()
    }

    // ------------------------------------------------------------ terrain

    pub fn terrain_jobs(&self, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Vec<TileJobRec> {
        core_terrain::download::plan_bbox(min_lat, min_lon, max_lat, max_lon, 0.02)
            .into_iter()
            .filter(|j| !self.terrain.has_coverage(&LatLon::new(j.sw_lat as f64 + 0.5, j.sw_lon as f64 + 0.5)))
            .map(|j| TileJobRec {
                file_name: core_terrain::tile::file_name(j.sw_lat, j.sw_lon),
                sw_lat: j.sw_lat,
                sw_lon: j.sw_lon,
                url: j.url,
            })
            .collect()
    }

    /// Convert a downloaded Copernicus GeoTIFF into the compact tile store, then delete the TIFF.
    pub fn ingest_terrain(&self, tif_path: String, sw_lat: i32, sw_lon: i32, out_dir: String) -> Result<(), GcsError> {
        let f = std::fs::File::open(&tif_path)?;
        let tile =
            core_terrain::ingest::ingest_geotiff(std::io::BufReader::new(f), sw_lat, sw_lon).map_err(|e| GcsError::Io(e.to_string()))?;
        let out = PathBuf::from(out_dir).join(core_terrain::tile::file_name(sw_lat, sw_lon));
        tile.save(&out).map_err(|e| GcsError::Io(e.to_string()))?;
        self.terrain.insert(tile);
        let _ = std::fs::remove_file(tif_path);
        Ok(())
    }

    pub fn elevation(&self, lat: f64, lon: f64) -> Option<f32> {
        self.terrain.elevation(&LatLon::new(lat, lon))
    }

    pub fn route_profile(&self, items: Vec<PlanItem>, home_msl: f32, min_clearance_m: f32) -> Vec<ProfileSample> {
        let legs: Vec<(LatLon, f32)> =
            items.iter().filter(|i| i.lat != 0.0 || i.lon != 0.0).map(|i| (LatLon::new(i.lat, i.lon), i.alt)).collect();
        let pts = core_terrain::profile::route_profile(&self.terrain, &legs, home_msl, 20.0, min_clearance_m);
        core_terrain::profile::decimate(&pts, 400)
            .into_iter()
            .map(|p| ProfileSample { distance_m: p.distance_m, ground_msl_m: p.ground_msl_m, planned_msl_m: p.planned_msl_m, low: p.low })
            .collect()
    }

    // ------------------------------------------------------------ simulator + training

    pub fn sim_wind(&self, speed_ms: f64, from_deg: f64, turbulence: f64) {
        self.sim_ctl(SimControl::Wind(WindConfig { speed_ms, from_deg, turbulence }));
    }

    pub fn sim_drill(&self, drill: DrillKind, on: bool) {
        match drill {
            DrillKind::GpsLoss => self.sim_ctl(SimControl::GpsFault(on)),
            DrillKind::LinkLoss => self.sim_ctl(SimControl::LinkDown(on)),
            DrillKind::LowBattery => self.sim_ctl(SimControl::BatterySoc(if on { 0.08 } else { 1.0 })),
        }
    }

    pub fn sim_pause(&self, paused: bool) {
        self.sim_ctl(SimControl::Pause(paused));
    }

    pub fn sim_render(&self, t: f64) -> Option<SimRender> {
        let g = self.conn.lock().unwrap();
        let r = g.as_ref()?.sim.as_ref()?.render.sample(t);
        Some(SimRender {
            t: r.t,
            north: r.pos[0],
            east: r.pos[1],
            down: r.pos[2],
            qw: r.att[0],
            qx: r.att[1],
            qy: r.att[2],
            qz: r.att[3],
            motors: r.motors.to_vec(),
            armed: r.armed,
            crashed: r.crashed,
        })
    }

    pub fn lesson_start(&self, lesson: LessonKind) {
        let l = match lesson {
            LessonKind::Hover => Lesson::Hover,
            LessonKind::Square => Lesson::Square,
            LessonKind::FigureEight => Lesson::FigureEight,
            LessonKind::PrecisionLanding => Lesson::PrecisionLanding,
            LessonKind::RtlInWind => Lesson::RtlInWind,
        };
        let e = Evaluator::new(l);
        let w = e.spec.wind.clone();
        *self.lesson.lock().unwrap() = Some(e);
        self.sim_ctl(SimControl::Wind(w));
    }

    /// Feed the evaluator (call from the render loop, ~10-30 Hz).
    pub fn lesson_tick(&self) {
        let r = { self.conn.lock().unwrap().as_ref().and_then(|c| c.sim.as_ref().map(|s| s.render.latest())) };
        if let (Some(r), Some(e)) = (r, self.lesson.lock().unwrap().as_mut()) {
            e.update(&r);
        }
    }

    pub fn lesson_score(&self) -> Option<ScoreRec> {
        let crashed = self.conn.lock().unwrap().as_ref().and_then(|c| c.sim.as_ref().map(|s| s.render.latest().crashed)).unwrap_or(false);
        self.lesson.lock().unwrap().as_ref().map(|e| {
            let s = e.score(crashed);
            ScoreRec { points: s.points, stars: s.stars, details: s.details }
        })
    }

    // ------------------------------------------------------------ logs

    pub fn start_tlog(&self, path: String) {
        self.cmd(SessionCmd::StartTlog(PathBuf::from(path)));
    }

    pub fn stop_tlog(&self) {
        self.cmd(SessionCmd::StopTlog);
    }

    pub fn list_onboard_logs(&self) {
        self.cmd(SessionCmd::ListLogs);
    }

    pub fn download_onboard_log(&self, id: u16, size: u32, path: String) {
        self.cmd(SessionCmd::DownloadLog { id, size, path: PathBuf::from(path) });
    }
}

fn plan_to_item(p: &PlanItem) -> Result<MissionItem, GcsError> {
    use core_proto::dialect::{MavCmd, MavFrame};
    use num_traits::FromPrimitive;
    let cmd = MavCmd::from_u16(p.command).ok_or_else(|| GcsError::Invalid(format!("unknown MAV_CMD {}", p.command)))?;
    let frame = MavFrame::from_u8(p.frame).ok_or_else(|| GcsError::Invalid(format!("unknown MAV_FRAME {}", p.frame)))?;
    let pos = (p.lat != 0.0 || p.lon != 0.0).then(|| LatLon::new(p.lat, p.lon));
    Ok(MissionItem::new(cmd, frame, [p.p1, p.p2, p.p3, p.p4], pos, p.alt))
}

impl GcsCore {
    fn open(&self, link: Box<dyn Link>) -> Result<(), GcsError> {
        let _g = self.rt.enter();
        let io = link.open(BufPool::new(64))?;
        self.start_session(io, None, None, None);
        Ok(())
    }

    fn start_session(&self, io: LinkIo, sim: Option<SimRunner>, bridge: Option<Arc<BridgeHandle>>, replay: Option<ReplayControl>) {
        self.disconnect();
        let _g = self.rt.enter();
        let terrain = Box::new(ArduPilotTerrain::new(self.terrain.clone()));
        let session = session::spawn(io, self.listener.clone(), Some(terrain));
        *self.conn.lock().unwrap() = Some(Connection { session, sim, bridge, replay });
    }

    fn with<T>(&self, f: impl FnOnce(&SessionHandle) -> T) -> Option<T> {
        self.conn.lock().ok()?.as_ref().map(|c| f(&c.session))
    }

    fn handle(&self) -> Option<SessionHandle> {
        self.with(|s| s.clone())
    }

    fn target(&self) -> Result<u8, GcsError> {
        self.with(|s| s.target()).ok_or(GcsError::NotConnected)
    }

    fn send(&self, m: core_proto::MavMessage) -> Result<(), GcsError> {
        self.with(|s| s.send(m)).filter(|ok| *ok).map(|_| ()).ok_or(GcsError::NotConnected)
    }

    fn cmd(&self, c: SessionCmd) {
        self.with(|s| {
            let _ = s.cmd.try_send(c);
        });
    }

    fn sim_ctl(&self, c: SimControl) {
        if let Some(conn) = self.conn.lock().unwrap().as_ref()
            && let Some(s) = conn.sim.as_ref()
        {
            let _ = s.control.send(c);
        }
    }

    /// Keep the bridge alive while connected (JNI handle points into it).
    pub fn bridge(&self) -> Option<Arc<BridgeHandle>> {
        self.conn.lock().unwrap().as_ref().and_then(|c| c.bridge.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[derive(Default)]
    struct L {
        snaps: AtomicU32,
    }
    impl GcsListener for L {
        fn on_snapshot(&self, _: VehicleSnapshot) {
            self.snaps.fetch_add(1, Ordering::Relaxed);
        }
        fn on_alert(&self, _: UiAlert) {}
        fn on_transfer(&self, _: TransferStatus) {}
        fn on_log_list(&self, _: Vec<LogEntryRec>) {}
        fn on_log_progress(&self, _: u16, _: u32, _: u32, _: bool) {}
        fn on_video_stream(&self, _: String, _: String, _: bool) {}
    }

    /// Full stack, real time: Kotlin-facing API -> session -> internal link -> simulator thread.
    #[test]
    fn sim_connect_arm_takeoff_real_time() {
        let core = GcsCore::new(std::env::temp_dir().join("skyline-test").to_string_lossy().into());
        let l = Arc::new(L::default());
        core.set_listener(l.clone());
        core.connect_sim(false, 0.0, 0.0, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(2500));
        let s = core.snapshot().unwrap();
        assert!(s.connected, "simulated vehicle heartbeat received");
        assert!(core.is_simulated());
        assert!(l.snaps.load(Ordering::Relaxed) > 10);
        let checks = core.preflight(false);
        assert!(checks.iter().any(|c| c.id == "permit" && c.level == 1), "permit is only a warning in the simulator");
        core.set_mode(UiMode::Guided).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        core.arm().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        core.takeoff(5.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(6000));
        let s = core.snapshot().unwrap();
        assert!(s.armed && s.alt_rel_m > 3.0, "alt {}", s.alt_rel_m);
        assert!(core.sim_render(1.0).is_some());
        core.disconnect();
    }

    #[test]
    fn plan_item_roundtrip() {
        let it = MissionItem::waypoint(LatLon::new(9.0, 7.0), 30.0, 2.0);
        let back = plan_to_item(&PlanItem::from(&it)).unwrap();
        assert_eq!(back.command, it.command);
        assert_eq!(back.x, it.x);
    }
}
