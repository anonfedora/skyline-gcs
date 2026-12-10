package com.skyline.gcs.ui.controller

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.SystemClock
import android.view.Choreographer
import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import com.skyline.gcs.core.NativeBridge
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.ui.theme.LocalHud
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

/**
 * Lock-free stick state. Pointer handlers write floats; the Choreographer callback reads the
 * latest values once per frame and makes ONE JNI call. Nothing allocates per frame.
 */
class StickState {
    @Volatile var lx = 0f; @Volatile var ly = -1f // throttle starts at bottom (Mode 2)
    @Volatile var rx = 0f; @Volatile var ry = 0f
    @Volatile var tiltRoll = 0f; @Volatile var tiltPitch = 0f
    @Volatile var drawTick = 0 // bumps to trigger redraw of the stick knobs
}

/**
 * Two independent multi-touch sticks. The right stick spring-centres; the throttle (left in
 * Mode 2) holds position. Haptic detents at centre and edges.
 */
@Composable
fun VirtualSticks(state: StickState, settings: Settings, handle: Long, modifier: Modifier = Modifier) {
    val view = LocalView.current
    val hud = LocalHud.current
    val throttleOnLeft = settings.stickMode == com.skyline.gcs.settings.StickMode.MODE2

    // ---- Per-frame sampler (Choreographer) → latest-value-only MANUAL_CONTROL via JNI ----
    DisposableEffect(handle, settings) {
        val chor = Choreographer.getInstance()
        val out = ShortArray(4)
        val cb = object : Choreographer.FrameCallback {
            override fun doFrame(frameTimeNanos: Long) {
                var rx = state.rx; var ry = state.ry
                if (settings.tiltToSteer) { rx = state.tiltRoll; ry = state.tiltPitch }
                val a = StickShaping.map(settings.stickMode, state.lx, state.ly, rx, ry)
                val m = StickShaping.toManual(a, settings.deadzone, settings.rates)
                m.copyInto(out)
                NativeBridge.setSticks(handle, out[0], out[1], out[2], out[3], SystemClock.uptimeMillis())
                chor.postFrameCallback(this)
            }
        }
        if (handle != 0L) chor.postFrameCallback(cb)
        onDispose { chor.removeFrameCallback(cb) }
    }

    // ---- Optional tilt-to-steer (game rotation vector: no magnetometer jitter) ----
    DisposableEffect(settings.tiltToSteer) {
        val sm = view.context.getSystemService(Context.SENSOR_SERVICE) as SensorManager
        val rot = FloatArray(9); val ori = FloatArray(3)
        val l = object : SensorEventListener {
            override fun onSensorChanged(e: SensorEvent) {
                SensorManager.getRotationMatrixFromVector(rot, e.values)
                SensorManager.getOrientation(rot, ori)
                // Landscape: device pitch → roll stick, device roll → pitch stick; ±25° = full stick.
                state.tiltRoll = (ori[1] / 0.436f).coerceIn(-1f, 1f)
                state.tiltPitch = (-ori[2] / 0.436f - 0.0f).coerceIn(-1f, 1f)
            }
            override fun onAccuracyChanged(s: Sensor?, a: Int) {}
        }
        if (settings.tiltToSteer) sm.registerListener(l, sm.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR), SensorManager.SENSOR_DELAY_GAME)
        onDispose { sm.unregisterListener(l) }
    }

    Row(modifier.fillMaxSize()) {
        StickPad(
            Modifier.weight(1f).fillMaxHeight().semantics { contentDescription = "left stick" },
            springY = !throttleOnLeft, settings.haptics,
            read = { state.lx to state.ly }, write = { x, y -> state.lx = x; state.ly = y },
            hud.accent, hud.line,
        )
        Box(Modifier.weight(0.6f))
        StickPad(
            Modifier.weight(1f).fillMaxHeight().semantics { contentDescription = "right stick" },
            springY = throttleOnLeft, settings.haptics,
            read = { state.rx to state.ry }, write = { x, y -> state.rx = x; state.ry = y },
            hud.accent, hud.line,
        )
    }
}

@Composable
private fun StickPad(
    modifier: Modifier, springY: Boolean, haptics: Boolean,
    read: () -> Pair<Float, Float>, write: (Float, Float) -> Unit,
    knob: androidx.compose.ui.graphics.Color, ring: androidx.compose.ui.graphics.Color,
) {
    val view = LocalView.current
    val redraw = remember { androidx.compose.runtime.mutableIntStateOf(0) }
    Canvas(
        modifier.pointerInput(springY) {
            awaitPointerEventScope {
                var owner: PointerId? = null
                var lastDetent = 0
                while (true) {
                    val ev = awaitPointerEvent()
                    for (ch in ev.changes) {
                        if (owner == null && ch.pressed) owner = ch.id
                        if (ch.id != owner) continue // independent pointer per pad
                        val r = min(size.width, size.height) * 0.4f
                        val cx = size.width / 2f; val cy = size.height / 2f
                        if (ch.pressed) {
                            var x = ((ch.position.x - cx) / r).coerceIn(-1f, 1f)
                            var y = (-(ch.position.y - cy) / r).coerceIn(-1f, 1f)
                            val d = hypot(x, y)
                            if (d > 1f) { x /= d; y /= d }
                            write(x, y)
                            // Haptic detents: centre and edges.
                            val detent = when { abs(x) < 0.04f && abs(y) < 0.04f -> 1; d >= 0.98f -> 2; else -> 0 }
                            if (haptics && detent != 0 && detent != lastDetent) view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                            lastDetent = detent
                            ch.consume()
                        } else {
                            val (_, y) = read()
                            write(0f, if (springY) 0f else y) // spring-centre; throttle axis holds
                            owner = null
                        }
                        redraw.intValue++
                    }
                }
            }
        }
    ) {
        redraw.intValue // read state so the knob redraws
        val r = min(size.width, size.height) * 0.4f
        val c = Offset(size.width / 2, size.height / 2)
        drawCircle(ring.copy(alpha = 0.35f), r, c, style = Stroke(3f))
        drawCircle(ring.copy(alpha = 0.15f), r * 0.04f, c)
        val (x, y) = read()
        drawCircle(knob.copy(alpha = 0.85f), r * 0.28f, Offset(c.x + x * r, c.y - y * r))
    }
}
