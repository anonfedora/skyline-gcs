package com.skyline.gcs.ui.sim

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.os.PowerManager

/**
 * Picks the simulator render rate. Physics always runs at 400 Hz in Rust; only drawing adapts.
 * - 60 fps on capable phones, 30 fps on low-RAM devices or under thermal pressure
 *   (PowerManager thermal headroom ≥ 0.85 or status ≥ MODERATE), recovering with hysteresis.
 * - Low-end devices default to the 2D top-down view.
 */
class FrameGovernor(ctx: Context) {
    private val pm = ctx.getSystemService(Context.POWER_SERVICE) as PowerManager
    private val am = ctx.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    val lowEnd: Boolean = am.isLowRamDevice || (am.memoryClass < 192) || Runtime.getRuntime().availableProcessors() < 6
    @Volatile var targetFps: Int = if (lowEnd) 30 else 60
        private set
    private var lastCheckNs = 0L

    init {
        if (Build.VERSION.SDK_INT >= 29) pm.addThermalStatusListener { status ->
            if (status >= PowerManager.THERMAL_STATUS_MODERATE) targetFps = 30
        }
    }

    /** Call once per frame; cheap (re-samples headroom at most every 2 s). */
    fun update(frameTimeNanos: Long) {
        if (frameTimeNanos - lastCheckNs < 2_000_000_000L) return
        lastCheckNs = frameTimeNanos
        if (Build.VERSION.SDK_INT >= 30) {
            val headroom = pm.getThermalHeadroom(10)
            targetFps = when {
                headroom.isNaN() -> targetFps
                headroom >= 0.85f -> 30
                headroom < 0.65f && !lowEnd && pm.currentThermalStatus < PowerManager.THERMAL_STATUS_MODERATE -> 60
                else -> targetFps
            }
        }
    }

    /** Frame skipping for 30 fps on a 60/90/120 Hz display. */
    private var lastDrawNs = 0L
    fun shouldDraw(frameTimeNanos: Long): Boolean {
        val period = 1_000_000_000L / targetFps
        if (frameTimeNanos - lastDrawNs >= period - 2_000_000L) { lastDrawNs = frameTimeNanos; return true }
        return false
    }
}
