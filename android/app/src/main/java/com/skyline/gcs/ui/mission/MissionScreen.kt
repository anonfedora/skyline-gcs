package com.skyline.gcs.ui.mission

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import com.skyline.gcs.ui.theme.GcsSlider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.map.MapLayers
import com.skyline.gcs.map.MapLibreView
import com.skyline.gcs.map.OfflineRegions
import com.skyline.gcs.map.DEFAULT_STYLE
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.terrain.TerrainDownloadWorker
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.Style
import uniffi.skyline_core.CameraRec
import uniffi.skyline_core.Issue
import uniffi.skyline_core.LatLonRec
import uniffi.skyline_core.PlanItem
import uniffi.skyline_core.PlanKind
import uniffi.skyline_core.ProfileSample
import uniffi.skyline_core.SurveyRequest
import uniffi.skyline_core.SurveyResult
import uniffi.skyline_core.UiMode

enum class Tool { WAYPOINT, SURVEY, CORRIDOR, ORBIT, FENCE, FLY_HERE }

/**
 * Mission planner: tap-to-add waypoints (alt / speed / hold / photo), orbit, corridor, survey
 * grid from a drawn polygon, fence drawing, "fly here". Validation runs in Rust against battery,
 * distance, altitude ceiling, terrain clearance, fence and airport/no-fly zones, and blocks
 * upload with plain-language reasons. "Test in simulator" flies the exact same items.
 */
