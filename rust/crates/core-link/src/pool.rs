//! Tiny buffer pool so steady-state telemetry does not allocate per packet.

use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct BufPool {
    inner: Arc<Mutex<Vec<Vec<u8>>>>,
    max: usize,
}

impl BufPool {
    pub fn new(max: usize) -> Self {
        Self { inner: Arc::new(Mutex::new(Vec::with_capacity(max))), max }
    }

    pub fn get(&self) -> Vec<u8> {
        self.inner.lock().ok().and_then(|mut v| v.pop()).unwrap_or_else(|| Vec::with_capacity(512))
    }

    pub fn put(&self, mut b: Vec<u8>) {
        b.clear();
        if let Ok(mut v) = self.inner.lock()
            && v.len() < self.max
        {
            v.push(b);
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|v| v.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reuses_capacity() {
        let p = BufPool::new(2);
        let mut b = p.get();
        b.extend_from_slice(&[0; 300]);
        let cap = b.capacity();
        p.put(b);
        let b2 = p.get();
        assert!(b2.is_empty() && b2.capacity() == cap);
    }
}
