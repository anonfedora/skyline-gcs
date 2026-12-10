//! MAVLink mission protocol (https://mavlink.io/en/services/mission.html) for all three
//! mission types (mission, fence, rally), as pure state machines with timeouts and retries.
//!
//! * [`Upload`] / [`Download`] / [`Clear`] – GCS side.
//! * [`MissionServer`]                    – vehicle side (used by the built-in simulator, and
//!   by tests to exercise the GCS side end-to-end without any network).

use serde::{Deserialize, Serialize};

use crate::MavMessage;
use crate::dialect::*;
use crate::geo::LatLon;

pub const ITEM_TIMEOUT_MS: u64 = 1500;
pub const MAX_RETRIES: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissionKind {
    Mission,
    Fence,
    Rally,
}

impl MissionKind {
    pub fn wire(self) -> MavMissionType {
        match self {
            MissionKind::Mission => MavMissionType::MAV_MISSION_TYPE_MISSION,
            MissionKind::Fence => MavMissionType::MAV_MISSION_TYPE_FENCE,
            MissionKind::Rally => MavMissionType::MAV_MISSION_TYPE_RALLY,
        }
    }
    pub fn from_wire(t: MavMissionType) -> Option<Self> {
        match t {
            MavMissionType::MAV_MISSION_TYPE_MISSION => Some(MissionKind::Mission),
            MavMissionType::MAV_MISSION_TYPE_FENCE => Some(MissionKind::Fence),
            MavMissionType::MAV_MISSION_TYPE_RALLY => Some(MissionKind::Rally),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MissionItem {
    pub frame: MavFrame,
    pub command: MavCmd,
    pub params: [f32; 4],
    pub x: i32,
    pub y: i32,
    pub z: f32,
    pub autocontinue: bool,
}

impl MissionItem {
    pub fn new(command: MavCmd, frame: MavFrame, params: [f32; 4], pos: Option<LatLon>, z: f32) -> Self {
        let (x, y) = pos.map(|p| (p.lat_e7(), p.lon_e7())).unwrap_or((0, 0));
        Self { frame, command, params, x, y, z, autocontinue: true }
    }

    pub fn position(&self) -> Option<LatLon> {
        (self.x != 0 || self.y != 0).then(|| LatLon::from_e7(self.x, self.y))
    }

    /// Whether this item is a navigation item the vehicle physically flies to.
    pub fn is_nav_with_position(&self) -> bool {
        matches!(
            self.command,
            MavCmd::MAV_CMD_NAV_WAYPOINT
                | MavCmd::MAV_CMD_NAV_LOITER_TIME
                | MavCmd::MAV_CMD_NAV_LOITER_TURNS
                | MavCmd::MAV_CMD_NAV_LOITER_UNLIM
                | MavCmd::MAV_CMD_NAV_SPLINE_WAYPOINT
                | MavCmd::MAV_CMD_NAV_LAND
        ) && self.position().is_some()
    }

    pub fn to_wire(&self, seq: u16, target: u8, kind: MissionKind) -> MavMessage {
        MavMessage::MISSION_ITEM_INT(MISSION_ITEM_INT_DATA {
            param1: self.params[0],
            param2: self.params[1],
            param3: self.params[2],
            param4: self.params[3],
            x: self.x,
            y: self.y,
            z: self.z,
            seq,
            command: self.command,
            target_system: target,
            target_component: 1,
            frame: self.frame,
            current: 0,
            autocontinue: self.autocontinue as u8,
            mission_type: kind.wire(),
        })
    }

    pub fn from_wire(m: &MISSION_ITEM_INT_DATA) -> Self {
        Self {
            frame: m.frame,
            command: m.command,
            params: [m.param1, m.param2, m.param3, m.param4],
            x: m.x,
            y: m.y,
            z: m.z,
            autocontinue: m.autocontinue != 0,
        }
    }

    // ---- convenience constructors (relative-altitude frame unless noted) ----

    pub fn home_placeholder(home: LatLon) -> Self {
        // ArduPilot treats seq 0 as home and overwrites it.
        Self::new(MavCmd::MAV_CMD_NAV_WAYPOINT, MavFrame::MAV_FRAME_GLOBAL, [0.0; 4], Some(home), 0.0)
    }
    pub fn takeoff(alt_m: f32) -> Self {
        Self::new(MavCmd::MAV_CMD_NAV_TAKEOFF, MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT, [0.0; 4], None, alt_m)
    }
    pub fn waypoint(p: LatLon, alt_m: f32, hold_s: f32) -> Self {
        Self::new(MavCmd::MAV_CMD_NAV_WAYPOINT, MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT, [hold_s, 0.0, 0.0, f32::NAN], Some(p), alt_m)
    }
    /// Terrain-relative waypoint (constant AGL) – vehicle needs terrain data (TERRAIN_DATA).
    pub fn waypoint_terrain(p: LatLon, agl_m: f32) -> Self {
        Self::new(MavCmd::MAV_CMD_NAV_WAYPOINT, MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT, [0.0, 0.0, 0.0, f32::NAN], Some(p), agl_m)
    }
    pub fn orbit(center: LatLon, alt_m: f32, radius_m: f32, turns: f32) -> Self {
        Self::new(
            MavCmd::MAV_CMD_NAV_LOITER_TURNS,
            MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
            [turns, 0.0, radius_m, 0.0],
            Some(center),
            alt_m,
        )
    }
    pub fn change_speed(ms: f32) -> Self {
        Self::new(MavCmd::MAV_CMD_DO_CHANGE_SPEED, MavFrame::MAV_FRAME_MISSION, [1.0, ms, -1.0, 0.0], None, 0.0)
    }
    pub fn camera_trigger_distance(m: f32) -> Self {
        Self::new(MavCmd::MAV_CMD_DO_SET_CAM_TRIGG_DIST, MavFrame::MAV_FRAME_MISSION, [m, 0.0, 1.0, 0.0], None, 0.0)
    }
    pub fn take_photo() -> Self {
        Self::new(MavCmd::MAV_CMD_IMAGE_START_CAPTURE, MavFrame::MAV_FRAME_MISSION, [0.0, 0.0, 1.0, 0.0], None, 0.0)
    }
    pub fn rtl() -> Self {
        Self::new(MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH, MavFrame::MAV_FRAME_MISSION, [0.0; 4], None, 0.0)
    }
    pub fn land(p: Option<LatLon>) -> Self {
        Self::new(MavCmd::MAV_CMD_NAV_LAND, MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT, [0.0; 4], p, 0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferState {
    Idle,
    InProgress { done: u16, total: u16 },
    Done,
    Failed(String),
}

#[allow(deprecated)] // legacy MISSION_REQUEST still answered
fn mission_type_of(msg: &MavMessage) -> Option<MavMissionType> {
    Some(match msg {
        MavMessage::MISSION_REQUEST_INT(m) => m.mission_type,
        MavMessage::MISSION_REQUEST(m) => m.mission_type,
        MavMessage::MISSION_ACK(m) => m.mission_type,
        MavMessage::MISSION_COUNT(m) => m.mission_type,
        MavMessage::MISSION_ITEM_INT(m) => m.mission_type,
        _ => return None,
    })
}

/// GCS -> vehicle upload.
pub struct Upload {
    pub target: u8,
    pub kind: MissionKind,
    pub items: Vec<MissionItem>,
    pub state: TransferState,
    last_sent: Option<MavMessage>,
    last_activity_ms: u64,
    retries: u32,
    highest_requested: u16,
}

impl Upload {
    pub fn new(target: u8, kind: MissionKind, items: Vec<MissionItem>) -> Self {
        Self { target, kind, items, state: TransferState::Idle, last_sent: None, last_activity_ms: 0, retries: 0, highest_requested: 0 }
    }

    pub fn start(&mut self, now_ms: u64) -> Vec<MavMessage> {
        let count = MavMessage::MISSION_COUNT(MISSION_COUNT_DATA {
            count: self.items.len() as u16,
            target_system: self.target,
            target_component: 1,
            mission_type: self.kind.wire(),
            opaque_id: 0,
        });
        self.state = TransferState::InProgress { done: 0, total: self.items.len() as u16 };
        self.send(count, now_ms)
    }

    fn send(&mut self, m: MavMessage, now_ms: u64) -> Vec<MavMessage> {
        self.last_sent = Some(m.clone());
        self.last_activity_ms = now_ms;
        vec![m]
    }

    pub fn on_message(&mut self, msg: &MavMessage, now_ms: u64) -> Vec<MavMessage> {
        if !matches!(self.state, TransferState::InProgress { .. }) || mission_type_of(msg) != Some(self.kind.wire()) {
            return vec![];
        }
        #[allow(deprecated)]
        let seq = match msg {
            MavMessage::MISSION_REQUEST_INT(r) => Some(r.seq),
            MavMessage::MISSION_REQUEST(r) => Some(r.seq), // legacy; we still answer with ITEM_INT
            MavMessage::MISSION_ACK(a) => {
                self.state = if a.mavtype == MavMissionResult::MAV_MISSION_ACCEPTED {
                    TransferState::Done
                } else {
                    TransferState::Failed(format!("vehicle rejected: {:?}", a.mavtype))
                };
                return vec![];
            }
            _ => None,
        };
        let Some(seq) = seq else { return vec![] };
        let Some(item) = self.items.get(seq as usize) else {
            self.state = TransferState::Failed(format!("vehicle requested seq {seq} beyond count"));
            return vec![];
        };
        self.retries = 0;
        self.highest_requested = self.highest_requested.max(seq);
        self.state = TransferState::InProgress { done: self.highest_requested, total: self.items.len() as u16 };
        let wire = item.to_wire(seq, self.target, self.kind);
        self.send(wire, now_ms)
    }

    pub fn tick(&mut self, now_ms: u64) -> Vec<MavMessage> {
        if !matches!(self.state, TransferState::InProgress { .. }) || now_ms - self.last_activity_ms < ITEM_TIMEOUT_MS {
            return vec![];
        }
        self.retries += 1;
        if self.retries > MAX_RETRIES {
            self.state = TransferState::Failed("timeout waiting for vehicle".into());
            return vec![];
        }
        match self.last_sent.clone() {
            Some(m) => self.send(m, now_ms),
            None => vec![],
        }
    }
}

/// Vehicle -> GCS download.
pub struct Download {
    pub target: u8,
    pub kind: MissionKind,
    pub items: Vec<MissionItem>,
    pub state: TransferState,
    expected: u16,
    last_sent: Option<MavMessage>,
    last_activity_ms: u64,
    retries: u32,
}

impl Download {
    pub fn new(target: u8, kind: MissionKind) -> Self {
        Self { target, kind, items: vec![], state: TransferState::Idle, expected: 0, last_sent: None, last_activity_ms: 0, retries: 0 }
    }

    pub fn start(&mut self, now_ms: u64) -> Vec<MavMessage> {
        self.state = TransferState::InProgress { done: 0, total: 0 };
        let m = MavMessage::MISSION_REQUEST_LIST(MISSION_REQUEST_LIST_DATA {
            target_system: self.target,
            target_component: 1,
            mission_type: self.kind.wire(),
        });
        self.send(m, now_ms)
    }

    fn send(&mut self, m: MavMessage, now_ms: u64) -> Vec<MavMessage> {
        self.last_sent = Some(m.clone());
        self.last_activity_ms = now_ms;
        self.retries = 0;
        vec![m]
    }

    fn request(&self, seq: u16) -> MavMessage {
        MavMessage::MISSION_REQUEST_INT(MISSION_REQUEST_INT_DATA {
            seq,
            target_system: self.target,
            target_component: 1,
            mission_type: self.kind.wire(),
        })
    }

    fn ack(&self) -> MavMessage {
        MavMessage::MISSION_ACK(MISSION_ACK_DATA {
            target_system: self.target,
            target_component: 1,
            mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
            mission_type: self.kind.wire(),
            opaque_id: 0,
        })
    }

    pub fn on_message(&mut self, msg: &MavMessage, now_ms: u64) -> Vec<MavMessage> {
        if !matches!(self.state, TransferState::InProgress { .. }) || mission_type_of(msg) != Some(self.kind.wire()) {
            return vec![];
        }
        match msg {
            MavMessage::MISSION_COUNT(c) => {
                self.expected = c.count;
                self.items.clear();
                if c.count == 0 {
                    self.state = TransferState::Done;
                    return vec![self.ack()];
                }
                self.state = TransferState::InProgress { done: 0, total: c.count };
                let r = self.request(0);
                self.send(r, now_ms)
            }
            MavMessage::MISSION_ITEM_INT(it) if it.seq as usize == self.items.len() => {
                self.items.push(MissionItem::from_wire(it));
                let n = self.items.len() as u16;
                self.state = TransferState::InProgress { done: n, total: self.expected };
                if n == self.expected {
                    self.state = TransferState::Done;
                    vec![self.ack()]
                } else {
                    let r = self.request(n);
                    self.send(r, now_ms)
                }
            }
            _ => vec![],
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> Vec<MavMessage> {
        if !matches!(self.state, TransferState::InProgress { .. }) || now_ms - self.last_activity_ms < ITEM_TIMEOUT_MS {
            return vec![];
        }
        self.retries += 1;
        if self.retries > MAX_RETRIES {
            self.state = TransferState::Failed("timeout waiting for vehicle".into());
            return vec![];
        }
        let r = self.retries;
        let out = self.last_sent.clone().map(|m| self.send(m, now_ms)).unwrap_or_default();
        self.retries = r;
        out
    }
}

pub fn clear_all(target: u8, kind: MissionKind) -> MavMessage {
    MavMessage::MISSION_CLEAR_ALL(MISSION_CLEAR_ALL_DATA { target_system: target, target_component: 1, mission_type: kind.wire() })
}

/// Vehicle-side mission protocol endpoint holding all three item lists.
#[derive(Default)]
pub struct MissionServer {
    pub mission: Vec<MissionItem>,
    pub fence: Vec<MissionItem>,
    pub rally: Vec<MissionItem>,
    incoming: Option<(MissionKind, u16, Vec<MissionItem>)>,
    pub gcs_sysid: u8,
    /// Bumped on every accepted upload so the app can detect changes after reconnect.
    pub generation: u32,
}

impl MissionServer {
    pub fn new(gcs_sysid: u8) -> Self {
        Self { gcs_sysid, ..Default::default() }
    }

    pub fn list(&self, k: MissionKind) -> &Vec<MissionItem> {
        match k {
            MissionKind::Mission => &self.mission,
            MissionKind::Fence => &self.fence,
            MissionKind::Rally => &self.rally,
        }
    }
    fn list_mut(&mut self, k: MissionKind) -> &mut Vec<MissionItem> {
        match k {
            MissionKind::Mission => &mut self.mission,
            MissionKind::Fence => &mut self.fence,
            MissionKind::Rally => &mut self.rally,
        }
    }

    fn ack(&self, kind: MissionKind, r: MavMissionResult) -> MavMessage {
        MavMessage::MISSION_ACK(MISSION_ACK_DATA {
            target_system: self.gcs_sysid,
            target_component: 190,
            mavtype: r,
            mission_type: kind.wire(),
            opaque_id: self.generation,
        })
    }

    fn req(&self, kind: MissionKind, seq: u16) -> MavMessage {
        MavMessage::MISSION_REQUEST_INT(MISSION_REQUEST_INT_DATA {
            seq,
            target_system: self.gcs_sysid,
            target_component: 190,
            mission_type: kind.wire(),
        })
    }

    pub fn on_message(&mut self, msg: &MavMessage) -> Vec<MavMessage> {
        let Some(kind) = mission_type_of(msg)
            .or(match msg {
                MavMessage::MISSION_REQUEST_LIST(m) => Some(m.mission_type),
                MavMessage::MISSION_CLEAR_ALL(m) => Some(m.mission_type),
                _ => None,
            })
            .and_then(MissionKind::from_wire)
        else {
            return vec![];
        };
        match msg {
            MavMessage::MISSION_COUNT(c) => {
                if c.count == 0 {
                    self.list_mut(kind).clear();
                    self.generation += 1;
                    return vec![self.ack(kind, MavMissionResult::MAV_MISSION_ACCEPTED)];
                }
                self.incoming = Some((kind, c.count, Vec::with_capacity(c.count as usize)));
                vec![self.req(kind, 0)]
            }
            MavMessage::MISSION_ITEM_INT(it) => {
                let Some((k, count, ref mut items)) = self.incoming else { return vec![] };
                if k != kind || it.seq as usize != items.len() {
                    // Duplicate or out-of-order: re-request what we need.
                    let n = items.len() as u16;
                    return vec![self.req(kind, n)];
                }
                items.push(MissionItem::from_wire(it));
                if items.len() as u16 == count {
                    let (_, _, items) = self.incoming.take().unwrap();
                    *self.list_mut(kind) = items;
                    self.generation += 1;
                    vec![self.ack(kind, MavMissionResult::MAV_MISSION_ACCEPTED)]
                } else {
                    let n = items.len() as u16;
                    vec![self.req(kind, n)]
                }
            }
            MavMessage::MISSION_REQUEST_LIST(_) => vec![MavMessage::MISSION_COUNT(MISSION_COUNT_DATA {
                count: self.list(kind).len() as u16,
                target_system: self.gcs_sysid,
                target_component: 190,
                mission_type: kind.wire(),
                opaque_id: self.generation,
            })],
            MavMessage::MISSION_REQUEST_INT(r) => match self.list(kind).get(r.seq as usize) {
                Some(it) => vec![it.to_wire(r.seq, self.gcs_sysid, kind)],
                None => vec![self.ack(kind, MavMissionResult::MAV_MISSION_INVALID_SEQUENCE)],
            },
            MavMessage::MISSION_CLEAR_ALL(_) => {
                self.list_mut(kind).clear();
                self.generation += 1;
                vec![self.ack(kind, MavMissionResult::MAV_MISSION_ACCEPTED)]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<MissionItem> {
        let h = LatLon::new(9.05, 7.49);
        vec![
            MissionItem::home_placeholder(h),
            MissionItem::takeoff(20.0),
            MissionItem::waypoint(h.offset(100.0, 0.0), 30.0, 0.0),
            MissionItem::waypoint(h.offset(100.0, 100.0), 30.0, 2.0),
            MissionItem::rtl(),
        ]
    }

    /// Pump messages between GCS state machine and vehicle server, dropping every `drop_nth` message.
    fn pump_upload(drop_nth: usize) -> (Upload, MissionServer) {
        let mut up = Upload::new(1, MissionKind::Mission, sample());
        let mut srv = MissionServer { gcs_sysid: 255, ..Default::default() };
        let mut t = 0;
        let mut to_vehicle = up.start(t);
        let mut n = 0usize;
        for _ in 0..500 {
            let mut to_gcs = vec![];
            for m in to_vehicle.drain(..) {
                n += 1;
                if drop_nth > 0 && n.is_multiple_of(drop_nth) {
                    continue;
                }
                to_gcs.extend(srv.on_message(&m));
            }
            for m in to_gcs {
                to_vehicle.extend(up.on_message(&m, t));
            }
            t += 500;
            to_vehicle.extend(up.tick(t));
            if matches!(up.state, TransferState::Done | TransferState::Failed(_)) {
                break;
            }
        }
        (up, srv)
    }

    #[test]
    fn upload_then_download_roundtrip() {
        let (up, mut srv) = pump_upload(0);
        assert_eq!(up.state, TransferState::Done);
        assert_eq!(srv.mission.len(), 5);
        assert_eq!(srv.mission[1].command, MavCmd::MAV_CMD_NAV_TAKEOFF);
        let mut dl = Download::new(1, MissionKind::Mission);
        let mut to_v = dl.start(0);
        for _ in 0..50 {
            let mut to_g = vec![];
            for m in to_v.drain(..) {
                to_g.extend(srv.on_message(&m));
            }
            for m in to_g {
                to_v.extend(dl.on_message(&m, 0));
            }
            if dl.state == TransferState::Done {
                break;
            }
        }
        assert_eq!(dl.state, TransferState::Done);
        assert_eq!(dl.items.len(), 5);
        assert_eq!(dl.items[2].position().unwrap().lat_e7(), sample()[2].position().unwrap().lat_e7());
    }

    #[test]
    fn upload_survives_packet_loss() {
        let (up, srv) = pump_upload(3); // drop every 3rd message to the vehicle
        assert_eq!(up.state, TransferState::Done);
        assert_eq!(srv.mission.len(), 5);
    }

    #[test]
    fn fence_type_is_separate_from_mission() {
        let mut srv = MissionServer { gcs_sysid: 255, ..Default::default() };
        let mut up = Upload::new(1, MissionKind::Fence, vec![MissionItem::rtl()]);
        let mut q = up.start(0);
        for _ in 0..10 {
            let r: Vec<_> = q.drain(..).flat_map(|m| srv.on_message(&m)).collect();
            q = r.iter().flat_map(|m| up.on_message(m, 0)).collect();
        }
        assert_eq!(up.state, TransferState::Done);
        assert_eq!(srv.fence.len(), 1);
        assert!(srv.mission.is_empty());
    }

    #[test]
    fn upload_times_out_without_vehicle() {
        let mut up = Upload::new(1, MissionKind::Mission, sample());
        up.start(0);
        let mut t = 0;
        for _ in 0..20 {
            t += ITEM_TIMEOUT_MS;
            up.tick(t);
        }
        assert!(matches!(up.state, TransferState::Failed(_)));
    }
}
