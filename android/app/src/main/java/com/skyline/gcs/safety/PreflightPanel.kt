package com.skyline.gcs.safety

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.skyline.gcs.compliance.PermitStore
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.ui.theme.LocalHud
import kotlinx.coroutines.delay
import uniffi.skyline_core.Check

/**
 * Pre-flight checklist, evaluated in Rust from live telemetry + onboard parameters (failsafes
 * and fence configured ON THE DRONE). The Arm button is disabled while any item blocks.
 * Permit: blocking on real links, warning in the simulator (policy chosen by link type).
 */
@Composable
fun PreflightPanel(repo: CoreRepository, onDismiss: () -> Unit, onArm: () -> Unit) {
    val hud = LocalHud.current
    var checks by remember { mutableStateOf<List<Check>>(emptyList()) }
    val permit = PermitStore.hasActivePermit()
    LaunchedEffect(Unit) { while (true) { checks = repo.core.preflight(permit); delay(1000) } }
    ChecklistDialog(checks, onDismiss, onArm, hud.ok, hud.warn, hud.danger)
}

@Composable
fun ChecklistDialog(
    checks: List<Check>, onDismiss: () -> Unit, onArm: () -> Unit,
    ok: androidx.compose.ui.graphics.Color, warn: androidx.compose.ui.graphics.Color, bad: androidx.compose.ui.graphics.Color,
) {
    val blocked = checks.isEmpty() || checks.any { it.level.toInt() == 2 }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Pre-flight checklist") },
        text = {
            LazyColumn(Modifier.heightIn(max = 360.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                items(checks, key = { it.id }) { c ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.testTag("check_${c.id}")) {
                        when (c.level.toInt()) {
                            0 -> Icon(Icons.Default.CheckCircle, null, tint = ok)
                            1 -> Icon(Icons.Default.Warning, null, tint = warn)
                            else -> Icon(Icons.Default.Error, null, tint = bad)
                        }
                        Column { Text(c.label); Text(c.detail, style = androidx.compose.material3.MaterialTheme.typography.bodySmall) }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onArm, enabled = !blocked, modifier = Modifier.testTag("arm_button")) { Text(if (blocked) "Fix items to arm" else "ARM") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
