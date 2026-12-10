package com.skyline.gcs.ui.hud

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.sp
import com.skyline.gcs.ui.theme.HudColors
import com.skyline.gcs.ui.theme.LocalHud
import uniffi.skyline_core.VehicleSnapshot
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * The whole HUD in ONE Canvas: artificial horizon, compass, speed + altitude tapes, battery,
 * GPS, link quality, flight mode, home distance. A single draw pass per snapshot (≤30 Hz) is far
 * cheaper on low-end phones than dozens of composables recomposing independently. Drawn as an
 * overlay above video (never burned into the stream).
 *
 * @param transparentHorizon draw only lines (no sky/ground fill) when shown over live video.
 */
@Composable
fun HudCanvas(s: VehicleSnapshot?, metric: Boolean, transparentHorizon: Boolean, modifier: Modifier = Modifier) {
    val hud = LocalHud.current
    val tm = rememberTextMeasurer()
    val styles = remember(hud) {
        HudText(
            small = TextStyle(color = hud.text, fontSize = 11.sp, fontWeight = FontWeight.SemiBold),
            big = TextStyle(color = hud.text, fontSize = 16.sp, fontWeight = FontWeight.Bold),
        )
    }
    // safeDrawing stays non-zero for the display cutout / gesture-nav zone even though the
    // system bars themselves are hidden, so the compass and status bar never get sliced by them.
    val density = LocalDensity.current
    val topInset = WindowInsets.safeDrawing.getTop(density).toFloat()
    val bottomInset = WindowInsets.safeDrawing.getBottom(density).toFloat()
    Canvas(modifier) {
        val snap = s
        if (snap == null) {
            drawText(tm, "NO TELEMETRY", Offset(size.width / 2 - 50f, size.height / 2), styles.big.copy(color = hud.danger))
            return@Canvas
        }
        horizon(snap, hud, transparentHorizon)
        val k = if (metric) 1f else 3.28084f
        tape(tm, styles, hud, Offset(24f, size.height * 0.2f), Size(64f, size.height * 0.6f), snap.groundSpeedMs * k, if (metric) "m/s" else "ft/s", left = true)
        tape(tm, styles, hud, Offset(size.width - 88f, size.height * 0.2f), Size(64f, size.height * 0.6f), snap.altRelM * k, if (metric) "m" else "ft", left = false)
        compass(tm, styles, hud, snap.headingDeg, topInset)
        statusBar(tm, styles, hud, snap, metric, bottomInset)
    }
}

private data class HudText(val small: TextStyle, val big: TextStyle)

private fun DrawScope.horizon(s: VehicleSnapshot, hud: HudColors, transparent: Boolean) {
    val c = center
    val pxPerDeg = size.height / 60f
    rotate(-s.rollDeg, c) {
        translate(0f, s.pitchDeg * pxPerDeg) {
            val big = size.maxDimension * 2
            if (!transparent) {
                drawRect(hud.sky, Offset(c.x - big, c.y - big), Size(big * 2, big))
                drawRect(hud.ground, Offset(c.x - big, c.y), Size(big * 2, big))
            }
            drawLine(hud.line, Offset(c.x - big, c.y), Offset(c.x + big, c.y), 2f * hud.strokeScale)
            for (p in -30..30 step 10) if (p != 0) {
                val y = c.y - p * pxPerDeg
                val w = if (p % 20 == 0) 80f else 50f
                drawLine(hud.line, Offset(c.x - w, y), Offset(c.x + w, y), 1.5f * hud.strokeScale)
            }
        }
    }
    // Fixed aircraft symbol
    val w = 60f
    drawLine(hud.warn, Offset(c.x - w, c.y), Offset(c.x - 15f, c.y), 4f * hud.strokeScale)
    drawLine(hud.warn, Offset(c.x + 15f, c.y), Offset(c.x + w, c.y), 4f * hud.strokeScale)
    drawCircle(hud.warn, 4f, c)
}

