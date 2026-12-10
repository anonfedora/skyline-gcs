//! `core-link`: one [`Link`] abstraction for every transport; the rest of the app is link-agnostic.
//!
//! | Link              | Where the bytes come from                                            |
//! |-------------------|----------------------------------------------------------------------|
//! | [`udp::UdpLink`]  | Wi-Fi telemetry bridges, PC SITL (default port 14550)                |
//! | [`tcp::TcpLink`]  | SITL TCP 5760, ESP32/MAVLink routers; auto-reconnect with backoff    |
//! | [`bridge`]        | USB serial (usb-serial-for-android) and Bluetooth SPP, pushed in via JNI |
//! | [`internal_pair`] | the built-in simulator (`core-sim`), in-process, zero copies to the OS |
//!
//! MAVLink is parsed on Rust tokio threads, never on the Android UI thread.

pub mod bridge;
pub mod manual;
pub mod pool;
pub mod quality;
pub mod reconnect;
pub mod replay;
pub mod session;
pub mod tcp;
pub mod udp;

use tokio::sync::mpsc;

pub use pool::BufPool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Udp,
    Tcp,
    UsbSerial,
    BluetoothSpp,
    InternalSim,
    Replay,
}

impl LinkKind {
    /// Simulated links relax only the *permit* check (policy input, not a code branch).
    pub fn is_simulated(self) -> bool {
        matches!(self, LinkKind::InternalSim | LinkKind::Replay)
    }
}

/// Bidirectional byte pipe produced by opening a link. Each `Vec<u8>` is one read/datagram,
/// not necessarily one MAVLink frame (the codec's framer handles reassembly).
pub struct LinkIo {
    pub kind: LinkKind,
    pub tx: mpsc::Sender<Vec<u8>>,
    pub rx: mpsc::Receiver<Vec<u8>>,
    pub pool: BufPool,
}

pub trait Link: Send + 'static {
    fn kind(&self) -> LinkKind;
    /// Spawns the transport tasks on the current tokio runtime.
    fn open(self: Box<Self>, pool: BufPool) -> std::io::Result<LinkIo>;
}

/// In-process link pair for the built-in simulator: (gcs side, vehicle side).
pub fn internal_pair(capacity: usize) -> (LinkIo, LinkIo) {
    let (a_tx, b_rx) = mpsc::channel(capacity);
    let (b_tx, a_rx) = mpsc::channel(capacity);
    let pool = BufPool::new(64);
    (
        LinkIo { kind: LinkKind::InternalSim, tx: a_tx, rx: a_rx, pool: pool.clone() },
        LinkIo { kind: LinkKind::InternalSim, tx: b_tx, rx: b_rx, pool },
    )
}
