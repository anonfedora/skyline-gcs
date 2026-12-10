//! Real-time runner: physics on its own OS thread at a fixed 400 Hz, bridged to the app's
//! session through an internal [`LinkIo`]. Rendering is decoupled: the view reads two
//! consecutive physics states from a [`RenderBuffer`] and interpolates to display time, so a
//! 60/30 fps view (dropping to 30 fps under thermal pressure) never perturbs physics.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use core_link::LinkIo;

use crate::DT;
use crate::vehicle::{SimConfig, SimVehicle};
use crate::wind::WindConfig;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct RenderState {
    pub t: f64,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// w, x, y, z
    pub att: [f64; 4],
    pub motors: [f64; 4],
    pub armed: bool,
    pub crashed: bool,
    pub wind: [f64; 3],
}

#[derive(Default)]
pub struct RenderBuffer {
    inner: Mutex<(RenderState, RenderState)>,
}

impl RenderBuffer {
    pub fn push(&self, s: RenderState) {
        if let Ok(mut g) = self.inner.lock() {
            g.0 = g.1;
            g.1 = s;
        }
    }

    /// Interpolated state at simulated time `t` (clamped to the latest pair).
    pub fn sample(&self, t: f64) -> RenderState {
        let (a, b) = self.inner.lock().map(|g| *g).unwrap_or_default();
        if b.t <= a.t {
            return b;
        }
        let f = ((t - a.t) / (b.t - a.t)).clamp(0.0, 1.0);
        let lerp = |x: [f64; 3], y: [f64; 3]| [x[0] + (y[0] - x[0]) * f, x[1] + (y[1] - x[1]) * f, x[2] + (y[2] - x[2]) * f];
        let qa = DQuat::from_xyzw(a.att[1], a.att[2], a.att[3], a.att[0]);
        let qb = DQuat::from_xyzw(b.att[1], b.att[2], b.att[3], b.att[0]);
        let q = qa.slerp(qb, f);
        RenderState { t, pos: lerp(a.pos, b.pos), vel: lerp(a.vel, b.vel), att: [q.w, q.x, q.y, q.z], ..b }
    }

    pub fn latest(&self) -> RenderState {
        self.inner.lock().map(|g| g.1).unwrap_or_default()
    }
}

pub enum SimControl {
    Wind(WindConfig),
    GpsFault(bool),
    LinkDown(bool),
    BatterySoc(f64),
    Pause(bool),
    /// Time scale for training replays / fast-forward (1.0 = real time).
    Speed(f64),
    Reset(Box<SimConfig>),
    Stop,
}

pub struct SimRunner {
    pub render: Arc<RenderBuffer>,
    pub control: mpsc::Sender<SimControl>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SimRunner {
    /// `vehicle_io` is the vehicle end of `core_link::internal_pair`.
    pub fn start(cfg: SimConfig, mut vehicle_io: LinkIo) -> Self {
        let render = Arc::new(RenderBuffer::default());
        let (tx, rx) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let (r, run) = (render.clone(), running.clone());
        let thread = std::thread::Builder::new()
            .name("sim-physics".into())
            .spawn(move || {
                let mut v = SimVehicle::new(cfg);
                let mut paused = false;
                let mut speed = 1.0;
                let start = Instant::now();
                let mut sim_t = 0.0f64;
                let mut wall_offset = 0.0f64;
                let mut out = Vec::with_capacity(4096);
                while run.load(Ordering::Relaxed) {
                    while let Ok(c) = rx.try_recv() {
                        match c {
                            SimControl::Wind(w) => v.set_wind(w),
                            SimControl::GpsFault(f) => v.set_gps_fault(f),
                            SimControl::LinkDown(d) => v.link_down = d,
                            SimControl::BatterySoc(s) => v.set_battery_soc(s),
                            SimControl::Pause(p) => paused = p,
                            SimControl::Speed(s) => speed = s.clamp(0.1, 8.0),
                            SimControl::Reset(c) => v = SimVehicle::new(*c),
                            SimControl::Stop => return,
                        }
                    }
                    while let Ok(b) = vehicle_io.rx.try_recv() {
                        v.handle_bytes(&b);
                        vehicle_io.pool.put(b);
                    }
                    let wall = start.elapsed().as_secs_f64();
                    if paused {
                        wall_offset = wall - sim_t / speed;
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    let target = (wall - wall_offset) * speed;
                    let mut steps = 0;
                    while sim_t < target && steps < 40 {
                        v.step();
                        sim_t += DT;
                        steps += 1;
                    }
                    if steps > 0 {
                        r.push(v.truth());
                    }
                    v.drain_output_into(&mut out);
                    if !out.is_empty() {
                        let mut b = vehicle_io.pool.get();
                        b.extend_from_slice(&out);
                        out.clear();
                        let _ = vehicle_io.tx.try_send(b);
                    }
                    // Sleep until the next physics step is due (keeps CPU and battery use low).
                    let ahead = sim_t - (start.elapsed().as_secs_f64() - wall_offset) * speed;
                    if ahead > 0.0 {
                        std::thread::sleep(Duration::from_secs_f64((ahead / speed).min(0.01)));
                    }
                }
            })
            .expect("spawn sim thread");
        Self { render, control: tx, running, thread: Some(thread) }
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.control.send(SimControl::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for SimRunner {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Helpers for the views.
pub fn quat(rs: &RenderState) -> DQuat {
    DQuat::from_xyzw(rs.att[1], rs.att[2], rs.att[3], rs.att[0])
}

pub fn pos(rs: &RenderState) -> DVec3 {
    DVec3::from_array(rs.pos)
}
