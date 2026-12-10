package com.skyline.gcs.compliance

import android.content.Context
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.pdf.PdfDocument
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Flight-record exports for NCAA submissions and client reports: CSV (spreadsheets) and an A4
 * PDF logbook (android.graphics.pdf, no extra library). Times in local time with zone.
 */
object Exports {
    private val df = SimpleDateFormat("yyyy-MM-dd HH:mm z", Locale.UK)

    private fun csvCell(s: String) = if (s.any { it == ',' || it == '"' || it == '\n' }) "\"" + s.replace("\"", "\"\"") + "\"" else s

    fun csv(ctx: Context, flights: List<FlightRecord>, permits: Map<Long, Permit>): File {
        val f = File(ctx.filesDir, "exports/flights-${System.currentTimeMillis()}.csv").apply { parentFile?.mkdirs() }
        f.bufferedWriter().use { w ->
            w.write("Start,End,Duration (min),Pilot,Drone,Serial,Permit,Issuer,Area,Latitude,Longitude,Max alt (m),Max distance (m),Purpose,Simulated\n")
            for (r in flights) {
                val p = r.permitId?.let { permits[it] }
                w.write(listOf(
                    df.format(Date(r.startedAt)), df.format(Date(r.endedAt)), "%.1f".format((r.endedAt - r.startedAt) / 60000.0),
                    r.pilot, r.drone, r.droneSerial, p?.reference ?: "", p?.issuer ?: "", r.areaName,
                    "%.6f".format(r.lat), "%.6f".format(r.lon), "%.0f".format(r.maxAltM), "%.0f".format(r.maxDistM), r.purpose, if (r.simulated) "yes" else "no",
                ).joinToString(",") { csvCell(it) } + "\n")
            }
        }
        return f
    }

    fun pdf(ctx: Context, flights: List<FlightRecord>, permits: Map<Long, Permit>, operator: String): File {
        val doc = PdfDocument()
        val title = Paint().apply { textSize = 16f; typeface = Typeface.DEFAULT_BOLD }
        val body = Paint().apply { textSize = 9.5f }
        val bold = Paint().apply { textSize = 9.5f; typeface = Typeface.DEFAULT_BOLD }
        val (w, h) = 595 to 842 // A4 at 72 dpi
        var page = doc.startPage(PdfDocument.PageInfo.Builder(w, h, 1).create())
        var c = page.canvas
        var y = 50f
        var pageNo = 1
        fun header() {
            c.drawText("UAS Flight Log — $operator", 40f, y, title); y += 18f
            c.drawText("Generated ${df.format(Date())} · ${flights.size} flights · total %.1f h".format(flights.sumOf { it.endedAt - it.startedAt } / 3.6e6), 40f, y, body); y += 20f
            listOf("Date" to 40f, "Dur" to 140f, "Pilot" to 175f, "Drone" to 260f, "Permit" to 350f, "Area" to 430f, "Alt" to 530f).forEach { (t, x) -> c.drawText(t, x, y, bold) }
            y += 12f
        }
        header()
        for (r in flights) {
            if (y > h - 50) {
                doc.finishPage(page); pageNo++
                page = doc.startPage(PdfDocument.PageInfo.Builder(w, h, pageNo).create()); c = page.canvas; y = 50f; header()
            }
            val p = r.permitId?.let { permits[it] }
            c.drawText(df.format(Date(r.startedAt)).take(16), 40f, y, body)
            c.drawText("%.0fm".format((r.endedAt - r.startedAt) / 60000.0), 140f, y, body)
            c.drawText(r.pilot.take(14), 175f, y, body)
            c.drawText(r.drone.take(15), 260f, y, body)
            c.drawText((p?.let { "${it.issuer} ${it.reference}" } ?: "—").take(14), 350f, y, body)
            c.drawText(r.areaName.take(17) + if (r.simulated) " (sim)" else "", 430f, y, body)
            c.drawText("%.0f".format(r.maxAltM), 530f, y, body)
            y += 13f
        }
        y += 20f
        c.drawText("Pilot signature: ____________________     Date: ____________", 40f, minOf(y, h - 30f), body)
        doc.finishPage(page)
        val f = File(ctx.filesDir, "exports/flight-log-${System.currentTimeMillis()}.pdf").apply { parentFile?.mkdirs() }
        f.outputStream().use { doc.writeTo(it) }
        doc.close()
        return f
    }
}
