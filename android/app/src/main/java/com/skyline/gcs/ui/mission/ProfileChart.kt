package com.skyline.gcs.ui.mission

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import uniffi.skyline_core.ProfileSample

/** Route profile: ground (brown fill) vs planned altitude (white), low-clearance points red. */
@Composable
fun ProfileChart(points: List<ProfileSample>, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        drawRect(Color(0xFF0B1220))
        if (points.size < 2) return@Canvas
        val maxD = points.last().distanceM.toFloat().coerceAtLeast(1f)
        val lo = points.minOf { minOf(it.groundMslM ?: it.plannedMslM, it.plannedMslM) } - 5f
        val hi = points.maxOf { maxOf(it.groundMslM ?: it.plannedMslM, it.plannedMslM) } + 5f
        fun x(d: Double) = (d.toFloat() / maxD) * size.width
        fun y(v: Float) = size.height - (v - lo) / (hi - lo) * size.height
        val ground = Path().apply {
            moveTo(0f, size.height)
            points.forEach { lineTo(x(it.distanceM), y(it.groundMslM ?: lo)) }
            lineTo(size.width, size.height); close()
        }
        drawPath(ground, Color(0xFF6B4F2A))
        for (i in 1 until points.size) {
            val a = points[i - 1]; val b = points[i]
            drawLine(if (b.low) Color(0xFFEF4444) else Color.White, Offset(x(a.distanceM), y(a.plannedMslM)), Offset(x(b.distanceM), y(b.plannedMslM)), 2f)
        }
        points.filter { it.low }.forEach { drawCircle(Color(0xFFEF4444), 3f, Offset(x(it.distanceM), y(it.plannedMslM))) }
    }
}
