//! Byte bridge for transports whose drivers live on the Kotlin side:
//! * USB serial telemetry radios (SiK 433/915 MHz, FTDI/CP210x/CH340/CDC-ACM) via usb-serial-for-android
//! * Bluetooth SPP (HC-05/HC-06 style MAVLink bridges)
//!
//! Kotlin reads the device on its own I/O thread and calls `push_inbound` (JNI, direct ByteBuffer,
//! no copy into the JVM heap); outbound frames are pulled with `pop_outbound_blocking`.

use std::sync::Mutex;

use tokio::sync::mpsc;

use crate::{BufPool, LinkIo, LinkKind};

pub struct BridgeHandle {
    inbound: mpsc::Sender<Vec<u8>>,
    outbound: Mutex<mpsc::Receiver<Vec<u8>>>,
    pool: BufPool,
}

pub fn byte_bridge(kind: LinkKind) -> (BridgeHandle, LinkIo) {
    assert!(matches!(kind, LinkKind::UsbSerial | LinkKind::BluetoothSpp));
    let pool = BufPool::new(64);
    let (in_tx, in_rx) = mpsc::channel(512);
    let (out_tx, out_rx) = mpsc::channel(512);
    (BridgeHandle { inbound: in_tx, outbound: Mutex::new(out_rx), pool: pool.clone() }, LinkIo { kind, tx: out_tx, rx: in_rx, pool })
}

impl BridgeHandle {
    /// Never blocks the caller's I/O thread; drops data if the session is badly behind.
    pub fn push_inbound(&self, data: &[u8]) -> bool {
        let mut v = self.pool.get();
        v.extend_from_slice(data);
        self.inbound.try_send(v).is_ok()
    }

    /// Blocks the Kotlin writer thread until a frame is ready (or the session closes -> None).
    pub fn pop_outbound_blocking(&self) -> Option<Vec<u8>> {
        self.outbound.lock().ok()?.blocking_recv()
    }

    pub fn recycle(&self, b: Vec<u8>) {
        self.pool.put(b);
    }
}
