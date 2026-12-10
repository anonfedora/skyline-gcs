package com.skyline.gcs.core

import java.nio.ByteBuffer

/**
 * Raw JNI hot paths into libskyline_core (see rust/crates/core-android/src/jni_hot.rs).
 * Everything else goes through the UniFFI-generated `uniffi.skyline_core.GcsCore`.
 *
 * Handles are only valid while the connection that produced them is open; callers stop using
 * them before calling `GcsCore.disconnect()`.
 */
object NativeBridge {
    init {
        System.loadLibrary("skyline_core")
    }

    /** Called once per display frame with the latest stick values. One atomic store in Rust. */
    @JvmStatic external fun setSticks(handle: Long, x: Short, y: Short, z: Short, r: Short, nowMs: Long)

    /** USB / Bluetooth reader thread → Rust. `buf` must be a direct ByteBuffer. */
    @JvmStatic external fun pushSerial(handle: Long, buf: ByteBuffer, len: Int)

    /** Writer thread blocks here until Rust has bytes; returns -1 when the session closed. */
    @JvmStatic external fun popSerial(handle: Long, buf: ByteBuffer): Int

    /** 15 little-endian floats: t, n, e, d, qw, qx, qy, qz, m0..m3, armed, crashed, speed. */
    @JvmStatic external fun fillRender(handle: Long, simTime: Double, buf: ByteBuffer): Int
}
