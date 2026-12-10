//! The vehicle session: one tokio task per connected vehicle, identical for real drones, the
//! built-in simulator, ArduPilot SITL and replays (only the [`LinkIo`] differs).
//!
//! Responsibilities: decode on a Rust thread, keep latest state, push UI snapshots ≤ 30 Hz,
//! GCS heartbeat 1 Hz, stream-rate requests on (re)connect, MANUAL_CONTROL scheduling,
//! mission/fence/rally transfers, TERRAIN_REQUEST answering, `.tlog` recording, signing.

use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use core_proto::codec::{Codec, Decoded};
use core_proto::commands;
use core_proto::dialect::*;
use core_proto::logs::{LogDownload, LogEntry, LogList};
use core_proto::mission::{Download, MissionItem, MissionKind, TransferState, Upload};
use core_proto::params::{self, ParamCache};
use core_proto::streams;
use core_proto::tlog::TlogWriter;
use core_proto::vehicle::{Alert, Snapshot, VehicleState};
use core_proto::{GCS_COMPONENT_ID, GCS_SYSTEM_ID, MavMessage};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::manual::{ManualControlSlot, ManualScheduler};
use crate::quality::LinkQuality;
use crate::{LinkIo, LinkKind};

pub const LINK_TIMEOUT_MS: u64 = 3000;

pub trait SessionListener: Send + Sync + 'static {
    fn on_snapshot(&self, s: &Snapshot);
    fn on_alert(&self, a: &Alert);
    fn on_transfer(&self, kind: MissionKind, upload: bool, state: &TransferState);
    fn on_log_list(&self, _entries: &[LogEntry]) {}
    fn on_log_progress(&self, _id: u16, _received: u32, _total: u32, _done: bool) {}
    /// Camera video stream advertised by the vehicle (VIDEO_STREAM_INFORMATION).
    fn on_video_stream(&self, _name: &str, _uri: &str, _encoding_h265: bool) {}
}

/// Answers ArduPilot TERRAIN_REQUEST with TERRAIN_DATA (implemented by `core-terrain`).
pub trait TerrainResponder: Send + 'static {
    fn on_request(&mut self, req: &TERRAIN_REQUEST_DATA) -> Vec<MavMessage>;
}

pub enum SessionCmd {
    Send(Box<MavMessage>),
    Upload(MissionKind, Vec<MissionItem>),
    Download(MissionKind),
    SetSigning(Option<[u8; 32]>),
    StartTlog(PathBuf),
    StopTlog,
    SetStreamPlan(Vec<(u32, f32)>),
    /// Onboard dataflash logs: list, then download one to a file.
    ListLogs,
    DownloadLog {
        id: u16,
        size: u32,
        path: PathBuf,
    },
    Shutdown,
}

/// Mission state kept across link drops so auto-reconnect resumes where it left off.
#[derive(Default, Clone)]
pub struct MissionCache {
    pub mission: Vec<MissionItem>,
    pub fence: Vec<MissionItem>,
    pub rally: Vec<MissionItem>,
    pub fence_uploaded: bool,
}

pub struct Shared {
    pub kind: LinkKind,
    pub state: Mutex<VehicleState>,
    pub params: Mutex<ParamCache>,
    pub missions: Mutex<MissionCache>,
    pub manual: ManualControlSlot,
    pub quality: Mutex<LinkQuality>,
}

#[derive(Clone)]
pub struct SessionHandle {
    pub cmd: mpsc::Sender<SessionCmd>,
    pub shared: Arc<Shared>,
}

impl SessionHandle {
    pub fn snapshot(&self) -> Snapshot {
        self.shared.state.lock().map(|s| s.snap).unwrap_or_default()
    }
    pub fn target(&self) -> u8 {
        self.snapshot().system_id.max(1)
    }
    pub fn send(&self, m: MavMessage) -> bool {
        self.cmd.try_send(SessionCmd::Send(Box::new(m))).is_ok()
    }
}

