package com.skyline.gcs.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import com.skyline.gcs.ui.theme.GcsSlider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.skyline.gcs.SkylineApp
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.input.GamepadMappingScreen
import com.skyline.gcs.ui.avoidance.AvoidanceConfig
import kotlinx.coroutines.launch

@Composable
fun SettingsScreen(store: AppSettings, s: Settings, repo: CoreRepository) {
    val scope = rememberCoroutineScope()
    fun set(f: (Settings) -> Settings) = scope.launch { store.update(f, s) }
    var section by remember { mutableStateOf("general") }
    Row(Modifier.fillMaxSize()) {
        Column(Modifier.width(170.dp).padding(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf("general" to "General", "controller" to "Controller", "gamepad" to "Gamepad", "safety" to "Safety limits", "avoid" to "Avoidance", "pairing" to "Link security").forEach { (k, l) ->
                FilterChip(selected = section == k, onClick = { section = k }, label = { Text(l) })
            }
        }
        Column(Modifier.weight(1f).padding(12.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            when (section) {
                "general" -> {
                    Toggle("Sunlight mode (max contrast, thick lines)", s.sunlightMode) { v -> set { it.copy(sunlightMode = v) } }
                    Toggle("Metric units", s.metric) { v -> set { it.copy(metric = v) } }
                    Toggle("Spoken alerts", s.spokenAlerts) { v -> set { it.copy(spokenAlerts = v) }; SkylineApp.instance.alerts.enabled = v }
                    var pilot by remember { mutableStateOf(s.pilotName) }
                    OutlinedTextField(pilot, { pilot = it }, label = { Text("Pilot name (flight records)") }, singleLine = true)
                    Button(onClick = { set { it.copy(pilotName = pilot) } }) { Text("Save") }
                    Text("Keep logs for ${s.retentionDays} days (exported before deletion)")
                    GcsSlider(s.retentionDays.toFloat(), { v -> set { it.copy(retentionDays = v.toInt()) } }, valueRange = 7f..365f)
                }
                "controller" -> {
                    Text("Stick mode")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { StickMode.entries.forEach { m -> FilterChip(selected = s.stickMode == m, onClick = { set { it.copy(stickMode = m) } }, label = { Text(m.name) }) } }
                    Text("Rates")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { RatePreset.entries.forEach { r -> FilterChip(selected = s.rates == r, onClick = { set { it.copy(rates = r) } }, label = { Text(r.name.lowercase()) }) } }
                    Text("Deadzone %.0f%%".format(s.deadzone * 100)); GcsSlider(s.deadzone, { v -> set { it.copy(deadzone = v) } }, valueRange = 0f..0.2f)
                    Toggle("Haptic detents", s.haptics) { v -> set { it.copy(haptics = v) } }
                    Toggle("Tilt-to-steer (right stick from phone tilt)", s.tiltToSteer) { v -> set { it.copy(tiltToSteer = v) } }
                }
                "gamepad" -> GamepadMappingScreen(SkylineApp.instance.gamepad)
                "safety" -> {
                    Text("These are app-side planning limits. The drone's own fence and failsafes (FENCE_*, FS_*, BATT_FS_*) are what actually protect the flight; the checklist verifies them before arming.", style = MaterialTheme.typography.bodySmall)
                    Text("Altitude ceiling ${s.ceilingM.toInt()} m (NCAA default 400 ft ≈ 122 m — check your permit)")
                    GcsSlider(s.ceilingM, { v -> set { it.copy(ceilingM = v) } }, valueRange = 20f..122f)
                    Text("Max distance from home ${s.maxDistanceM.toInt()} m (visual line of sight)")
                    GcsSlider(s.maxDistanceM, { v -> set { it.copy(maxDistanceM = v) } }, valueRange = 100f..2000f)
                    Text("Min terrain clearance ${s.minTerrainClearanceM.toInt()} m")
                    GcsSlider(s.minTerrainClearanceM, { v -> set { it.copy(minTerrainClearanceM = v) } }, valueRange = 5f..60f)
                    HorizontalDivider()
                    Button(onClick = { repo.command { setParam("FENCE_ALT_MAX", s.ceilingM) } }) { Text("Write ceiling to drone (FENCE_ALT_MAX)") }
                }
                "avoid" -> AvoidanceConfig(repo)
                "pairing" -> {
                    Text("MAVLink 2 message signing: commands from other phones/radios are rejected once paired. The same passphrase must be set on the drone (MAVProxy `signing setup`, Mission Planner, or here while connected over USB).", style = MaterialTheme.typography.bodySmall)
                    var pass by remember { mutableStateOf("") }
                    OutlinedTextField(pass, { pass = it }, label = { Text("Signing passphrase") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(enabled = pass.length >= 8, onClick = { repo.core.setSigningPassphrase(pass) }) { Text("Enable signing") }
                        Button(onClick = { repo.core.setSigningPassphrase(null) }) { Text("Disable") }
                    }
                }
            }
        }
    }
}

@Composable
private fun Toggle(label: String, value: Boolean, onChange: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) { Switch(value, onChange); Text(label) }
}
