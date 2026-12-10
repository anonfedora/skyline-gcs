package com.skyline.gcs.ui.avoidance

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.skyline.gcs.core.CoreRepository

private data class P(val id: String, val label: String, val help: String)

/** ArduPilot proximity / avoidance / path-planning parameters (avoidance runs ON the drone). */
private val PARAMS = listOf(
    P("PRX1_TYPE", "Proximity sensor type", "e.g. 5 = RPLidar A2, 10 = SITL, 2 = MAVLink (OBSTACLE_DISTANCE from companion)"),
    P("AVOID_ENABLE", "Avoidance sources (bitmask)", "1 fence, 2 proximity, 4 beacon fence; 7 = all"),
    P("AVOID_MARGIN", "Avoid margin (m)", "distance to keep from obstacles in Loiter/AltHold"),
    P("AVOID_BEHAVE", "Behaviour", "0 slide along obstacle, 1 stop"),
    P("AVOID_DIST_MAX", "Look-ahead distance (m)", "start slowing this far from obstacles"),
    P("OA_TYPE", "Path planner", "0 off, 1 BendyRuler, 2 Dijkstra (fences only), 3 Dijkstra+BendyRuler"),
    P("OA_MARGIN_MAX", "Planner margin (m)", "clearance the planner aims for"),
    P("OA_BR_LOOKAHEAD", "BendyRuler look-ahead (m)", "how far ahead BendyRuler probes"),
    P("OA_DB_SIZE", "Obstacle database size", "points kept in the obstacle DB"),
)

@Composable
fun AvoidanceConfig(repo: CoreRepository) {
    val edits = remember { mutableStateMapOf<String, String>() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Obstacle avoidance is configured and executed on the flight controller. The phone shows the 360° radar and warns; it never steers around obstacles itself.", style = MaterialTheme.typography.bodySmall)
        PARAMS.forEach { p ->
            val current = repo.core.param(p.id)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.width(260.dp)) { Text(p.label); Text("${p.id} — ${p.help}", style = MaterialTheme.typography.bodySmall) }
                OutlinedTextField(edits[p.id] ?: current?.toString() ?: "", { edits[p.id] = it }, singleLine = true, modifier = Modifier.width(110.dp))
                Button(enabled = edits[p.id]?.toFloatOrNull() != null, onClick = { edits[p.id]?.toFloatOrNull()?.let { v -> repo.command { setParam(p.id, v) } } }) { Text("Write") }
            }
        }
        Text("Changes to PRX*/OA_TYPE need a flight-controller reboot.", style = MaterialTheme.typography.bodySmall)
    }
}
