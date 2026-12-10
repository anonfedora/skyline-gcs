package com.skyline.gcs.video

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.view.Surface
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Hardware H.264/H.265 decode straight to a SurfaceView surface, tuned for latency:
 * - KEY_LOW_LATENCY (Android 11+) where the decoder supports FEATURE_LowLatency
 * - Annex-B access units fed as soon as they complete; no B-frame reordering expected
 *   (drone encoders use baseline/main without B-frames)
 * - output released immediately with render=true; **stale input is dropped** when the queue
 *   backs up, so latency never accumulates (we prefer a skipped frame to lag)
 */
class LowLatencyDecoder(private val surface: Surface, private val h265: Boolean) {
    private var codec: MediaCodec? = null
    private val queue = ArrayBlockingQueue<ByteArray>(8)
    @Volatile private var running = false
    private var thread: Thread? = null
    private var configured = false
    var droppedFrames = 0
        private set

    private val mime get() = if (h265) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC

    fun start() {
        running = true
        thread = Thread({ loop() }, "video-decode").apply { priority = Thread.MAX_PRIORITY; start() }
    }

    /** Push one complete Annex-B access unit (start codes included). */
    fun submit(au: ByteArray) {
        if (!queue.offer(au)) {
            // Backed up: drop everything stale and keep the newest (keyframes resync quickly).
            droppedFrames += queue.size
            queue.clear()
            queue.offer(au)
        }
    }

    private fun configure(firstAu: ByteArray, width: Int = 1280, height: Int = 720) {
        val fmt = MediaFormat.createVideoFormat(mime, width, height)
        if (Build.VERSION.SDK_INT >= 30 && supportsLowLatency()) fmt.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        fmt.setInteger(MediaFormat.KEY_PRIORITY, 0) // realtime
        if (Build.VERSION.SDK_INT >= 30) fmt.setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
        codec = MediaCodec.createDecoderByType(mime).apply { configure(fmt, surface, null, 0); start() }
        configured = true
    }

    private fun supportsLowLatency(): Boolean = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
        .filter { !it.isEncoder && it.supportedTypes.contains(mime) }
        .any { runCatching { it.getCapabilitiesForType(mime).isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency) }.getOrDefault(false) }

    private fun loop() {
        val info = MediaCodec.BufferInfo()
        var pts = 0L
        while (running) {
            val au = queue.poll(20, TimeUnit.MILLISECONDS)
            if (au != null) {
                if (!configured) {
                    if (!NalUtil.containsParameterSets(au, h265)) continue // wait for SPS/PPS(+VPS)
                    configure(au)
                }
                val c = codec ?: continue
                val idx = c.dequeueInputBuffer(5_000)
                if (idx >= 0) {
                    c.getInputBuffer(idx)!!.apply { clear(); put(au) }
                    pts += 33_333
                    c.queueInputBuffer(idx, 0, au.size, pts, 0)
                } else droppedFrames++
            }
            val c = codec ?: continue
            while (true) {
                val out = c.dequeueOutputBuffer(info, 0)
                if (out < 0) break
                c.releaseOutputBuffer(out, true) // render now; never hold frames
            }
        }
    }

    fun stop() {
        running = false
        thread?.join(300)
        runCatching { codec?.stop() }; runCatching { codec?.release() }
        codec = null; configured = false
    }
}