pub fn spawn(io: LinkIo, listener: Arc<dyn SessionListener>, terrain: Option<Box<dyn TerrainResponder>>) -> SessionHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel(128);
    let shared = Arc::new(Shared {
        kind: io.kind,
        state: Mutex::new(VehicleState::new()),
        params: Mutex::new(ParamCache::default()),
        missions: Mutex::new(MissionCache::default()),
        manual: ManualControlSlot::default(),
        quality: Mutex::new(LinkQuality::default()),
    });
    let s = Session {
        io,
        codec: Codec::new(GCS_SYSTEM_ID, GCS_COMPONENT_ID),
        shared: shared.clone(),
        listener,
        terrain,
        upload: None,
        download: None,
        tlog: None,
        target: 0,
        was_connected: false,
        ui_dirty: true,
        manual: ManualScheduler::default(),
        t0: Instant::now(),
        decoded: Vec::with_capacity(32),
        alerts: Vec::with_capacity(8),
        plan: streams::DEFAULT_PLAN.to_vec(),
        log_list: None,
        log_dl: None,
    };
    tokio::spawn(s.run(cmd_rx));
    SessionHandle { cmd: cmd_tx, shared }
}

struct Session {
    io: LinkIo,
    codec: Codec,
    shared: Arc<Shared>,
    listener: Arc<dyn SessionListener>,
    terrain: Option<Box<dyn TerrainResponder>>,
    upload: Option<Upload>,
    download: Option<Download>,
    tlog: Option<TlogWriter<File>>,
    target: u8,
    was_connected: bool,
    ui_dirty: bool,
    manual: ManualScheduler,
    t0: Instant,
    decoded: Vec<Decoded>,
    alerts: Vec<Alert>,
    plan: Vec<(u32, f32)>,
    log_list: Option<LogList>,
    log_dl: Option<(LogDownload, PathBuf)>,
}

fn unix_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0)
}

