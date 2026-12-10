//! Record a simulated flight as a .tlog, then replay it through the *same* session pipeline the
//! app uses for live drones (replay link → codec → vehicle state → UI snapshots).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_link::replay::{ReplayControl, open_replay};
use core_link::session::{self, SessionListener};
use core_proto::mission::{MissionKind, TransferState};
use core_proto::modes::FlightMode;
use core_proto::tlog::TlogWriter;
use core_proto::vehicle::{Alert, Snapshot};
use core_sim::harness::Harness;
use core_sim::vehicle::SimConfig;

#[derive(Default)]
struct Max {
    alt: Mutex<f32>,
    armed_seen: Mutex<bool>,
}
impl SessionListener for Max {
    fn on_snapshot(&self, s: &Snapshot) {
        let mut a = self.alt.lock().unwrap();
        *a = a.max(s.alt_rel_m);
        if s.armed {
            *self.armed_seen.lock().unwrap() = true;
        }
    }
    fn on_alert(&self, _: &Alert) {}
    fn on_transfer(&self, _: MissionKind, _: bool, _: &TransferState) {}
}

#[test]
fn record_then_replay_through_session() {
    // 1) Fly in the simulator, recording every byte the vehicle sends (what a GCS would log).
    let path = std::env::temp_dir().join("skyline-replay-test.tlog");
    {
        let mut h = Harness::new(SimConfig::default());
        let mut w = TlogWriter::new(std::fs::File::create(&path).unwrap());
        let mut t_us = 1_700_000_000_000_000u64;
        h.set_mode(FlightMode::Guided);
        assert!(h.arm());
        h.takeoff(12.0);
        for i in 0..(20 * 25) {
            // 20 s in 40 ms chunks; capture output before the harness decodes it.
            if i % 25 == 0 {
                h.send(&core_proto::commands::gcs_heartbeat()); // keep the GCS failsafe quiet
            }
            h.v.advance(0.04);
            let out = h.v.take_output();
            if !out.is_empty() {
                // one record per frame, as GCS tlogs do
                let mut framer = core_proto::codec::Framer::new();
                framer.push(&out);
                let mut f = vec![];
                while framer.next_frame(&mut f) {
                    w.record(t_us, &f).unwrap();
                }
            }
            t_us += 40_000;
        }
        w.flush().unwrap();
        assert!(h.v.phys.s.pos.z < -10.0, "flight reached altitude");
    }

    // 2) Replay at 8x through a normal session.
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = Arc::new(Max::default());
    let ctl = ReplayControl::default();
    let _g = rt.enter();
    let (io, dur_us) = open_replay(&path, ctl.clone()).unwrap();
    assert!((19_000_000..21_000_000).contains(&dur_us), "{dur_us}");
    let _session = session::spawn(io, listener.clone(), None);
    ctl.speed_x100.store(800, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(3200)); // 20 s of flight at 8x ≈ 2.5 s
    let max_alt = *listener.alt.lock().unwrap();
    assert!(max_alt > 10.0, "replayed altitude {max_alt}");
    assert!(*listener.armed_seen.lock().unwrap());
}
