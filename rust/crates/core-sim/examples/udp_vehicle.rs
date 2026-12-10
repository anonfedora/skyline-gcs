//! The built-in simulator as a standalone UDP MAVLink vehicle — lets PC tools (QGroundControl,
//! Mission Planner, MAVProxy, the pymavlink SITL runner) talk to it like to ArduPilot SITL.
//!
//! ```sh
//! cargo run -p core-sim --example udp_vehicle --release -- 127.0.0.1:5770 [speedup] [seconds]
//! ```
//! The vehicle listens on the given address and replies to whoever sent the last packet.

use std::net::UdpSocket;
use std::time::{Duration, Instant};

use core_sim::DT;
use core_sim::vehicle::{SimConfig, SimVehicle};

fn main() {
    let mut args = std::env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1:5770".into());
    let speed: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let max_s: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(f64::INFINITY);
    let sock = UdpSocket::bind(&addr).expect("bind");
    sock.set_nonblocking(true).unwrap();
    println!("skyline sim vehicle on udp {addr} (x{speed})");

    let mut v = SimVehicle::new(SimConfig::default());
    let mut peer = None;
    let mut buf = [0u8; 2048];
    let start = Instant::now();
    let mut sim_t = 0.0;
    let mut out = Vec::with_capacity(8192);
    loop {
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            peer = Some(from);
            v.handle_bytes(&buf[..n]);
        }
        let target = start.elapsed().as_secs_f64() * speed;
        let mut steps = 0;
        while sim_t < target && steps < 400 {
            v.step();
            sim_t += DT;
            steps += 1;
        }
        v.drain_output_into(&mut out);
        if let Some(p) = peer {
            // Keep datagrams under typical MTU.
            for chunk in out.chunks(1200) {
                let _ = sock.send_to(chunk, p);
            }
        }
        out.clear();
        if sim_t > max_s {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
