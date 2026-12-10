//! Raw JNI hot paths (`com.skyline.gcs.core.NativeBridge`). These bypass UniFFI because they
//! run every display frame or on every serial read: no allocation, no serialization, no locks
//! on the stick path (a single atomic store).
//!
//! Handles are raw `Arc` pointers obtained from `GcsCore::{sticks_handle, render_handle,
//! connect_bridge}`; they stay valid while that connection exists. Kotlin must stop calling
//! them before `disconnect()` (the ViewModel owns this ordering).

use jni::JNIEnv;
use jni::objects::{JByteBuffer, JClass};
use jni::sys::{jdouble, jint, jlong, jshort};

use core_link::bridge::BridgeHandle;
use core_link::session::Shared;
use core_sim::runner::RenderBuffer;

/// # Safety
/// `handle` must come from `GcsCore::sticks_handle()` of a live connection.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_skyline_gcs_core_NativeBridge_setSticks(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    x: jshort,
    y: jshort,
    z: jshort,
    r: jshort,
    now_ms: jlong,
) {
    if handle == 0 {
        return;
    }
    // SAFETY: pointer from Arc::as_ptr on a Shared kept alive by the connection.
    let shared = unsafe { &*(handle as *const Shared) };
    shared.manual.set(x, y, z, r, now_ms as u64);
}

/// Push bytes read from USB serial / Bluetooth into the session. `buf` must be a direct ByteBuffer.
///
/// # Safety
/// `handle` must come from `GcsCore::connect_bridge()` of a live connection.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_skyline_gcs_core_NativeBridge_pushSerial(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    buf: JByteBuffer,
    len: jint,
) {
    if handle == 0 || len <= 0 {
        return;
    }
    let Ok(ptr) = env.get_direct_buffer_address(&buf) else { return };
    // SAFETY: direct buffer with at least `len` valid bytes, owned by Kotlin for the call.
    let data = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    let h = unsafe { &*(handle as *const BridgeHandle) };
    h.push_inbound(data);
}

/// Blocks until outbound bytes are ready; copies them into the direct buffer. Returns the byte
/// count, or -1 when the session closed (the Kotlin writer thread then exits).
///
/// # Safety
/// `handle` must come from `GcsCore::connect_bridge()` of a live connection.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_skyline_gcs_core_NativeBridge_popSerial(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    buf: JByteBuffer,
) -> jint {
    if handle == 0 {
        return -1;
    }
    let h = unsafe { &*(handle as *const BridgeHandle) };
    let (Ok(ptr), Ok(cap)) = (env.get_direct_buffer_address(&buf), env.get_direct_buffer_capacity(&buf)) else { return -1 };
    match h.pop_outbound_blocking() {
        Some(v) => {
            let n = v.len().min(cap);
            // SAFETY: ptr valid for `cap` bytes.
            unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), ptr, n) };
            h.recycle(v);
            n as jint
        }
        None => -1,
    }
}

/// Writes the interpolated simulator state into a direct ByteBuffer of ≥ 15 little-endian f32:
/// [t, n, e, d, qw, qx, qy, qz, m0, m1, m2, m3, armed, crashed, speed]. Called per rendered frame.
///
/// # Safety
/// `handle` must come from `GcsCore::render_handle()` of a live simulator connection.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_skyline_gcs_core_NativeBridge_fillRender(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    sim_time: jdouble,
    buf: JByteBuffer,
) -> jint {
    if handle == 0 {
        return 0;
    }
    let rb = unsafe { &*(handle as *const RenderBuffer) };
    let (Ok(ptr), Ok(cap)) = (env.get_direct_buffer_address(&buf), env.get_direct_buffer_capacity(&buf)) else { return 0 };
    if cap < 15 * 4 {
        return 0;
    }
    let s = if sim_time < 0.0 { rb.latest() } else { rb.sample(sim_time) };
    let v = [
        s.t as f32,
        s.pos[0] as f32,
        s.pos[1] as f32,
        s.pos[2] as f32,
        s.att[0] as f32,
        s.att[1] as f32,
        s.att[2] as f32,
        s.att[3] as f32,
        s.motors[0] as f32,
        s.motors[1] as f32,
        s.motors[2] as f32,
        s.motors[3] as f32,
        s.armed as u8 as f32,
        s.crashed as u8 as f32,
        (s.vel[0].hypot(s.vel[1])) as f32,
    ];
    // SAFETY: cap checked above; unaligned writes are fine for byte buffers.
    let out = unsafe { std::slice::from_raw_parts_mut(ptr, cap) };
    for (i, f) in v.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&f.to_le_bytes());
    }
    15
}
