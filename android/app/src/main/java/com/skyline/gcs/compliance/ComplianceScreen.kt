package com.skyline.gcs.compliance

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import kotlinx.coroutines.launch
import java.io.File

/** Permits (NCAA / ONSA) and flight-record exports. */
@Composable
fun ComplianceScreen() {
    val ctx = LocalContext.current
    val db = remember { ComplianceDb.get(ctx) }
    val permits by db.permits().all().collectAsState(initial = emptyList())
    val flights by db.flights().all().collectAsState(initial = emptyList())
    val scope = rememberCoroutineScope()
    var ref by remember { mutableStateOf("") }
    var issuer by remember { mutableStateOf("NCAA") }
    var holder by remember { mutableStateOf("") }
    var area by remember { mutableStateOf("") }
    var days by remember { mutableStateOf("90") }
    LaunchedEffect(permits) { PermitStore.refresh(ctx) }

    fun share(f: File, mime: String) {
        val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
        ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), "Share"))
    }

    Row(Modifier.fillMaxSize().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Permits", style = MaterialTheme.typography.titleMedium)
            Text("Real flights need a valid NCAA permit (and ONSA clearance where required). The checklist blocks arming without one; the simulator only warns.", style = MaterialTheme.typography.bodySmall)
            OutlinedTextField(ref, { ref = it }, label = { Text("Permit reference") }, singleLine = true)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("NCAA", "ONSA").forEach { OutlinedButton(onClick = { issuer = it }) { Text(if (issuer == it) "✓ $it" else it) } }
            }
            OutlinedTextField(holder, { holder = it }, label = { Text("Holder") }, singleLine = true)
            OutlinedTextField(area, { area = it }, label = { Text("Approved area") })
            OutlinedTextField(days, { days = it }, label = { Text("Valid for (days)") }, singleLine = true)
            Button(enabled = ref.isNotBlank(), onClick = {
                val now = System.currentTimeMillis()
                scope.launch { db.permits().insert(Permit(reference = ref, issuer = issuer, holder = holder, validFrom = now, validTo = now + (days.toLongOrNull() ?: 90) * 86_400_000L, areaDescription = area, conditions = "")); ref = "" }
            }) { Text("Save permit") }
            LazyColumn { items(permits, key = { it.id }) { p -> Text("${p.issuer} ${p.reference} · ${p.holder} · until ${java.text.DateFormat.getDateInstance().format(java.util.Date(p.validTo))}") } }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Flight records (${flights.size})", style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { scope.launch { share(Exports.csv(ctx, flights, permits.associateBy { it.id }), "text/csv") } }) { Text("Export CSV") }
                Button(onClick = { scope.launch { share(Exports.pdf(ctx, flights, permits.associateBy { it.id }, "Operator"), "application/pdf") } }) { Text("Export PDF") }
            }
            LazyColumn { items(flights, key = { it.id }) { f ->
                Text("${java.text.DateFormat.getDateTimeInstance().format(java.util.Date(f.startedAt))} · ${f.drone} · ${f.areaName}${if (f.simulated) " (sim)" else ""}")
            } }
        }
    }
}
