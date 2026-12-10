//! Exponential backoff with jitter for TCP/Bluetooth reconnects on flaky links.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Backoff {
    pub base_ms: u64,
    pub max_ms: u64,
    attempt: u32,
    seed: u64,
}

impl Backoff {
    pub fn new(base_ms: u64, max_ms: u64) -> Self {
        Self { base_ms, max_ms, attempt: 0, seed: 0x9E37_79B9_7F4A_7C15 }
    }

    pub fn next_delay(&mut self) -> Duration {
        let exp = self.base_ms.saturating_mul(1u64 << self.attempt.min(16)).min(self.max_ms);
        self.attempt += 1;
        // xorshift jitter in [50%, 100%]
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        let jitter = exp / 2 + self.seed % (exp / 2 + 1);
        Duration::from_millis(jitter)
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grows_and_caps() {
        let mut b = Backoff::new(100, 5000);
        let d: Vec<_> = (0..10).map(|_| b.next_delay().as_millis() as u64).collect();
        assert!(d[0] <= 100 && d[0] >= 50);
        assert!(d.iter().all(|&x| x <= 5000));
        assert!(d[9] >= 2500);
        b.reset();
        assert!(b.next_delay().as_millis() <= 100);
    }
}
