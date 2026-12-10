package com.skyline.gcs.map

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.Style
import org.maplibre.android.offline.OfflineManager
import org.maplibre.android.offline.OfflineRegion
import org.maplibre.android.offline.OfflineRegionError
import org.maplibre.android.offline.OfflineRegionStatus
import org.maplibre.android.offline.OfflineTilePyramidRegionDefinition
import org.maplibre.android.style.expressions.Expression
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.FillLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.PropertyFactory as P
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import uniffi.skyline_core.PlanItem
import kotlin.math.cos
import kotlin.math.sin

/** Free vector tiles with no API key (OpenFreeMap). Configurable in settings. */
const val DEFAULT_STYLE = "https://tiles.openfreemap.org/styles/liberty"

/**
 * All map overlays as GeoJSON sources + data-driven layers (one source per concept, updated by
 * replacing its FeatureCollection — no per-vertex annotation objects, so it stays fast on cheap
 * phones with hundreds of survey waypoints).
 */
object MapLayers {
    const val MISSION = "mission"; const val WAYPOINTS = "waypoints"; const val VEHICLE = "vehicle"
    const val FENCE = "fence"; const val NOFLY = "nofly"; const val TRAIL = "trail"; const val DRAFT = "draft"

    fun install(style: Style) {
        listOf(MISSION, WAYPOINTS, VEHICLE, FENCE, NOFLY, TRAIL, DRAFT).forEach { if (style.getSource(it) == null) style.addSource(GeoJsonSource(it)) }
        style.addLayer(FillLayer("nofly-fill", NOFLY).withProperties(P.fillColor("#EF4444"), P.fillOpacity(0.18f)))
        style.addLayer(LineLayer("nofly-line", NOFLY).withProperties(P.lineColor("#EF4444"), P.lineWidth(1.5f)))
        style.addLayer(LineLayer("fence-line", FENCE).withProperties(P.lineColor("#F59E0B"), P.lineWidth(3f), P.lineDasharray(arrayOf(2f, 1.5f))))
        style.addLayer(LineLayer("draft-line", DRAFT).withProperties(P.lineColor("#A78BFA"), P.lineWidth(2f)))
        style.addLayer(LineLayer("trail-line", TRAIL).withProperties(P.lineColor("#38BDF8"), P.lineWidth(2f), P.lineOpacity(0.7f)))
        style.addLayer(LineLayer("mission-line", MISSION).withProperties(P.lineColor("#FFFFFF"), P.lineWidth(2.5f)))
        style.addLayer(CircleLayer("wp-circle", WAYPOINTS).withProperties(
            P.circleRadius(9f), P.circleStrokeWidth(2f), P.circleStrokeColor("#000000"),
            P.circleColor(Expression.match(Expression.get("state"), Expression.literal("#FFFFFF"),
                Expression.stop("current", "#22C55E"), Expression.stop("issue", "#EF4444"))),
        ))
        style.addLayer(SymbolLayer("wp-label", WAYPOINTS).withProperties(P.textField(Expression.get("label")), P.textSize(11f), P.textColor("#000000"), P.textAllowOverlap(true)))
        style.addLayer(CircleLayer("vehicle", VEHICLE).withProperties(P.circleRadius(8f), P.circleColor("#38BDF8"), P.circleStrokeColor("#FFFFFF"), P.circleStrokeWidth(3f)))
    }

    private fun fc(features: List<JSONObject>) = JSONObject().put("type", "FeatureCollection").put("features", JSONArray(features)).toString()
    private fun feature(geom: JSONObject, props: JSONObject = JSONObject()) = JSONObject().put("type", "Feature").put("geometry", geom).put("properties", props)
    private fun line(pts: List<Pair<Double, Double>>) = JSONObject().put("type", "LineString").put("coordinates", JSONArray(pts.map { JSONArray(listOf(it.second, it.first)) }))
    private fun point(lat: Double, lon: Double) = JSONObject().put("type", "Point").put("coordinates", JSONArray(listOf(lon, lat)))
    private fun polygon(pts: List<Pair<Double, Double>>) = JSONObject().put("type", "Polygon").put("coordinates", JSONArray(listOf(JSONArray((pts + pts.first()).map { JSONArray(listOf(it.second, it.first)) }))))

