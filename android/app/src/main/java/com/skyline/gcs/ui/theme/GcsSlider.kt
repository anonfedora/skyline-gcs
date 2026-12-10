package com.skyline.gcs.ui.theme

import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/**
 * Material3 1.4's default Slider track draws a small dot at the track's end regardless of value
 * ("stop indicator") — on our thin HUD-style sliders it reads as a stray mark floating off on its
 * own. Same control otherwise; just without that dot.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GcsSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
) {
    Slider(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        valueRange = valueRange,
        track = { state -> SliderDefaults.Track(sliderState = state, drawStopIndicator = null) },
    )
}
