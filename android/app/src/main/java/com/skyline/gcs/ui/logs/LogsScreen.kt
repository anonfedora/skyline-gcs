package com.skyline.gcs.ui.logs

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import com.skyline.gcs.ui.theme.GcsSlider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.skyline.gcs.core.CoreRepository
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Logs: local .tlog files (recorded automatically each connection; ~1-5 MB per flight) with
 * replay through the normal pipeline (map + HUD), and onboard dataflash download over MAVLink.
 */
@Composable
fun LogsScreen(repo: CoreRepository) {
    val ctx = LocalContext.current
    val dir = File(ctx.filesDir, "logs").apply { mkdirs() }
    var files by remember { mutableStateOf(dir.listFiles { f -> f.extension == "tlog" }?.sortedByDescending { it.lastModified() }.orEmpty()) }
    var replaying by remember { mutableStateOf<File?>(null) }
    var speed by remember { mutableFloatStateOf(1f) }
    var seek by remember { mutableFloatStateOf(0f) }
    val onboard by repo.onboardLogs.collectAsStateWithLifecycle()
    val prog by repo.logProgress.collectAsStateWithLifecycle()
    val fmt = remember { SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.UK) }

    Row(Modifier.fillMaxSize().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Telemetry logs (.tlog)", style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { repo.core.startTlog(File(dir, "flight-${System.currentTimeMillis()}.tlog").absolutePath) }) { Text("Start recording") }
                OutlinedButton(onClick = { repo.core.stopTlog(); files = dir.listFiles { f -> f.extension == "tlog" }?.sortedByDescending { it.lastModified() }.orEmpty() }) { Text("Stop") }
            }
            replaying?.let {
                Text("Replaying ${it.name}")
                Text("Speed ×%.1f".format(speed)); GcsSlider(speed, { v -> speed = v; repo.core.replayControl(v.toDouble(), null) }, valueRange = 0f..8f)
                Text("Position"); GcsSlider(seek, { v -> seek = v; repo.core.replayControl(speed.toDouble(), v.toDouble()) })
            }
            LazyColumn(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(files, key = { it.name }) { f ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("${fmt.format(Date(f.lastModified()))} · %.1f MB".format(f.length() / 1e6))
                        OutlinedButton(onClick = { repo.connectReplay(f.absolutePath); replaying = f; seek = 0f }) { Text("Replay") }
                    }
                }
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Onboard (dataflash) logs", style = MaterialTheme.typography.titleMedium)
            Button(onClick = { repo.core.listOnboardLogs() }) { Text("List logs on drone") }
            prog?.let { (p, done) -> LinearProgressIndicator(progress = { p }, modifier = Modifier.fillMaxWidth()); if (done) Text("Download complete") }
            LazyColumn {
                items(onboard, key = { it.id.toInt() }) { e ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("Log ${e.id} · %.1f MB".format(e.size.toLong() / 1e6))
                        OutlinedButton(onClick = { repo.core.downloadOnboardLog(e.id, e.size, File(dir, "dataflash-${e.id}.bin").absolutePath) }) { Text("Download") }
                    }
                }
            }
        }
    }
}
