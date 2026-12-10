package com.skyline.gcs.ui.sim

import android.view.Choreographer
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.core.NativeBridge
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.atan2

enum class SimCamera { CHASE, FPV, TOP_DOWN }

/** Reusable, allocation-free reader for the Rust render buffer (JNI fillRender). */
class RenderReader(private val handle: Long) {
    private val buf: ByteBuffer = ByteBuffer.allocateDirect(15 * 4).order(ByteOrder.LITTLE_ENDIAN)
    val v = FloatArray(15)
    fun read(): Boolean {
        if (handle == 0L || NativeBridge.fillRender(handle, -1.0, buf) < 15) return false
        buf.rewind(); buf.asFloatBuffer().get(v); return true
    }
    val north get() = v[1]; val east get() = v[2]; val down get() = v[3]
    val qw get() = v[4]; val qx get() = v[5]; val qy get() = v[6]; val qz get() = v[7]
    val armed get() = v[12] > 0.5f; val crashed get() = v[13] > 0.5f; val speed get() = v[14]
    val yawRad: Float get() = atan2(2f * (qw * qz + qx * qy), 1f - 2f * (qy * qy + qz * qz))
}

/**
 * Simulator view. Physics (400 Hz) and rendering are decoupled: each frame reads the latest
 * interpolated state from Rust. 3D (Filament) on capable phones, 2D top-down on low-end ones or
 * on request. Frame rate capped at 60/30 by [FrameGovernor].
 */
@Composable
fun SimView(repo: CoreRepository, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val governor = remember { FrameGovernor(ctx) }
    var use3d by remember { mutableStateOf(!governor.lowEnd) }
    var camera by remember { mutableStateOf(SimCamera.CHASE) }
    val reader = remember { RenderReader(repo.core.renderHandle().toLong()) }
    val frame = remember { mutableIntStateOf(0) }

    DisposableEffect(Unit) {
        val chor = Choreographer.getInstance()
        val cb = object : Choreographer.FrameCallback {
            override fun doFrame(t: Long) {
                governor.update(t)
                if (governor.shouldDraw(t) && reader.read()) { frame.intValue++; repo.core.lessonTick() }
                chor.postFrameCallback(this)
            }
        }
        chor.postFrameCallback(cb)
        onDispose { chor.removeFrameCallback(cb) }
    }

    Box(modifier) {
        if (use3d) Sim3DView(reader, frame, camera, Modifier.matchParentSize())
        else Sim2DView(reader, frame, Modifier.matchParentSize())
        Row(Modifier.align(Alignment.BottomStart).padding(8.dp)) {
            FilterChip(selected = !use3d, onClick = { use3d = !use3d }, label = { Text(if (use3d) "3D" else "2D") })
            if (use3d) SimCamera.entries.forEach { c -> FilterChip(selected = camera == c, onClick = { camera = c }, label = { Text(c.name.replace('_', ' ')) }) }
        }
    }
}

/** Low-end top-down view: grid, trail, drone arrow. Pure Canvas, no GPU 3D. */
@Composable
fun Sim2DView(r: RenderReader, frame: androidx.compose.runtime.MutableIntState, modifier: Modifier = Modifier) {
    val trail = remember { FloatArray(2 * 600) }
    val trailIdx = remember { intArrayOf(0, 0) }
    Canvas(modifier) {
        frame.intValue // subscribe
        drawRect(Color(0xFF14261A))
        val scale = 3f // px per metre
        val c = center
        val ox = r.east; val oy = r.north
        // grid every 10 m, scrolling with the drone
        val step = 10f * scale
        var gx = c.x - (ox * scale) % step - step * 20
        while (gx < size.width) { drawLine(Color(0x22FFFFFF), Offset(gx, 0f), Offset(gx, size.height)); gx += step }
        var gy = c.y + (oy * scale) % step - step * 20
        while (gy < size.height) { drawLine(Color(0x22FFFFFF), Offset(0f, gy), Offset(size.width, gy)); gy += step }
        // home
        drawCircle(Color(0xFFFACC15), 8f, Offset(c.x - ox * scale, c.y + oy * scale), style = Stroke(3f))
        // trail ring buffer (allocation-free)
        val i = trailIdx[0]; trail[i * 2] = r.east; trail[i * 2 + 1] = r.north
        trailIdx[0] = (i + 1) % 600; trailIdx[1] = minOf(trailIdx[1] + 1, 600)
        for (k in 0 until trailIdx[1]) {
            drawCircle(Color(0x8838BDF8), 2f, Offset(c.x + (trail[k * 2] - ox) * scale, c.y - (trail[k * 2 + 1] - oy) * scale))
        }
        rotate(Math.toDegrees(r.yawRad.toDouble()).toFloat(), c) {
            val p = androidx.compose.ui.graphics.Path().apply { moveTo(c.x, c.y - 18f); lineTo(c.x - 11f, c.y + 12f); lineTo(c.x + 11f, c.y + 12f); close() }
            drawPath(p, if (r.crashed) Color.Red else if (r.armed) Color(0xFF38BDF8) else Color.LightGray)
        }
        // altitude shadow
        drawCircle(Color(0x55000000), 10f + (-r.down).coerceIn(0f, 60f) / 3f, c, style = Stroke(2f))
    }
}