    fun circle(lat: Double, lon: Double, radiusM: Double, n: Int = 48): List<Pair<Double, Double>> = (0 until n).map {
        val a = it * 2 * Math.PI / n
        lat + radiusM * cos(a) / 111_320.0 to lon + radiusM * sin(a) / (111_320.0 * cos(Math.toRadians(lat)))
    }

    fun setMission(style: Style, items: List<PlanItem>, current: Int, issueItems: Set<Int>) {
        val nav = items.withIndex().filter { (_, it) -> it.lat != 0.0 || it.lon != 0.0 }
        (style.getSource(MISSION) as? GeoJsonSource)?.setGeoJson(fc(listOf(feature(line(nav.map { it.value.lat to it.value.lon })))))
        (style.getSource(WAYPOINTS) as? GeoJsonSource)?.setGeoJson(fc(nav.map { (i, it) ->
            feature(point(it.lat, it.lon), JSONObject().put("label", "$i").put("state", when { i in issueItems -> "issue"; i == current -> "current"; else -> "normal" }))
        }))
    }

    fun setVehicle(style: Style, lat: Double?, lon: Double?) {
        if (lat == null || lon == null) return
        (style.getSource(VEHICLE) as? GeoJsonSource)?.setGeoJson(fc(listOf(feature(point(lat, lon)))))
    }

    fun setDraft(style: Style, pts: List<Pair<Double, Double>>) {
        (style.getSource(DRAFT) as? GeoJsonSource)?.setGeoJson(fc(if (pts.size >= 2) listOf(feature(line(pts + pts.first()))) else emptyList()))
    }

    fun setFence(style: Style, inclusion: List<Pair<Double, Double>>) {
        (style.getSource(FENCE) as? GeoJsonSource)?.setGeoJson(fc(if (inclusion.size >= 3) listOf(feature(line(inclusion + inclusion.first()))) else emptyList()))
    }

    fun setNoFly(style: Style, circles: List<Triple<Double, Double, Double>>) {
        (style.getSource(NOFLY) as? GeoJsonSource)?.setGeoJson(fc(circles.map { (la, lo, r) -> feature(polygon(circle(la, lo, r))) }))
    }

    fun center(map: MapLibreMap, lat: Double, lon: Double, zoom: Double = 16.0) {
        map.cameraPosition = CameraPosition.Builder().target(LatLng(lat, lon)).zoom(zoom).build()
    }
}

/**
 * Offline region packs: vector tiles for the visible area (z10-z17 by default) so planning and
 * flying work without data. Downloads resume automatically after connectivity loss.
 */
object OfflineRegions {
    fun download(ctx: Context, styleUrl: String, bounds: LatLngBounds, name: String, minZoom: Double = 10.0, maxZoom: Double = 17.0, progress: (Double, Boolean) -> Unit) {
        MapLibre.getInstance(ctx)
        val def = OfflineTilePyramidRegionDefinition(styleUrl, bounds, minZoom, maxZoom, ctx.resources.displayMetrics.density)
        OfflineManager.getInstance(ctx).createOfflineRegion(def, name.toByteArray(), object : OfflineManager.CreateOfflineRegionCallback {
            override fun onCreate(region: OfflineRegion) {
                region.setObserver(object : OfflineRegion.OfflineRegionObserver {
                    override fun onStatusChanged(s: OfflineRegionStatus) {
                        val pct = if (s.requiredResourceCount > 0) 100.0 * s.completedResourceCount / s.requiredResourceCount else 0.0
                        progress(pct, s.isComplete)
                        if (s.isComplete) region.setDownloadState(OfflineRegion.STATE_INACTIVE)
                    }
                    override fun onError(e: OfflineRegionError) {}
                    override fun mapboxTileCountLimitExceeded(limit: Long) { progress(-1.0, true) }
                })
                region.setDownloadState(OfflineRegion.STATE_ACTIVE)
            }
            override fun onError(error: String) { progress(-1.0, true) }
        })
    }
}
