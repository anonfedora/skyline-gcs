//! Onboard dataflash log download (LOG_REQUEST_LIST / LOG_ENTRY / LOG_REQUEST_DATA / LOG_DATA).
//! Requests in windows, tracks received 90-byte chunks, and re-requests gaps on timeout, so it
//! survives lossy SiK links.

use crate::MavMessage;
use crate::commands::{log_request_data, log_request_end, log_request_list};

#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub id: u16,
    pub size: u32,
    pub time_utc: u32,
}

#[derive(Default)]
pub struct LogList {
    pub entries: Vec<LogEntry>,
    pub expected: u16,
}

impl LogList {
    pub fn start(target: u8) -> MavMessage {
        log_request_list(target)
    }
    pub fn on_message(&mut self, m: &MavMessage) {
        if let MavMessage::LOG_ENTRY(e) = m {
            self.expected = e.num_logs;
            if e.num_logs > 0 && !self.entries.iter().any(|x| x.id == e.id) {
                self.entries.push(LogEntry { id: e.id, size: e.size, time_utc: e.time_utc });
            }
        }
    }
    pub fn complete(&self) -> bool {
        self.entries.len() as u16 >= self.expected
    }
}

pub struct LogDownload {
    pub target: u8,
    pub id: u16,
    pub size: u32,
    pub data: Vec<u8>,
    have: Vec<bool>,
    last_rx_ms: u64,
    pub done: bool,
}

const CHUNK: u32 = 90;
const WINDOW: u32 = 90 * 64;

impl LogDownload {
    pub fn new(target: u8, id: u16, size: u32) -> Self {
        let n = size.div_ceil(CHUNK) as usize;
        Self { target, id, size, data: vec![0; size as usize], have: vec![false; n], last_rx_ms: 0, done: size == 0 }
    }

    pub fn start(&mut self, now_ms: u64) -> Vec<MavMessage> {
        self.last_rx_ms = now_ms;
        vec![log_request_data(self.target, self.id, 0, WINDOW.min(self.size.max(1)))]
    }

    pub fn received_bytes(&self) -> u32 {
        (self.have.iter().filter(|h| **h).count() as u32 * CHUNK).min(self.size)
    }

    pub fn on_message(&mut self, m: &MavMessage, now_ms: u64) -> Vec<MavMessage> {
        let MavMessage::LOG_DATA(d) = m else { return vec![] };
        if d.id != self.id || self.done {
            return vec![];
        }
        self.last_rx_ms = now_ms;
        let ofs = d.ofs as usize;
        let n = (d.count as usize).min(self.data.len().saturating_sub(ofs));
        self.data[ofs..ofs + n].copy_from_slice(&d.data[..n]);
        if let Some(h) = self.have.get_mut(ofs / CHUNK as usize) {
            *h = true;
        }
        if self.have.iter().all(|h| *h) {
            self.done = true;
            return vec![log_request_end(self.target)];
        }
        // When a window completes, ask for the next missing region.
        let idx = ofs / CHUNK as usize;
        if (idx + 1).is_multiple_of((WINDOW / CHUNK) as usize) || ofs as u32 + n as u32 >= self.size {
            return self.request_missing();
        }
        vec![]
    }

    fn request_missing(&self) -> Vec<MavMessage> {
        match self.have.iter().position(|h| !*h) {
            Some(i) => {
                let ofs = i as u32 * CHUNK;
                vec![log_request_data(self.target, self.id, ofs, WINDOW.min(self.size - ofs))]
            }
            None => vec![],
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> Vec<MavMessage> {
        if self.done || now_ms - self.last_rx_ms < 1000 {
            return vec![];
        }
        self.last_rx_ms = now_ms;
        self.request_missing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect::*;

    /// Fake vehicle serving a log, dropping every 7th LOG_DATA.
    fn serve(log: &[u8], req: &MavMessage, n: &mut usize) -> Vec<MavMessage> {
        let MavMessage::LOG_REQUEST_DATA(r) = req else { return vec![] };
        let mut out = vec![];
        let mut ofs = r.ofs;
        while ofs < (r.ofs + r.count).min(log.len() as u32) {
            let c = (log.len() as u32 - ofs).min(90);
            let mut data = [0u8; 90];
            data[..c as usize].copy_from_slice(&log[ofs as usize..(ofs + c) as usize]);
            *n += 1;
            if !(*n).is_multiple_of(7) {
                out.push(MavMessage::LOG_DATA(LOG_DATA_DATA { ofs, id: r.id, count: c as u8, data }));
            }
            ofs += c;
        }
        out
    }

    #[test]
    fn downloads_with_loss() {
        let log: Vec<u8> = (0..20_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let mut dl = LogDownload::new(1, 3, log.len() as u32);
        let mut q = dl.start(0);
        let mut n = 0;
        let mut t = 0;
        for _ in 0..500 {
            let replies: Vec<_> = q.drain(..).flat_map(|m| serve(&log, &m, &mut n)).collect();
            for r in replies {
                q.extend(dl.on_message(&r, t));
            }
            t += 1500;
            q.extend(dl.tick(t));
            if dl.done {
                break;
            }
        }
        assert!(dl.done);
        assert_eq!(dl.data, log);
    }
}