private fun DrawScope.tape(tm: TextMeasurer, st: HudText, hud: HudColors, at: Offset, sz: Size, value: Float, unit: String, left: Boolean) {
    drawRect(hud.panel, at, sz)
    val pxPerUnit = sz.height / 40f
    clipRect(at.x, at.y, at.x + sz.width, at.y + sz.height) {
        val base = value.roundToInt()
        for (v in base - 22..base + 22) {
            val y = at.y + sz.height / 2 - (v - value) * pxPerUnit
            val major = v % 5 == 0
            val x0 = if (left) at.x + sz.width - (if (major) 14f else 7f) else at.x
            drawLine(hud.line, Offset(x0, y), Offset(x0 + if (major) 14f else 7f, y), 1.5f)
            if (major && v % 10 == 0) drawText(tm, "$v", Offset(at.x + 6f, y - 7f), st.small)
        }
    }
    val box = Rect(at.x - 4f, at.y + sz.height / 2 - 14f, at.x + sz.width + 4f, at.y + sz.height / 2 + 14f)
    drawRect(Color.Black, box.topLeft, box.size)
    drawRect(hud.accent, box.topLeft, box.size, style = Stroke(2f))
    drawText(tm, "%.1f".format(value), Offset(box.left + 6f, box.top + 4f), st.big)
    drawText(tm, unit, Offset(at.x, at.y + sz.height + 4f), st.small)
}

private fun DrawScope.compass(tm: TextMeasurer, st: HudText, hud: HudColors, heading: Float, topInset: Float) {
    val w = size.width * 0.5f
    val x0 = (size.width - w) / 2
    val y = 10f + topInset
    drawRect(hud.panel, Offset(x0, y), Size(w, 34f))
    val pxPerDeg = w / 90f
    clipRect(x0, y, x0 + w, y + 34f) {
        for (d in (heading.toInt() - 50)..(heading.toInt() + 50)) {
            if (d % 5 != 0) continue
            val x = size.width / 2 + (d - heading) * pxPerDeg
            val dd = ((d % 360) + 360) % 360
            drawLine(hud.line, Offset(x, y + 22f), Offset(x, y + if (d % 15 == 0) 34f else 28f), 1.5f)
            if (dd % 45 == 0) drawText(tm, when (dd) { 0 -> "N"; 90 -> "E"; 180 -> "S"; 270 -> "W"; else -> "$dd" }, Offset(x - 6f, y + 2f), st.small)
        }
    }
    val p = Path().apply { moveTo(size.width / 2, y + 34f); lineTo(size.width / 2 - 7f, y + 46f); lineTo(size.width / 2 + 7f, y + 46f); close() }
    drawPath(p, hud.warn)
}

private fun DrawScope.statusBar(tm: TextMeasurer, st: HudText, hud: HudColors, s: VehicleSnapshot, metric: Boolean, bottomInset: Float) {
    val y = size.height - 30f - bottomInset
    drawRect(hud.panel, Offset(0f, y - 6f), Size(size.width, 36f))
    val batt = s.batteryPct.toInt()
    val battColor = when { batt < 0 -> hud.text; batt <= 15 -> hud.danger; batt <= 30 -> hud.warn; else -> hud.ok }
    val gpsColor = if (s.gpsFix.toInt() >= 3 && s.hdop < 1.5f) hud.ok else if (s.gpsFix.toInt() >= 3) hud.warn else hud.danger
    val linkColor = when { !s.connected -> hud.danger; s.linkLossPct > 15f -> hud.warn; else -> hud.ok }
    val dist = if (metric) "%.0f m".format(s.distanceHomeM) else "%.0f ft".format(s.distanceHomeM * 3.28084f)
    val items = listOf(
        (if (s.armed) "ARMED" else "DISARMED") to (if (s.armed) hud.danger else hud.ok),
        s.modeLabel to hud.accent,
        "BAT ${if (batt >= 0) "$batt%" else "--"} ${"%.1f".format(s.batteryV)}V" to battColor,
        "GPS ${s.satellites} HDOP %.1f".format(s.hdop) to gpsColor,
        "LINK ${100 - s.linkLossPct.roundToInt()}%${if (s.rssi.toInt() > 0) " RSSI ${s.rssi}" else ""}" to linkColor,
        "HOME $dist" to hud.text,
        "VS %+.1f".format(s.climbMs) to hud.text,
    )
    var x = 12f
    for ((t, c) in items) {
        drawText(tm, t, Offset(x, y), st.big.copy(color = c))
        x += tm.measure(t, st.big).size.width + 28f
    }
    if (s.nearestObstacleM in 0f..10f) {
        drawText(tm, "OBSTACLE %.1f m @ %.0f°".format(s.nearestObstacleM, s.nearestObstacleBearingDeg), Offset(size.width / 2 - 90f, 60f), st.big.copy(color = hud.danger))
    }
    if (abs(s.rollDeg) > 45f) drawText(tm, "BANK", Offset(size.width / 2 - 20f, size.height / 2 + 40f), st.big.copy(color = hud.danger))
}
