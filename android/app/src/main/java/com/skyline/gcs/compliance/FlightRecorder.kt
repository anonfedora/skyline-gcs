package com.skyline.gcs.compliance

import android.content.Context
import com.skyline.gcs.core.CoreRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import java.io.File

/**
 * Automatic flight records: starts a .tlog and a record on ARM, closes both on DISARM.
 * Tracks max altitude / distance for the logbook. Simulated flights are flagged.
 */
class FlightRecorder(private val ctx: Context, private val repo: CoreRepository, private val pilot: () -> String) {
    private var startedAt = 0L
    private var maxAlt = 0f
    private var maxDist = 0f
    private var tlog: File? = null
    private var start: Pair<Double, Double>? = null

    fun start(scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)) {
        scope.launch {
            repo.snapshot.filterNotNull().collect { s ->
                if (s.armed) { maxAlt = maxOf(maxAlt, s.altRelM); maxDist = maxOf(maxDist, s.distanceHomeM) }
            }
        }
        scope.launch {
            repo.snapshot.filterNotNull().distinctUntilChangedBy { it.armed }.collect { s ->
                if (s.armed) {
                    startedAt = System.currentTimeMillis(); maxAlt = 0f; maxDist = 0f
                    start = (s.lat ?: 0.0) to (s.lon ?: 0.0)
                    tlog = File(ctx.filesDir, "logs/flight-$startedAt.tlog").apply { parentFile?.mkdirs() }
                    repo.core.startTlog(tlog!!.absolutePath)
                } else if (startedAt > 0) {
                    repo.core.stopTlog()
                    val db = ComplianceDb.get(ctx)
                    val permit = db.permits().active(startedAt)
                    db.flights().insert(FlightRecord(
                        startedAt = startedAt, endedAt = System.currentTimeMillis(), pilot = pilot(), drone = if (repo.isSimulated()) "Skyline simulator" else "ArduPilot Copter",
                        droneSerial = "", permitId = permit?.id, areaName = "", lat = start?.first ?: 0.0, lon = start?.second ?: 0.0,
                        maxAltM = maxAlt, maxDistM = maxDist, purpose = "", tlogPath = tlog?.absolutePath, simulated = repo.isSimulated(),
                    ))
                    startedAt = 0
                }
            }
        }
    }
}
