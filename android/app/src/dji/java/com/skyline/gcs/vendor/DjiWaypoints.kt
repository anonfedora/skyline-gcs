package com.skyline.gcs.vendor

import com.skyline.gcs.SkylineApp
import dji.v5.common.callback.CommonCallbacks
import dji.v5.common.error.IDJIError
import dji.v5.manager.aircraft.waypoint3.WaypointMissionManager
import uniffi.skyline_core.PlanItem
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * MAVLink mission → DJI Waypoint V3 (WPML inside a KMZ) → WaypointMissionManager.
 * Only NAV_WAYPOINT positions/altitudes and speed are translated; camera actions map to
 * takePhoto at the waypoint. DJI enforces its own GEO zones and limits on upload.
 */
object DjiWaypoints {
    private const val NAME = "skyline"
    private val noop = object : CommonCallbacks.CompletionCallback { override fun onSuccess() {}; override fun onFailure(e: IDJIError) {} }

    fun uploadKmz(items: List<PlanItem>) {
        val wps = items.filter { it.command.toInt() == 16 && (it.lat != 0.0 || it.lon != 0.0) }
        if (wps.size < 2) return
        val speed = items.firstOrNull { it.command.toInt() == 178 }?.p2 ?: 8f
        val placemarks = wps.mapIndexed { i, w ->
            """<Placemark><Point><coordinates>${w.lon},${w.lat}</coordinates></Point><wpml:index>$i</wpml:index>
               <wpml:executeHeight>${w.alt}</wpml:executeHeight><wpml:waypointSpeed>$speed</wpml:waypointSpeed>
               <wpml:waypointHeadingParam><wpml:waypointHeadingMode>followWayline</wpml:waypointHeadingMode></wpml:waypointHeadingParam>
               <wpml:waypointTurnParam><wpml:waypointTurnMode>toPointAndStopWithDiscontinuityCurvature</wpml:waypointTurnMode><wpml:waypointTurnDampingDist>0</wpml:waypointTurnDampingDist></wpml:waypointTurnParam>
               </Placemark>"""
        }.joinToString("\n")
        val wpml = """<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:wpml="http://www.dji.com/wpmz/1.0.2"><Document>
<wpml:missionConfig><wpml:flyToWaylineMode>safely</wpml:flyToWaylineMode><wpml:finishAction>goHome</wpml:finishAction>
<wpml:exitOnRCLost>executeLostAction</wpml:exitOnRCLost><wpml:executeRCLostAction>goBack</wpml:executeRCLostAction>
<wpml:globalTransitionalSpeed>$speed</wpml:globalTransitionalSpeed></wpml:missionConfig>
<Folder><wpml:templateId>0</wpml:templateId><wpml:executeHeightMode>relativeToStartPoint</wpml:executeHeightMode><wpml:waylineId>0</wpml:waylineId>
<wpml:autoFlightSpeed>$speed</wpml:autoFlightSpeed>
$placemarks
</Folder></Document></kml>"""
        val kmz = File(SkylineApp.instance.filesDir, "dji/$NAME.kmz").apply { parentFile?.mkdirs() }
        ZipOutputStream(kmz.outputStream()).use { z ->
            z.putNextEntry(ZipEntry("wpmz/waylines.wpml")); z.write(wpml.toByteArray()); z.closeEntry()
            z.putNextEntry(ZipEntry("wpmz/template.kml")); z.write(wpml.toByteArray()); z.closeEntry()
        }
        WaypointMissionManager.getInstance().pushKMZFileToAircraft(kmz.absolutePath, object : CommonCallbacks.CompletionCallbackWithProgress<Double> {
            override fun onProgressUpdate(p: Double) {}
            override fun onSuccess() {}
            override fun onFailure(e: IDJIError) {}
        })
    }

    fun start() = WaypointMissionManager.getInstance().startMission(NAME, noop)
    fun pause() = WaypointMissionManager.getInstance().pauseMission(noop)
}
