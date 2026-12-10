//! Lockstep GCS↔simulator harness used by tests, `sim-tests` scenarios and the top-down debug
//! view. Everything goes through real MAVLink bytes and the same `core-proto` state machines the
//! app uses (codec, mission upload, command builders) — only time is accelerated.

use core_proto::MavMessage;
use core_proto::codec::Codec;
use core_proto::commands;
use core_proto::dialect::*;
use core_proto::mission::{MissionItem, MissionKind, TransferState, Upload};
use core_proto::modes::{Autopilot, FlightMode};
use core_proto::vehicle::{Alert, VehicleState};

use crate::runner::RenderState;
use crate::vehicle::{SimConfig, SimVehicle};

pub struct Harness {
    pub v: SimVehicle,
    pub gcs: Codec,
    pub state: VehicleState,
    pub alerts: Vec<Alert>,
    pub acks: Vec<(MavCmd, MavResult)>,
    pub texts: Vec<String>,
    pub trace: Vec<RenderState>,
    /// When false, the GCS stops sending heartbeats (simulates the phone losing the link).
    pub gcs_heartbeat: bool,
    pub manual: Option<(i16, i16, i16, i16)>,
    last_hb: f64,
    last_manual: f64,
    last_trace: f64,
}

impl Harness {
    pub fn new(cfg: SimConfig) -> Self {
        Self {
            v: SimVehicle::new(cfg),
            gcs: Codec::new(255, 190),
            state: VehicleState::new(),
            alerts: vec![],
            acks: vec![],
            texts: vec![],
            trace: vec![],
            gcs_heartbeat: true,
            manual: None,
            last_hb: -10.0,
            last_manual: -10.0,
            last_trace: -10.0,
        }
    }

    pub fn send(&mut self, m: &MavMessage) {
        let mut b = vec![];
        self.gcs.encode(m, &mut b).unwrap();
        self.v.handle_bytes(&b);
    }

    fn pump(&mut self) {
        let out = self.v.take_output();
        let now_ms = (self.v.time_s * 1000.0) as u64 + 1;
        let mut msgs = vec![];
        self.gcs.decode(&out, |d| msgs.push(d));
        for d in msgs {
            self.state.apply(d.header.system_id as u8, &d.msg, now_ms, &mut self.alerts);
            match &d.msg {
                MavMessage::COMMAND_ACK(a) => self.acks.push((a.command, a.result)),
                MavMessage::STATUSTEXT(t) => self.texts.push(t.text.to_str().unwrap_or("").trim_end_matches('\0').to_string()),
                _ => {}
            }
        }
    }

    /// Run for `secs` of simulated time, 20 ms at a time, with GCS heartbeat (1 Hz) and
    /// MANUAL_CONTROL (50 Hz) when set.
    pub fn run(&mut self, secs: f64) {
        let end = self.v.time_s + secs;
        while self.v.time_s < end {
            let t = self.v.time_s;
            if self.gcs_heartbeat && t - self.last_hb >= 1.0 {
                self.last_hb = t;
                self.send(&commands::gcs_heartbeat());
            }
            if let Some((x, y, z, r)) = self.manual
                && t - self.last_manual >= 0.02
            {
                self.last_manual = t;
                self.send(&commands::manual_control(1, x, y, z, r, 0));
            }
            self.v.advance(0.02);
            self.pump();
            if self.v.time_s - self.last_trace >= 0.1 {
                self.last_trace = self.v.time_s;
                self.trace.push(self.v.truth());
            }
        }
    }

    /// Run until `cond` or timeout; returns whether the condition was met.
    pub fn run_until(&mut self, timeout: f64, mut cond: impl FnMut(&Harness) -> bool) -> bool {
        let end = self.v.time_s + timeout;
        while self.v.time_s < end {
            self.run(0.1);
            if cond(self) {
                return true;
            }
        }
        false
    }

    pub fn set_mode(&mut self, m: FlightMode) {
        let msg = commands::set_mode(1, Autopilot::ArduCopter, m).unwrap();
        self.send(&msg);
        self.run(0.1);
    }

    pub fn arm(&mut self) -> bool {
        self.send(&commands::arm(1));
        self.run(0.2);
        self.v.fc.armed
    }

    pub fn takeoff(&mut self, alt: f32) {
        self.send(&commands::takeoff(1, alt));
        self.run(0.1);
    }

    /// Upload through the real mission protocol state machine.
    pub fn upload(&mut self, kind: MissionKind, items: Vec<MissionItem>) -> TransferState {
        let mut up = Upload::new(1, kind, items);
        let mut q = up.start(0);
        for i in 0..2000u64 {
            for m in q.drain(..) {
                self.send(&m);
            }
            self.v.advance(0.005);
            let out = self.v.take_output();
            let mut replies = vec![];
            self.gcs.decode(&out, |d| replies.push(d.msg));
            for r in replies {
                q.extend(up.on_message(&r, i * 5));
            }
            q.extend(up.tick(i * 5));
            if matches!(up.state, TransferState::Done | TransferState::Failed(_)) {
                break;
            }
        }
        up.state
    }

    pub fn up(&self) -> f64 {
        -self.v.phys.s.pos.z
    }

    pub fn dist_home(&self) -> f64 {
        self.v.phys.s.pos.truncate().length()
    }
}
