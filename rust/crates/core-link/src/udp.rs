//! UDP link. Server mode (default) binds 0.0.0.0:14550 and replies to whoever sent last —
//! the usual setup for Wi-Fi telemetry and `sim_vehicle.py --out=udp:<phone>:14550`.
//! Client mode sends to a fixed remote.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio::net::UdpSocket;
use tokio::sync::mpsc;

use crate::{BufPool, Link, LinkIo, LinkKind};

pub const DEFAULT_PORT: u16 = 14550;

pub struct UdpLink {
    pub bind: SocketAddr,
    pub remote: Option<SocketAddr>,
}

impl UdpLink {
    pub fn server(port: u16) -> Self {
        Self { bind: SocketAddr::from(([0, 0, 0, 0], port)), remote: None }
    }
    pub fn client(remote: SocketAddr) -> Self {
        Self { bind: SocketAddr::from(([0, 0, 0, 0], 0)), remote: Some(remote) }
    }
}

impl Link for UdpLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Udp
    }

    fn open(self: Box<Self>, pool: BufPool) -> std::io::Result<LinkIo> {
        let std_sock = std::net::UdpSocket::bind(self.bind)?;
        std_sock.set_nonblocking(true)?;
        let sock = Arc::new(UdpSocket::from_std(std_sock)?);
        let peer = Arc::new(Mutex::new(self.remote));
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(256);
        let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(256);

        let (rs, rp, rpool) = (sock.clone(), peer.clone(), pool.clone());
        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                match rs.recv_from(&mut buf).await {
                    Ok((n, from)) => {
                        if let Ok(mut p) = rp.lock() {
                            *p = Some(from);
                        }
                        let mut v = rpool.get();
                        v.extend_from_slice(&buf[..n]);
                        if in_tx.send(v).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => log::warn!("udp recv: {e}"),
                }
            }
        });

        let wpool = pool.clone();
        tokio::spawn(async move {
            while let Some(b) = out_rx.recv().await {
                let dest = peer.lock().ok().and_then(|p| *p);
                if let Some(d) = dest
                    && let Err(e) = sock.send_to(&b, d).await
                {
                    log::warn!("udp send: {e}");
                }
                wpool.put(b);
            }
        });

        Ok(LinkIo { kind: LinkKind::Udp, tx: out_tx, rx: in_rx, pool })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_server_learns_peer() {
        let pool = BufPool::new(8);
        let mut srv = Box::new(UdpLink::server(0));
        // bind to an ephemeral port we can discover
        let probe = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        srv.bind = SocketAddr::from(([127, 0, 0, 1], port));
        let mut s = srv.open(pool.clone()).unwrap();
        let mut c = Box::new(UdpLink::client(SocketAddr::from(([127, 0, 0, 1], port)))).open(pool).unwrap();
        c.tx.send(b"hello".to_vec()).await.unwrap();
        let got = s.rx.recv().await.unwrap();
        assert_eq!(got, b"hello");
        s.tx.send(b"back".to_vec()).await.unwrap();
        assert_eq!(c.rx.recv().await.unwrap(), b"back");
    }
}
