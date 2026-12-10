//! Replay link: feeds a recorded `.tlog` into a normal session, so replays use exactly the same
//! pipeline (codec → vehicle state → map + HUD) as a live flight. Outbound traffic is discarded.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use core_proto::tlog::{Replay, read_all};
use tokio::sync::mpsc;

use crate::{BufPool, LinkIo, LinkKind};

/// Playback control shared with the UI: speed ×100 (100 = real time), 0 = paused.
#[derive(Clone, Default)]
pub struct ReplayControl {
    pub speed_x100: Arc<AtomicU32>,
    pub seek_permille: Arc<AtomicU32>,
}

pub fn open_replay(path: &Path, ctl: ReplayControl) -> std::io::Result<(LinkIo, u64)> {
    let recs = read_all(std::fs::File::open(path)?)?;
    let mut rp = Replay::new(recs, 1.0);
    let duration = rp.duration_us();
    let pool = BufPool::new(32);
    let (in_tx, in_rx) = mpsc::channel(512);
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
    ctl.speed_x100.store(100, Ordering::Relaxed);
    ctl.seek_permille.store(u32::MAX, Ordering::Relaxed);
    let p = pool.clone();
    tokio::spawn(async move {
        let mut elapsed_us: u64 = 0;
        let tick = Duration::from_millis(20);
        loop {
            while let Ok(b) = out_rx.try_recv() {
                p.put(b); // GCS heartbeats etc. go nowhere during replay
            }
            let seek = ctl.seek_permille.swap(u32::MAX, Ordering::Relaxed);
            if seek != u32::MAX {
                rp.seek_fraction(seek as f64 / 1000.0);
                elapsed_us = (rp.duration_us() as f64 * seek as f64 / 1000.0) as u64;
            }
            let speed = ctl.speed_x100.load(Ordering::Relaxed) as u64;
            elapsed_us += tick.as_micros() as u64 * speed / 100;
            for r in rp.due(elapsed_us) {
                let mut v = p.get();
                v.extend_from_slice(&r.frame);
                if in_tx.send(v).await.is_err() {
                    return;
                }
            }
            if rp.finished() && in_tx.is_closed() {
                return;
            }
            tokio::time::sleep(tick).await;
        }
    });
    Ok((LinkIo { kind: LinkKind::Replay, tx: out_tx, rx: in_rx, pool }, duration))
}