@Composable
fun MissionScreen(repo: CoreRepository, settings: Settings, onFly: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val snap by repo.snapshot.collectAsStateWithLifecycle()
    val transfer by repo.transfers.collectAsStateWithLifecycle()
    val body = remember { mutableStateListOf<PlanItem>() }
    val draft = remember { mutableStateListOf<LatLonRec>() }
    var fence by remember { mutableStateOf<List<LatLonRec>>(emptyList()) }
    var tool by remember { mutableStateOf(Tool.WAYPOINT) }
    var alt by remember { mutableStateOf(40f) }
    var hold by remember { mutableStateOf(0f) }
    var survey by remember { mutableStateOf<SurveyResult?>(null) }
    var issues by remember { mutableStateOf<List<Issue>>(emptyList()) }
    var profile by remember { mutableStateOf<List<ProfileSample>>(emptyList()) }
    var status by remember { mutableStateOf("") }
    var mapRef by remember { mutableStateOf<Pair<MapLibreMap, Style>?>(null) }

    // Airport zones (bundled public-domain OurAirports extract) loaded once.
    LaunchedEffect(Unit) {
        val f = java.io.File(ctx.cacheDir, "NG.csv")
        if (!f.exists()) ctx.assets.open("airports/NG.csv").use { i -> f.outputStream().use { i.copyTo(it) } }
        runCatching { repo.core.loadAirports(f.absolutePath, listOf("NG")) }
    }

    val home = snap?.let { s -> if (s.homeLat != null) LatLonRec(s.homeLat!!, s.homeLon!!) else if (s.lat != null) LatLonRec(s.lat!!, s.lon!!) else null }
        ?: LatLonRec(9.0579, 7.4951)
    fun fullMission(): List<PlanItem> = runCatching { repo.core.wrapMission(home, 15f, body.toList()) }.getOrDefault(emptyList())

    // Live re-validation + profile whenever the plan changes (debounced).
    LaunchedEffect(body.toList(), alt) {
        delay(300)
        val items = fullMission()
        issues = runCatching { repo.core.validatePlan(items, settings.maxDistanceM.toDouble(), settings.ceilingM, settings.minTerrainClearanceM) }.getOrDefault(emptyList())
        val homeMsl = repo.core.elevation(home.lat, home.lon) ?: 0f
        profile = repo.core.routeProfile(items, homeMsl, settings.minTerrainClearanceM)
        mapRef?.let { (_, st) -> MapLayers.setMission(st, items, snap?.missionSeq?.toInt() ?: -1, issues.mapNotNull { it.item?.toInt() }.toSet()) }
    }
    LaunchedEffect(snap?.lat, snap?.lon) { mapRef?.let { (_, st) -> MapLayers.setVehicle(st, snap?.lat, snap?.lon) } }

    Row(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f).fillMaxHeight()) {
            MapLibreView(
                Modifier.fillMaxSize(),
                onReady = { m, st ->
                    mapRef = m to st
                    MapLayers.center(m, home.lat, home.lon, 15.5)
                    MapLayers.setNoFly(st, repo.core.zones().filter { it.radiusM > 0 }.map { Triple(it.lat, it.lon, it.radiusM) })
                },
                onTap = { ll ->
                    val p = LatLonRec(ll.latitude, ll.longitude)
                    when (tool) {
                        Tool.WAYPOINT -> body += repo.core.waypoint(p.lat, p.lon, alt, hold)
                        Tool.ORBIT -> body += repo.core.orbit(p, alt, 30f, 2f)
                        Tool.SURVEY, Tool.CORRIDOR, Tool.FENCE -> { draft += p; mapRef?.let { MapLayers.setDraft(it.second, draft.map { d -> d.lat to d.lon }) } }
                        Tool.FLY_HERE -> repo.command { setMode(UiMode.GUIDED); flyHere(p.lat, p.lon, alt) }
                    }
                },
            )
            Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Tool.entries.forEach { t -> FilterChip(selected = tool == t, onClick = { tool = t; draft.clear() }, label = { Text(t.name.replace('_', ' ')) }) }
            }
        }

        Surface(Modifier.width(340.dp).fillMaxHeight(), tonalElevation = 2.dp) {
            Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Altitude ${alt.toInt()} m · hold ${hold.toInt()} s", style = MaterialTheme.typography.labelLarge)
                GcsSlider(alt, { alt = it }, valueRange = 5f..settings.ceilingM)
                GcsSlider(hold, { hold = it }, valueRange = 0f..30f)

                when (tool) {
                    Tool.SURVEY -> Button(enabled = draft.size >= 3, onClick = {
                        survey = runCatching {
                            repo.core.survey(SurveyRequest(draft.toList(), alt.toDouble(), 10.0, 0.75, 0.65, null,
                                CameraRec("4/3in 20MP", 17.3, 13.0, 12.29, 5280u, 3956u, 0.7), 10.0))
                        }.onFailure { status = it.message ?: "" }.getOrNull()
                        survey?.let { body.clear(); body.addAll(it.items); draft.clear() }
                    }) { Text("Generate survey grid") }
                    Tool.CORRIDOR -> Button(enabled = draft.size >= 2, onClick = { body.addAll(repo.core.corridor(draft.toList(), alt, 25.0, 3u)); draft.clear() }) { Text("Generate corridor (3 passes)") }
                    Tool.FENCE -> Button(enabled = draft.size >= 3, onClick = {
                        fence = draft.toList(); draft.clear()
                        mapRef?.let { MapLayers.setFence(it.second, fence.map { f -> f.lat to f.lon }) }
                        repo.command { uploadPlan(PlanKind.FENCE, fenceItems(fence, emptyList(), 0f)) }
                    }) { Text("Upload fence to drone") }
                    else -> Unit
                }
                survey?.let { s ->
                    Text("Survey: GSD %.1f cm/px · %d photos · %.0f min · %d batteries · spacing %.0f m"
                        .format(s.gsdCm, s.photoCount.toInt(), s.flightTimeS / 60, s.batteryCount.toInt(), s.lineSpacingM), style = MaterialTheme.typography.bodySmall)
                }
                HorizontalDivider()
                LazyColumn(Modifier.weight(1f)) {
                    itemsIndexed(body) { i, it ->
                        Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
                            Text("${i + 2}. ${cmdName(it.command.toInt())} ${if (it.lat != 0.0) "%.0f m".format(it.alt) else ""}", style = MaterialTheme.typography.bodySmall)
                            Text("✕", Modifier.padding(horizontal = 6.dp).clickable { body.removeAt(i) }, color = Color.Gray)
                        }
                    }
                }
                ProfileChart(profile, Modifier.fillMaxWidth().height(90.dp))
                issues.forEach { Text((if (it.blocking) "⛔ " else "⚠ ") + it.reason, color = if (it.blocking) Color(0xFFEF4444) else Color(0xFFF59E0B), style = MaterialTheme.typography.bodySmall) }
                val blocked = issues.any { it.blocking }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Button(enabled = !blocked && body.isNotEmpty(), onClick = { repo.command { uploadPlan(PlanKind.MISSION, fullMission()) } }) { Text("Upload") }
                    OutlinedButton(enabled = body.isNotEmpty(), onClick = {
                        // Same items, simulated drone: connect sim, upload, arm checks still apply.
                        val items = fullMission()
                        repo.connectSimulator(trainingField = false)
                        scope.launch { delay(2500); repo.command { uploadPlan(PlanKind.MISSION, items) }; onFly() }
                    }) { Text("Test in simulator") }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedButton(onClick = { body.clear(); survey = null }) { Text("Clear") }
                    OutlinedButton(onClick = {
                        mapRef?.first?.projection?.visibleRegion?.latLngBounds?.let { b ->
                            OfflineRegions.download(ctx, DEFAULT_STYLE, b, "area-${System.currentTimeMillis()}") { p, done -> status = if (done) "Offline map ready" else "Map %.0f%%".format(p) }
                            TerrainDownloadWorker.enqueue(ctx, repo.core.terrainJobs(b.latitudeSouth, b.longitudeWest, b.latitudeNorth, b.longitudeEast))
                        }
                    }) { Text("Save area offline") }
                }
                transfer?.let { Text(if (it.error != null) "Upload failed: ${it.error}" else if (it.finished) "${it.kind} transfer complete" else "${it.kind}: ${it.done}/${it.total}") }
                if (status.isNotEmpty()) Text(status, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

private fun cmdName(c: Int) = when (c) {
    16 -> "Waypoint"; 18 -> "Orbit"; 19 -> "Loiter"; 20 -> "RTL"; 21 -> "Land"; 22 -> "Take-off"
    178 -> "Speed"; 206 -> "Camera trigger"; 2000 -> "Photo"; else -> "CMD $c"
}
