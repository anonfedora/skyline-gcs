//! `.tlog` recording and replay, compatible with Mission Planner / MAVProxy / QGC:
//! each record is an 8-byte big-endian UNIX timestamp in microseconds followed by one raw
//! MAVLink frame. ~1-5 MB per typical flight at our stream rates.

use std::io::{self, BufWriter, Read, Write};

use crate::codec::Framer;

pub struct TlogWriter<W: Write> {
    out: BufWriter<W>,
    pub bytes_written: u64,
}

impl<W: Write> TlogWriter<W> {
    pub fn new(w: W) -> Self {
        Self { out: BufWriter::with_capacity(64 * 1024, w), bytes_written: 0 }
    }

    /// `frames` may contain several concatenated frames (e.g. one UDP datagram); each gets a header.
    pub fn record(&mut self, unix_us: u64, frame: &[u8]) -> io::Result<()> {
        self.out.write_all(&unix_us.to_be_bytes())?;
        self.out.write_all(frame)?;
        self.bytes_written += 8 + frame.len() as u64;
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TlogRecord {
    pub unix_us: u64,
    pub frame: Vec<u8>,
}

/// Reads a whole tlog into records. Robust to truncated tails.
pub fn read_all<R: Read>(mut r: R) -> io::Result<Vec<TlogRecord>> {
    let mut buf = vec![];
    r.read_to_end(&mut buf)?;
    let mut out = vec![];
    let mut i = 0;
    while i + 8 + 3 <= buf.len() {
        let ts = u64::from_be_bytes(buf[i..i + 8].try_into().unwrap());
        let mut framer = Framer::new();
        framer.push(&buf[i + 8..(i + 8 + 280).min(buf.len())]);
        let mut f = vec![];
        if !framer.next_frame(&mut f) || framer.bytes_dropped > 0 {
            break; // corrupt/truncated
        }
        i += 8 + f.len();
        out.push(TlogRecord { unix_us: ts, frame: f });
    }
    Ok(out)
}

/// Replay clock: yields records whose timestamp is due at `speed`× real time.
pub struct Replay {
    records: Vec<TlogRecord>,
    idx: usize,
    t0_log: u64,
    pub speed: f64,
}

impl Replay {
    pub fn new(records: Vec<TlogRecord>, speed: f64) -> Self {
        let t0_log = records.first().map(|r| r.unix_us).unwrap_or(0);
        Self { records, idx: 0, t0_log, speed }
    }

    pub fn duration_us(&self) -> u64 {
        self.records.last().map(|r| r.unix_us - self.t0_log).unwrap_or(0)
    }

    /// All frames due at `elapsed_us` of playback.
    pub fn due(&mut self, elapsed_us: u64) -> &[TlogRecord] {
        let start = self.idx;
        let log_t = self.t0_log + (elapsed_us as f64 * self.speed) as u64;
        while self.idx < self.records.len() && self.records[self.idx].unix_us <= log_t {
            self.idx += 1;
        }
        &self.records[start..self.idx]
    }

    pub fn seek_fraction(&mut self, f: f64) {
        let t = self.t0_log + (self.duration_us() as f64 * f.clamp(0.0, 1.0)) as u64;
        self.idx = self.records.partition_point(|r| r.unix_us < t);
    }

    pub fn finished(&self) -> bool {
        self.idx >= self.records.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Codec;
    use crate::commands::gcs_heartbeat;

    #[test]
    fn write_read_replay() {
        let mut c = Codec::new(1, 1);
        let mut file = vec![];
        {
            let mut w = TlogWriter::new(&mut file);
            for i in 0..10u64 {
                let mut f = vec![];
                c.encode(&gcs_heartbeat(), &mut f).unwrap();
                w.record(1_000_000 + i * 100_000, &f).unwrap();
            }
            w.flush().unwrap();
        }
        file.extend_from_slice(&[0, 1, 2]); // truncated tail
        let recs = read_all(&file[..]).unwrap();
        assert_eq!(recs.len(), 10);
        let mut rp = Replay::new(recs, 2.0);
        assert_eq!(rp.due(0).len(), 1);
        assert_eq!(rp.due(250_000).len(), 5); // 2x speed: log t = +500 ms -> records 1..=5
        rp.seek_fraction(1.0);
        assert!(rp.due(10_000_000).len() <= 1);
        assert!(rp.finished());
    }
}
