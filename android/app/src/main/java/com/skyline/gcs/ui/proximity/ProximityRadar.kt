package com.skyline.gcs.ui.proximity

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import com.skyline.gcs.ui.theme.LocalHud
import uniffi.skyline_core.VehicleSnapshot
import kotlin.math.cos
import kotlin.math.sin

/**
 * 360° proximity radar from OBSTACLE_DISTANCE / DISTANCE_SENSOR (nearest return + bearing are
 * reduced in Rust). Sound + vibration come from SpokenAlerts on the ObstacleNear alert.
 * Avoidance itself runs on the flight controller (AVOID_*, OA_*), never on the phone.
 */
@Composable
fun ProximityRadar(s: VehicleSnapshot?, modifier: Modifier = Modifier) {
    val hud = LocalHud.current
    Canvas(modifier) {
        val r = size.minDimension / 2
        val c = center
        drawCircle(hud.panel, r, c)
        for (ring in 1..3) drawCircle(hud.line.copy(alpha = 0.4f), r * ring / 3f, c, style = Stroke(1f))
        drawCircle(hud.accent, 5f, c)
        val d = s?.nearestObstacleM ?: -1f
        if (d >= 0f && d < 30f) {
            val f = (d / 30f).coerceIn(0.05f, 1f)
            val a = Math.toRadians((s!!.nearestObstacleBearingDeg - 90.0)) // 0° = nose (up)
            val p = Offset(c.x + (r * f * cos(a)).toFloat(), c.y + (r * f * sin(a)).toFloat())
            val col = when { d < 3f -> hud.danger; d < 8f -> hud.warn; else -> hud.ok }
            drawCircle(col, 9f, p)
            drawLine(col, c, p, 3f)
        }
    }
}
