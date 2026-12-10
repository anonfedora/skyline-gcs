//! MAVLink codec.
//!
//! * [`Framer`] turns an arbitrary byte stream (USB serial, Bluetooth, TCP, or UDP datagrams)
//!   into complete frames. It never allocates per frame: it reuses one growable buffer and
//!   writes frames into a caller-supplied scratch `Vec`.
//! * [`Codec`] encodes with a per-link sequence counter and optional MAVLink 2 signing,
//!   and decodes/verifies frames.
//!
//! Signing keys follow the MAVProxy/Mission Planner convention: `key = SHA-256(passphrase)`,
//! so a key paired in this app also works in other ground stations.

use mavlink::{MavHeader, MavlinkReader, SigningConfig, SigningData};
use sha2::{Digest, Sha256};

use crate::MavMessage;

const STX_V1: u8 = 0xFE;
const STX_V2: u8 = 0xFD;
const V2_HEADER: usize = 10;
const V1_HEADER: usize = 6;
const CRC: usize = 2;
const SIG: usize = 13;
const IFLAG_SIGNED: u8 = 0x01;

/// Streaming frame extractor with automatic resynchronisation on garbage.
#[derive(Default)]
pub struct Framer {
    buf: Vec<u8>,
    start: usize,
    pub bytes_dropped: u64,
}

impl Framer {
    pub fn new() -> Self {
        Self { buf: Vec::with_capacity(4096), start: 0, bytes_dropped: 0 }
    }

    pub fn push(&mut self, data: &[u8]) {
        // Compact lazily so we don't memmove on every push.
        if self.start > 0 && self.start * 2 > self.buf.len() {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        self.buf.extend_from_slice(data);
    }

    /// Copies the next candidate frame into `out`. Returns false when more bytes are needed.
    /// The caller validates CRC by decoding; on failure call [`Framer::reject`] to resync.
    pub fn next_frame(&mut self, out: &mut Vec<u8>) -> bool {
        loop {
            let avail = &self.buf[self.start..];
            let Some(pos) = avail.iter().position(|&b| b == STX_V1 || b == STX_V2) else {
                self.bytes_dropped += avail.len() as u64;
                self.start = self.buf.len();
                return false;
            };
            self.bytes_dropped += pos as u64;
            self.start += pos;
            let avail = &self.buf[self.start..];
            if avail.len() < 3 {
                return false;
            }
            // MAVLink 2 defines only the "signed" incompat flag; anything else is a false STX.
            if avail[0] == STX_V2 && avail[2] & !IFLAG_SIGNED != 0 {
                self.start += 1;
                self.bytes_dropped += 1;
                continue;
            }
            let len = avail[1] as usize;
            let total = if avail[0] == STX_V2 {
                V2_HEADER + len + CRC + if avail[2] & IFLAG_SIGNED != 0 { SIG } else { 0 }
            } else {
                V1_HEADER + len + CRC
            };
            if avail.len() < total {
                return false;
            }
            out.clear();
            out.extend_from_slice(&avail[..total]);
            self.start += total;
            return true;
        }
    }

    /// The last frame failed CRC/parse: rewind to one byte after its STX and keep scanning.
    pub fn reject(&mut self, frame_len: usize) {
        self.start = self.start + 1 - frame_len;
        self.bytes_dropped += 1;
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("frame failed CRC, parse or signature verification")]
    Invalid,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Derive a 32-byte MAVLink 2 signing key from a passphrase (MAVProxy compatible).
pub fn signing_key_from_passphrase(pass: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(pass.as_bytes()));
    out
}

pub struct Codec {
    pub system_id: u8,
    pub component_id: u8,
    seq: u8,
    signing: Option<SigningData>,
    framer: Framer,
    scratch: Vec<u8>,
    pub frames_ok: u64,
    pub frames_bad: u64,
}

pub struct Decoded {
    pub header: MavHeader,
    pub msg: MavMessage,
}

impl Codec {
    pub fn new(system_id: u8, component_id: u8) -> Self {
        Self {
            system_id,
            component_id,
            seq: 0,
            signing: None,
            framer: Framer::new(),
            scratch: Vec::with_capacity(300),
            frames_ok: 0,
            frames_bad: 0,
        }
    }

