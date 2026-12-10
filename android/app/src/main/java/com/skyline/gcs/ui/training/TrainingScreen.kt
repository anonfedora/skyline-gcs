package com.skyline.gcs.ui.training

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.skyline.gcs.core.CoreRepository
import kotlinx.coroutines.delay
import uniffi.skyline_core.DrillKind
import uniffi.skyline_core.LessonKind
import uniffi.skyline_core.ScoreRec

private data class LessonInfo(val kind: LessonKind, val title: String, val brief: String)

private val LESSONS = listOf(
    LessonInfo(LessonKind.HOVER, "1 · Hover", "Take off to 5 m and stay inside a 2 m circle for 30 s in a light breeze."),
    LessonInfo(LessonKind.SQUARE, "2 · Box", "Fly a 20 m square at 10 m, stopping at each corner."),
    LessonInfo(LessonKind.FIGURE_EIGHT, "3 · Figure eight", "Two 10 m circles at 8 m — coordinate yaw and roll."),
    LessonInfo(LessonKind.PRECISION_LANDING, "4 · Precision landing", "Land on the pad 15 m north, gently (<1 m/s), in gusty crosswind."),
    LessonInfo(LessonKind.RTL_IN_WIND, "5 · RTL in strong wind", "Fly 80 m downwind in 8 m/s wind, trigger RTL, watch it fight back."),
)

/**
 * Training mode: guided lessons scored in Rust from ground truth (identical on every phone),
 * plus failure drills injected into the simulated vehicle. Replays: every session is recorded
 * as a .tlog and can be replayed from Logs.
 */
@Composable
fun TrainingScreen(repo: CoreRepository, onFly: () -> Unit) {
    val ctx = androidx.compose.ui.platform.LocalContext.current
    var active by remember { mutableStateOf<LessonKind?>(null) }
    var score by remember { mutableStateOf<ScoreRec?>(null) }
    val drills = remember { mutableStateMapOf<DrillKind, Boolean>() }
    LaunchedEffect(active) { while (active != null) { delay(1000); score = repo.core.lessonScore() } }

    Column(Modifier.fillMaxSize().padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("Training", style = MaterialTheme.typography.headlineSmall)
        LESSONS.forEach { l ->
            Card { Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(Modifier.weight(1f)) { Text(l.title, style = MaterialTheme.typography.titleMedium); Text(l.brief) }
                Button(onClick = {
                    if (!repo.isSimulated()) repo.connectSimulator(trainingField = true)
                    repo.core.lessonStart(l.kind); active = l.kind; score = null
                    repo.core.startTlog(java.io.File(ctx.filesDir, "logs/training-${System.currentTimeMillis()}.tlog").apply { parentFile?.mkdirs() }.absolutePath)
                    onFly()
                }) { Text("Start") }
            } }
        }
        score?.let { s ->
            Card { Column(Modifier.padding(12.dp)) {
                Text("Score: ${s.points}/100 " + "★".repeat(s.stars.toInt()) + "☆".repeat(3 - s.stars.toInt()), style = MaterialTheme.typography.titleLarge)
                s.details.forEach { Text("• $it") }
                OutlinedButton(onClick = { repo.core.stopTlog(); active = null }) { Text("Finish & save replay") }
            } }
        }
        Text("Failure drills (simulator only)", style = MaterialTheme.typography.titleMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf(DrillKind.GPS_LOSS to "GPS loss", DrillKind.LOW_BATTERY to "Low battery", DrillKind.LINK_LOSS to "Link loss").forEach { (d, label) ->
                FilterChip(selected = drills[d] == true, onClick = {
                    val on = drills[d] != true; drills[d] = on; repo.core.simDrill(d, on)
                }, label = { Text(label) })
            }
        }
        Text("Expected: GPS loss → LAND (EKF failsafe); low battery → RTL; link loss → RTL after 5 s (FS_GCS_TIMEOUT). Practise recognising each from the HUD and voice alerts.", style = MaterialTheme.typography.bodySmall)
    }
}
