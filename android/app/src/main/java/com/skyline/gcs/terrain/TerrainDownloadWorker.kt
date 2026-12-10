package com.skyline.gcs.terrain

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import com.skyline.gcs.SkylineApp
import okhttp3.OkHttpClient
import okhttp3.Request
import uniffi.skyline_core.TileJobRec
import java.io.File
import java.io.RandomAccessFile
import java.util.concurrent.TimeUnit

/**
 * Copernicus GLO-30 download manager for poor networks:
 * - WorkManager: survives app restarts/Doze, waits for connectivity, exponential backoff
 * - HTTP Range resume into a `.part` file (a 25 MB tile over flaky 3G resumes, never restarts)
 * - one tile per work item, unique per tile (no duplicates), ingested into the compact Rust tile
 *   store (`.skt`, ~5-10× smaller), then the GeoTIFF is deleted
 * - missing ocean tiles (403/404) are recorded as done, not retried forever
 */
class TerrainDownloadWorker(ctx: Context, params: WorkerParameters) : CoroutineWorker(ctx, params) {
    override suspend fun doWork(): Result {
        val url = inputData.getString("url") ?: return Result.failure()
        val lat = inputData.getInt("lat", 0); val lon = inputData.getInt("lon", 0)
        val dir = File(applicationContext.filesDir, "terrain").apply { mkdirs() }
        val part = File(dir, "$lat,$lon.tif.part")
        val client = OkHttpClient.Builder().connectTimeout(20, TimeUnit.SECONDS).readTimeout(60, TimeUnit.SECONDS).retryOnConnectionFailure(true).build()
        val have = if (part.exists()) part.length() else 0L
        val req = Request.Builder().url(url).apply { if (have > 0) header("Range", "bytes=$have-") }.build()
        return runCatching {
            client.newCall(req).execute().use { resp ->
                if (resp.code == 404 || resp.code == 403) return Result.success(workDataOf("missing" to true))
                if (!resp.isSuccessful && resp.code != 206) return Result.retry()
                val append = resp.code == 206
                RandomAccessFile(part, "rw").use { raf ->
                    if (!append) raf.setLength(0)
                    raf.seek(if (append) have else 0)
                    val buf = ByteArray(64 * 1024)
                    resp.body.byteStream().use { input ->
                        while (true) {
                            val n = input.read(buf); if (n < 0) break
                            raf.write(buf, 0, n)
                            if (isStopped) return Result.retry() // keep the partial file for resume
                        }
                    }
                }
            }
            val tif = File(dir, "$lat,$lon.tif"); part.renameTo(tif)
            SkylineApp.instance.core.core.ingestTerrain(tif.absolutePath, lat, lon, dir.absolutePath)
            Result.success()
        }.getOrElse { if (runAttemptCount < 12) Result.retry() else Result.failure() }
    }

    companion object {
        fun enqueue(ctx: Context, jobs: List<TileJobRec>) {
            val wm = WorkManager.getInstance(ctx)
            for (j in jobs) {
                val req = OneTimeWorkRequestBuilder<TerrainDownloadWorker>()
                    .setInputData(workDataOf("url" to j.url, "lat" to j.swLat, "lon" to j.swLon))
                    .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).setRequiresStorageNotLow(true).build())
                    .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                    .addTag("terrain")
                    .build()
                wm.enqueueUniqueWork("terrain-${j.swLat}-${j.swLon}", ExistingWorkPolicy.KEEP, req)
            }
        }
    }
}
