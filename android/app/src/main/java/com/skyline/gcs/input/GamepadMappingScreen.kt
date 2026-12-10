package com.skyline.gcs.input

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import com.skyline.gcs.ui.theme.GcsSlider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/**
 * Mapping screen: "move the stick you want for ROLL" auto-detects the axis with the largest
 * deflection; per-axis invert, deadzone and expo; live bars show the shaped output.
 */
@Composable
fun GamepadMappingScreen(input: GamepadInput) {
    val ctx = LocalContext.current
    var profile by remember { mutableStateOf(input.profile) }
    var learning by remember { mutableStateOf<Channel?>(null) }
    var tick by remember { mutableStateOf(0) }
    LaunchedEffect(Unit) { while (true) { delay(50); tick++ } }
    LaunchedEffect(learning, tick) {
        val ch = learning ?: return@LaunchedEffect
        val axes = input.lastAxes
        val best = axes.indices.maxByOrNull { kotlin.math.abs(axes[it]) } ?: return@LaunchedEffect
        if (kotlin.math.abs(axes[best]) > 0.7f) {
            profile = profile.copy(axes = profile.axes + (ch to (profile.axes[ch] ?: AxisMap(best)).copy(axis = best)))
            learning = null
        }
    }
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("Gamepads: " + GamepadInput.connectedGamepads().joinToString { it.name }.ifEmpty { "none connected" })
        Channel.entries.forEach { ch ->
            val m = profile.axes[ch]
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(ch.name, Modifier.width(90.dp))
                OutlinedButton(onClick = { learning = ch }) { Text(if (learning == ch) "Move stick…" else "Axis ${m?.axis ?: "-"}") }
                Checkbox(m?.invert ?: false, { v -> m?.let { profile = profile.copy(axes = profile.axes + (ch to it.copy(invert = v))) } })
                Text("inv")
                Text("DZ"); GcsSlider(m?.deadzone ?: 0.06f, { v -> m?.let { profile = profile.copy(axes = profile.axes + (ch to it.copy(deadzone = v))) } }, valueRange = 0f..0.3f, modifier = Modifier.width(110.dp))
                Text("Expo"); GcsSlider(m?.expo ?: 0.25f, { v -> m?.let { profile = profile.copy(axes = profile.axes + (ch to it.copy(expo = v))) } }, valueRange = 0f..0.8f, modifier = Modifier.width(110.dp))
                val raw = m?.let { input.lastAxes.getOrNull(it.axis) } ?: 0f
                tick.let { LinearProgressIndicator(progress = { ((raw + 1f) / 2f).coerceIn(0f, 1f) }, modifier = Modifier.width(100.dp)) }
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(profile.throttleCentred, { profile = profile.copy(throttleCentred = it) })
            Text("Throttle stick self-centres (centre = hold altitude)")
        }
        OutlinedButton(onClick = { input.save(ctx, profile) }) { Text("Save mapping") }
    }
}
