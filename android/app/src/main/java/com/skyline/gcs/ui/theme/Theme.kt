package com.skyline.gcs.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/** HUD palette, separate from Material so instruments stay legible in both modes. */
data class HudColors(
    val sky: Color, val ground: Color, val line: Color, val text: Color, val ok: Color,
    val warn: Color, val danger: Color, val accent: Color, val panel: Color, val strokeScale: Float,
)

val DarkHud = HudColors(
    sky = Color(0xFF1E4E79), ground = Color(0xFF5A3E22), line = Color(0xFFF8FAFC), text = Color(0xFFF1F5F9),
    ok = Color(0xFF22C55E), warn = Color(0xFFF59E0B), danger = Color(0xFFEF4444), accent = Color(0xFF38BDF8),
    panel = Color(0xB3000000), strokeScale = 1f,
)

/**
 * "Sunlight mode": maximum contrast for midday Nigerian sun on cheap LCDs — pure black/white,
 * saturated status colours, thicker strokes, no translucency.
 */
val SunlightHud = HudColors(
    sky = Color(0xFF0050FF), ground = Color(0xFF7A4A00), line = Color.White, text = Color.White,
    ok = Color(0xFF00FF44), warn = Color(0xFFFFD000), danger = Color(0xFFFF1A1A), accent = Color(0xFF00E5FF),
    panel = Color.Black, strokeScale = 1.8f,
)

val LocalHud = staticCompositionLocalOf { DarkHud }

@Composable
fun SkylineTheme(sunlight: Boolean, content: @Composable () -> Unit) {
    val scheme = if (sunlight) darkColorScheme(
        primary = Color(0xFF00E5FF), background = Color.Black, surface = Color.Black,
        onSurface = Color.White, onBackground = Color.White, error = Color(0xFFFF1A1A),
    ) else darkColorScheme(
        primary = Color(0xFF38BDF8), background = Color(0xFF0B1220), surface = Color(0xFF111A2B),
        onSurface = Color(0xFFE2E8F0), onBackground = Color(0xFFE2E8F0),
    )
    androidx.compose.runtime.CompositionLocalProvider(LocalHud provides if (sunlight) SunlightHud else DarkHud) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}
