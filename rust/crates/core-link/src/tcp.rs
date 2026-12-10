//! TCP client link with automatic reconnect (exponential backoff). Vehicle/mission state lives in
//! the session, so reconnecting never loses it.

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use crate::reconnect::Backoff;
use crate::{BufPool, Link, LinkIo, LinkKind};

pub struct TcpLink {
    pub addr: SocketAddr,
}

impl Link for TcpLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Tcp
    }

    fn open(self: Box<Self>, pool: BufPool) -> std::io::Result<LinkIo> {
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(256);
        let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(256);
        let addr = self.addr;
        let p = pool.clone();
        tokio::spawn(async move {
            let mut backoff = Backoff::new(250, 5000);
            loop {
                let stream = match TcpStream::connect(addr).await {
                    Ok(s) => s,
                    Err(e) => {
                        log::info!("tcp connect {addr}: {e}");
                        tokio::time::sleep(backoff.next_delay()).await;
                        if in_tx.is_closed() {
                            return;
                        }
                        continue;
                    }
                };
                backoff.reset();
                let _ = stream.set_nodelay(true);
                let (mut rd, mut wr) = stream.into_split();
                let mut buf = [0u8; 2048];
                loop {
                    tokio::select! {
                        r = rd.read(&mut buf) => match r {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                let mut v = p.get();
                                v.extend_from_slice(&buf[..n]);
                                if in_tx.send(v).await.is_err() { return; }
                            }
                        },
                        o = out_rx.recv() => match o {
                            None => return,
                            Some(b) => {
                                let ok = wr.write_all(&b).await.is_ok();
                                p.put(b);
                                if !ok { break; }
                            }
                        },
                    }
                }
                log::info!("tcp {addr} dropped; reconnecting");
            }
        });
        Ok(LinkIo { kind: LinkKind::Tcp, tx: out_tx, rx: in_rx, pool })
    }
}