    /// Enable signing. `allow_unsigned=false` rejects unsigned/v1 traffic once paired.
    pub fn set_signing(&mut self, key: [u8; 32], link_id: u8, allow_unsigned: bool) {
        self.signing = Some(SigningData::from_config(SigningConfig::new(key, link_id, true, allow_unsigned)));
    }

    pub fn clear_signing(&mut self) {
        self.signing = None;
    }

    pub fn is_signing(&self) -> bool {
        self.signing.is_some()
    }

    /// Encode one message, appending the wire bytes to `out`.
    pub fn encode(&mut self, msg: &MavMessage, out: &mut Vec<u8>) -> Result<usize, CodecError> {
        let header = MavHeader { system_id: self.system_id as u32, component_id: self.component_id, sequence: self.seq };
        self.seq = self.seq.wrapping_add(1);
        mavlink::write_v2_msg_signed(out, header, msg, self.signing.as_ref()).map_err(|e| match e {
            mavlink::error::MessageWriteError::Io(io) => CodecError::Io(io),
            #[allow(unreachable_patterns)]
            _ => CodecError::Invalid,
        })
    }

    /// Feed raw bytes; calls `on_msg` for every valid message. Bad frames are skipped with resync.
    pub fn decode(&mut self, data: &[u8], mut on_msg: impl FnMut(Decoded)) {
        self.framer.push(data);
        let mut frame = std::mem::take(&mut self.scratch);
        while self.framer.next_frame(&mut frame) {
            match decode_frame(&frame, self.signing.as_ref()) {
                Some(d) => {
                    self.frames_ok += 1;
                    on_msg(d)
                }
                None => {
                    self.frames_bad += 1;
                    self.framer.reject(frame.len());
                }
            }
        }
        self.scratch = frame;
    }
}

fn decode_frame(frame: &[u8], signing: Option<&SigningData>) -> Option<Decoded> {
    let mut r = MavlinkReader::new(frame);
    match signing {
        Some(s) => r.read_any_message_signed::<MavMessage>(Some(s)).ok(),
        None => r.read_any_message::<MavMessage>().ok(),
    }
    .map(|(header, msg)| Decoded { header, msg })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect::*;

    fn hb() -> MavMessage {
        MavMessage::HEARTBEAT(HEARTBEAT_DATA {
            custom_mode: 5,
            mavtype: MavType::MAV_TYPE_QUADROTOR,
            autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
            system_status: MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
        })
    }

    #[test]
    fn roundtrip_split_and_garbage() {
        let mut tx = Codec::new(1, 1);
        let mut bytes = vec![0x00, 0x13, 0x37]; // garbage before
        tx.encode(&hb(), &mut bytes).unwrap();
        bytes.extend_from_slice(&[0xFD, 0x01]); // a fake STX + truncated junk
        tx.encode(&hb(), &mut bytes).unwrap();
        let mut rx = Codec::new(255, 190);
        let mut got = Vec::new();
        for chunk in bytes.chunks(3) {
            rx.decode(chunk, |d| got.push(d));
        }
        assert_eq!(got.len(), 2, "both heartbeats decoded despite junk");
        assert!(matches!(got[0].msg, MavMessage::HEARTBEAT(ref h) if h.custom_mode == 5));
        assert_eq!(got[1].header.sequence, 1);
    }

    #[test]
    fn signed_accept_and_reject() {
        let key = signing_key_from_passphrase("skyline-pairing-secret");
        let mut tx = Codec::new(1, 1);
        tx.set_signing(key, 0, false);
        let mut bytes = Vec::new();
        tx.encode(&hb(), &mut bytes).unwrap();

        let mut good = Codec::new(255, 190);
        good.set_signing(key, 0, false);
        let mut n = 0;
        good.decode(&bytes, |_| n += 1);
        assert_eq!(n, 1);

        let mut bad = Codec::new(255, 190);
        bad.set_signing(signing_key_from_passphrase("wrong"), 0, false);
        let mut m = 0;
        bad.decode(&bytes, |_| m += 1);
        assert_eq!(m, 0, "wrong key must reject");

        // Unsigned traffic rejected when allow_unsigned = false.
        let mut plain = Vec::new();
        Codec::new(1, 1).encode(&hb(), &mut plain).unwrap();
        let mut k = 0;
        good.decode(&plain, |_| k += 1);
        assert_eq!(k, 0);
    }
}
