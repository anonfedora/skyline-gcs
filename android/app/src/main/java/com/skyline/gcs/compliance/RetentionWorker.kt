package com.skyline.gcs.compliance

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.skyline.gcs.SkylineApp
import kotlinx.coroutines.flow.first
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * Retention policy (default 30 days): flights older than the limit are **exported first**
 * (CSV + PDF archive in files/exports/archive) and only then deleted along with their .tlog.
 * Runs daily while charging, so it never competes with a flight.
 */
class RetentionWorker(ctx: Context, p: WorkerParameters) : CoroutineWorker(ctx, p) {
    override suspend fun doWork(): Result {
        val settings = SkylineApp.instance.settings.flow.first()
        val db = ComplianceDb.get(applicationContext)
        val cutoff = System.currentTimeMillis() - settings.retentionDays * 86_400_000L
        val old = db.flights().olderThan(cutoff)
        if (old.isEmpty()) return Result.success()
        val permits = db.permits().all().first().associateBy { it.id }
        val csv = Exports.csv(applicationContext, old, permits)
        val pdf = Exports.pdf(applicationContext, old, permits, settings.pilotName.ifBlank { "Operator" })
        val archive = File(applicationContext.filesDir, "exports/archive").apply { mkdirs() }
        if (!csv.renameTo(File(archive, csv.name)) || !pdf.renameTo(File(archive, pdf.name))) return Result.retry() // never delete unexported
        old.forEach { r -> r.tlogPath?.let { File(it).delete() } }
        db.flights().delete(old.map { it.id })
        return Result.success()
    }

    companion object {
        fun schedule(ctx: Context) {
            val req = PeriodicWorkRequestBuilder<RetentionWorker>(1, TimeUnit.DAYS)
                .setConstraints(Constraints.Builder().setRequiresCharging(true).build())
                .build()
            WorkManager.getInstance(ctx).enqueueUniquePeriodicWork("retention", ExistingPeriodicWorkPolicy.KEEP, req)
        }
    }
}
