package com.skyline.gcs.ui.controller

import com.skyline.gcs.settings.RatePreset
import com.skyline.gcs.settings.StickMode
import kotlin.math.abs
import kotlin.math.sign

/** Pure stick maths (unit-tested in StickShapingTest). */
object StickShaping {
    /** Deadzone with rescale so output is continuous: |x|<dz → 0, then 0..1. */
    fun deadzone(x: Float, dz: Float): Float {
        val a = abs(x)
        if (a <= dz) return 0f
        return sign(x) * ((a - dz) / (1f - dz)).coerceAtMost(1f)
    }

    /** ArduPilot/Betaflight-style expo: out = (1-e)·x + e·x³. */
    fun expo(x: Float, e: Float): Float = (1f - e) * x + e * x * x * x

    fun shape(x: Float, dz: Float, preset: RatePreset): Float = expo(deadzone(x.coerceIn(-1f, 1f), dz), preset.expo) * preset.scale

    /** Throttle stick 0..1 never scaled down (beginners still need full climb authority). */
    fun throttle(x: Float, dz: Float): Float {
        val c = x - 0.5f
        return (0.5f + deadzone(c * 2f, dz) / 2f).coerceIn(0f, 1f)
    }

    data class Axes(val roll: Float, val pitch: Float, val throttle: Float, val yaw: Float)

    /**
     * Map the two on-screen sticks to axes. Mode 2: left = throttle/yaw, right = pitch/roll.
     * Mode 1: left = pitch/yaw, right = throttle/roll. Stick y is up-positive here.
     */
    fun map(mode: StickMode, lx: Float, ly: Float, rx: Float, ry: Float): Axes = when (mode) {
        StickMode.MODE2 -> Axes(roll = rx, pitch = ry, throttle = (ly + 1f) / 2f, yaw = lx)
        StickMode.MODE1 -> Axes(roll = rx, pitch = ly, throttle = (ry + 1f) / 2f, yaw = lx)
    }

    /** MANUAL_CONTROL ranges: x pitch ±1000, y roll ±1000, z throttle 0..1000, r yaw ±1000. */
    fun toManual(a: Axes, dz: Float, preset: RatePreset): ShortArray = shortArrayOf(
        (shape(a.pitch, dz, preset) * 1000f).toInt().toShort(),
        (shape(a.roll, dz, preset) * 1000f).toInt().toShort(),
        (throttle(a.throttle, dz) * 1000f).toInt().toShort(),
        (shape(a.yaw, dz, preset) * 1000f).toInt().toShort(),
    )
}