impl Session {
    fn now_ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64 + 1 // 0 means "never" in VehicleState
    }

    async fn run(mut self, mut cmds: mpsc::Receiver<SessionCmd>) {
        let mut hb = interval(Duration::from_millis(1000));
        let mut ui = interval(Duration::from_millis((1000.0 / streams::UI_SNAPSHOT_HZ) as u64));
        let mut fast = interval(Duration::from_millis(10));
        let mut xfer = interval(Duration::from_millis(100));
        for i in [&mut hb, &mut ui, &mut fast, &mut xfer] {
            i.set_missed_tick_behavior(MissedTickBehavior::Skip);
        }
        loop {
            tokio::select! {
                data = self.io.rx.recv() => match data {
                    Some(buf) => { self.on_bytes(&buf); self.io.pool.put(buf); }
                    None => break,
                },
                c = cmds.recv() => match c {
                    None | Some(SessionCmd::Shutdown) => break,
                    Some(c) => self.on_cmd(c),
                },
                _ = hb.tick() => self.on_heartbeat_tick(),
                _ = ui.tick() => self.push_ui(),
                _ = fast.tick() => self.on_fast_tick(),
                _ = xfer.tick() => { self.on_transfer_tick(); self.log_tick(); }
            }
        }
        if let Some(mut t) = self.tlog.take() {
            let _ = t.flush();
        }
    }

    fn send(&mut self, m: &MavMessage) {
        let mut b = self.io.pool.get();
        if self.codec.encode(m, &mut b).is_err() {
            return;
        }
        if let Some(t) = self.tlog.as_mut() {
            let _ = t.record(unix_us(), &b);
        }
        if let Ok(mut q) = self.shared.quality.lock() {
            q.bytes_out += b.len() as u64;
        }
        if self.io.tx.try_send(b).is_err() {
            log::warn!("link tx queue full; dropping {}", mavlink::Message::message_name(m));
        }
    }

    fn send_all(&mut self, ms: Vec<MavMessage>) {
        for m in &ms {
            self.send(m);
        }
    }

    fn on_bytes(&mut self, data: &[u8]) {
        if let Some(t) = self.tlog.as_mut() {
            let _ = t.record(unix_us(), data);
        }
        if let Ok(mut q) = self.shared.quality.lock() {
            q.bytes_in += data.len() as u64;
        }
        let mut decoded = std::mem::take(&mut self.decoded);
        self.codec.decode(data, |d| decoded.push(d));
        for d in decoded.drain(..) {
            self.on_message(d);
        }
        self.decoded = decoded;
    }

    fn on_message(&mut self, d: Decoded) {
        let now = self.now_ms();
        let sysid = d.header.system_id as u8;
        if let Ok(mut q) = self.shared.quality.lock() {
            q.on_frame(d.header.system_id, d.header.component_id, d.header.sequence);
        }
        if let MavMessage::HEARTBEAT(h) = &d.msg
            && h.mavtype != MavType::MAV_TYPE_GCS
            && d.header.component_id == 1
        {
            self.target = sysid;
        }
        if self.target != 0 && sysid != self.target {
            return; // single-vehicle session; other systems are ignored
        }
        {
            let mut st = self.shared.state.lock().unwrap();
            st.apply(sysid, &d.msg, now, &mut self.alerts);
            st.snap.connected = st.snap.last_heartbeat_ms > 0;
        }
        if let Ok(mut p) = self.shared.params.lock() {
            p.on_message(&d.msg);
        }
        self.ui_dirty = true;

        if !self.was_connected && self.target != 0 {
            self.was_connected = true;
            self.on_connected();
        }

        if let Some(up) = self.upload.as_mut() {
            let before = up.state.clone();
            let out = up.on_message(&d.msg, now);
            let (kind, state) = (up.kind, up.state.clone());
            self.send_all(out);
            if state != before {
                self.on_upload_state(kind, &state);
            }
        }
        if let Some(dl) = self.download.as_mut() {
            let out = dl.on_message(&d.msg, now);
            let (kind, state, items) = (dl.kind, dl.state.clone(), dl.items.clone());
            self.send_all(out);
            if state == TransferState::Done {
                self.store_items(kind, items);
                self.download = None;
            }
            self.listener.on_transfer(kind, false, &state);
        }
        if let Some(l) = self.log_list.as_mut() {
            l.on_message(&d.msg);
            if l.complete() {
                self.listener.on_log_list(&l.entries);
                self.log_list = None;
            }
        }
        if let Some((dl, _)) = self.log_dl.as_mut() {
            let out = dl.on_message(&d.msg, now);
            let (id, rx, size, done) = (dl.id, dl.received_bytes(), dl.size, dl.done);
            self.send_all(out);
            if matches!(d.msg, MavMessage::LOG_DATA(_)) {
                self.listener.on_log_progress(id, rx, size, done);
            }
            if done
                && let Some((dl, path)) = self.log_dl.take()
                && let Err(e) = std::fs::write(&path, &dl.data)
            {
                log::error!("write log {}: {e}", path.display());
            }
        }
        if let MavMessage::VIDEO_STREAM_INFORMATION(v) = &d.msg {
            let name = v.name.to_str().unwrap_or("").trim_end_matches('\0').to_string();
            let uri = v.uri.to_str().unwrap_or("").trim_end_matches('\0').to_string();
            let h265 = v.encoding == VideoStreamEncoding::VIDEO_STREAM_ENCODING_H265;
            self.listener.on_video_stream(&name, &uri, h265);
        }
        if let MavMessage::TERRAIN_REQUEST(req) = &d.msg
            && let Some(t) = self.terrain.as_mut()
        {
            let out = t.on_request(req);
            self.send_all(out);
        }
        self.flush_alerts();
    }

    fn on_upload_state(&mut self, kind: MissionKind, state: &TransferState) {
        if *state == TransferState::Done {
            let items = self.upload.take().map(|u| u.items).unwrap_or_default();
            self.store_items(kind, items);
        } else if matches!(state, TransferState::Failed(_)) {
            self.upload = None;
        }
        self.listener.on_transfer(kind, true, state);
    }

    fn store_items(&self, kind: MissionKind, items: Vec<MissionItem>) {
        let mut c = self.shared.missions.lock().unwrap();
        match kind {
            MissionKind::Mission => c.mission = items,
            MissionKind::Fence => {
                c.fence_uploaded = !items.is_empty();
                c.fence = items
            }
            MissionKind::Rally => c.rally = items,
        }
    }

    /// First heartbeat, or first heartbeat after a link loss.
    fn on_connected(&mut self) {
        let t = self.target;
        let plan = self.plan.clone();
        self.send_all(streams::requests(t, &plan));
        self.send(&commands::request_message(t, 242)); // HOME_POSITION
        self.send(&commands::request_message(t, 148)); // AUTOPILOT_VERSION
        self.send(&commands::command_long(t, MavCmd::MAV_CMD_REQUEST_MESSAGE, [269.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])); // VIDEO_STREAM_INFORMATION, all streams
        let params_done = self.shared.params.lock().map(|p| p.complete()).unwrap_or(false);
        if !params_done {
            self.send(&params::request_list(t));
        }
        // Verify the fence on the drone matches what we believe (state survives reconnects).
        if self.download.is_none() && self.upload.is_none() {
            let mut dl = Download::new(t, MissionKind::Fence);
            let out = dl.start(self.now_ms());
            self.download = Some(dl);
            self.send_all(out);
        }
    }

    fn on_cmd(&mut self, c: SessionCmd) {
        let now = self.now_ms();
        match c {
            SessionCmd::Send(m) => self.send(&m),
            SessionCmd::Upload(kind, items) => {
                let mut up = Upload::new(self.target.max(1), kind, items);
                let out = up.start(now);
                self.upload = Some(up);
                self.send_all(out);
            }
            SessionCmd::Download(kind) => {
                let mut dl = Download::new(self.target.max(1), kind);
                let out = dl.start(now);
                self.download = Some(dl);
                self.send_all(out);
            }
            SessionCmd::SetSigning(Some(k)) => self.codec.set_signing(k, 0, false),
            SessionCmd::SetSigning(None) => self.codec.clear_signing(),
            SessionCmd::StartTlog(p) => match File::create(&p) {
                Ok(f) => self.tlog = Some(TlogWriter::new(f)),
                Err(e) => log::error!("tlog {}: {e}", p.display()),
            },
            SessionCmd::StopTlog => {
                if let Some(mut t) = self.tlog.take() {
                    let _ = t.flush();
                }
            }
            SessionCmd::SetStreamPlan(p) => {
                self.plan = p;
                if self.target != 0 {
                    let (t, plan) = (self.target, self.plan.clone());
                    self.send_all(streams::requests(t, &plan));
                }
            }
            SessionCmd::ListLogs => {
                self.log_list = Some(LogList::default());
                let m = LogList::start(self.target.max(1));
                self.send(&m);
            }
            SessionCmd::DownloadLog { id, size, path } => {
                let mut dl = LogDownload::new(self.target.max(1), id, size);
                let out = dl.start(now);
                self.log_dl = Some((dl, path));
                self.send_all(out);
            }
            SessionCmd::Shutdown => {}
        }
    }

    fn on_heartbeat_tick(&mut self) {
        self.send(&commands::gcs_heartbeat());
        let now = self.now_ms();
        let lost = {
            let mut st = self.shared.state.lock().unwrap();
            st.check_link(now, LINK_TIMEOUT_MS, &mut self.alerts);
            !st.snap.connected
        };
        if lost && self.was_connected {
            self.was_connected = false; // next heartbeat re-runs on_connected (auto-reconnect)
        }
        self.flush_alerts();
    }

    fn on_fast_tick(&mut self) {
        if self.target == 0 {
            return;
        }
        let now = self.now_ms();
        if let Some((x, y, z, r)) = self.manual.poll(&self.shared.manual, now) {
            let m = commands::manual_control(self.target, x, y, z, r, 0);
            self.send(&m);
        }
    }

    fn on_transfer_tick(&mut self) {
        let now = self.now_ms();
        if let Some(up) = self.upload.as_mut() {
            let before = up.state.clone();
            let out = up.tick(now);
            let (kind, state) = (up.kind, up.state.clone());
            self.send_all(out);
            if state != before {
                self.on_upload_state(kind, &state);
            }
        }
        if let Some(dl) = self.download.as_mut() {
            let out = dl.tick(now);
            let (kind, state) = (dl.kind, dl.state.clone());
            self.send_all(out);
            if matches!(state, TransferState::Failed(_)) {
                self.download = None;
                self.listener.on_transfer(kind, false, &state);
            }
        }
    }

    fn log_tick(&mut self) {
        let now = self.now_ms();
        if let Some((dl, _)) = self.log_dl.as_mut() {
            let out = dl.tick(now);
            self.send_all(out);
        }
    }

    fn push_ui(&mut self) {
        if !self.ui_dirty {
            return;
        }
        self.ui_dirty = false;
        let loss = self.shared.quality.lock().map(|q| q.loss_pct()).unwrap_or(0.0);
        let snap = {
            let mut st = self.shared.state.lock().unwrap();
            st.snap.link_loss_pct = loss;
            st.snap
        };
        self.listener.on_snapshot(&snap);
    }

    fn flush_alerts(&mut self) {
        for a in self.alerts.drain(..) {
            self.listener.on_alert(&a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct L {
        snaps: AtomicUsize,
        link_lost: AtomicUsize,
    }
    impl SessionListener for L {
        fn on_snapshot(&self, _: &Snapshot) {
            self.snaps.fetch_add(1, Ordering::Relaxed);
        }
        fn on_alert(&self, a: &Alert) {
            if *a == Alert::LinkLost {
                self.link_lost.fetch_add(1, Ordering::Relaxed);
            }
        }
        fn on_transfer(&self, _: MissionKind, _: bool, _: &TransferState) {}
    }

    #[tokio::test(start_paused = true)]
    async fn connects_requests_streams_and_detects_link_loss() {
        let (gcs, mut veh) = crate::internal_pair(64);
        let l = Arc::new(L::default());
        let h = spawn(gcs, l.clone(), None);
        let mut vc = Codec::new(1, 1);
        let mut b = vec![];
        vc.encode(
            &MavMessage::HEARTBEAT(HEARTBEAT_DATA {
                custom_mode: 0,
                mavtype: MavType::MAV_TYPE_QUADROTOR,
                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                system_status: MavState::MAV_STATE_STANDBY,
                mavlink_version: 3,
            }),
            &mut b,
        )
        .unwrap();
        veh.tx.send(b).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(h.snapshot().connected);
        assert_eq!(h.target(), 1);

        // Collect what the GCS sent: stream interval requests must be among them.
        let mut rx = Codec::new(1, 1);
        let mut intervals = 0;
        while let Ok(buf) = veh.rx.try_recv() {
            rx.decode(&buf, |d| {
                if let MavMessage::COMMAND_LONG(c) = d.msg
                    && c.command == MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL
                {
                    intervals += 1;
                }
            });
        }
        assert_eq!(intervals, streams::DEFAULT_PLAN.len());
        assert!(l.snaps.load(Ordering::Relaxed) >= 1);

        tokio::time::sleep(Duration::from_millis(LINK_TIMEOUT_MS + 1500)).await;
        assert!(!h.snapshot().connected);
        assert_eq!(l.link_lost.load(Ordering::Relaxed), 1);
    }
}
