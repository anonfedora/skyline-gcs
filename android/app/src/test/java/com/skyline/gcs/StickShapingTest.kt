package com.skyline.gcs

import com.skyline.gcs.settings.RatePreset
import com.skyline.gcs.settings.StickMode
import com.skyline.gcs.ui.controller.StickShaping
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class StickShapingTest {
    @Test fun deadzoneIsContinuousAndRescaled() {
        assertEquals(0f, StickShaping.deadzone(0.04f, 0.05f), 0f)
        assertEquals(0f, StickShaping.deadzone(0.05f, 0.05f), 1e-6f)
        assertEquals(1f, StickShaping.deadzone(1f, 0.05f), 1e-6f)
        assertEquals(-1f, StickShaping.deadzone(-1f, 0.05f), 1e-6f)
        assertTrue(StickShaping.deadzone(0.06f, 0.05f) < 0.02f)
    }

    @Test fun expoKeepsEndpointsAndSoftensCentre() {
        assertEquals(1f, StickShaping.expo(1f, 0.4f), 1e-6f)
        assertEquals(-1f, StickShaping.expo(-1f, 0.4f), 1e-6f)
        assertTrue(StickShaping.expo(0.3f, 0.4f) < 0.3f)
    }

    @Test fun mode2MapsThrottleLeft() {
        val a = StickShaping.map(StickMode.MODE2, lx = 0.2f, ly = -1f, rx = 0.5f, ry = -0.5f)
        assertEquals(0f, a.throttle, 1e-6f)
        assertEquals(0.2f, a.yaw, 1e-6f)
        assertEquals(0.5f, a.roll, 1e-6f)
        assertEquals(-0.5f, a.pitch, 1e-6f)
    }

    @Test fun mode1MapsThrottleRight() {
        val a = StickShaping.map(StickMode.MODE1, lx = 0f, ly = 0.7f, rx = 0f, ry = 1f)
        assertEquals(1f, a.throttle, 1e-6f)
        assertEquals(0.7f, a.pitch, 1e-6f)
    }

    @Test fun manualControlRanges() {
        val m = StickShaping.toManual(StickShaping.Axes(roll = 1f, pitch = -1f, throttle = 0.5f, yaw = 0f), 0.05f, RatePreset.EXPERT)
        assertEquals(-1000, m[0].toInt())
        assertEquals(1000, m[1].toInt())
        assertEquals(500, m[2].toInt())
        assertEquals(0, m[3].toInt())
        val beginner = StickShaping.toManual(StickShaping.Axes(1f, 0f, 1f, 0f), 0.05f, RatePreset.BEGINNER)
        assertEquals(500, beginner[1].toInt()) // beginner rate scale 0.5
        assertEquals(1000, beginner[2].toInt()) // throttle never scaled down
    }
}
