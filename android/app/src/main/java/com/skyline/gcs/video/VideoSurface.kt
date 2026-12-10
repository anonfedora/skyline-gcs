package com.skyline.gcs.video

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import com.skyline.gcs.core.VideoStream

/**
 * SurfaceView (not TextureView): decodes straight into a hardware overlay layer — lowest latency
 * and lowest GPU/battery cost. The HUD is a separate Compose layer on top (never burned in).
 */
@Composable
fun VideoSurface(stream: VideoStream, modifier: Modifier = Modifier) {
    val holder = remember(stream) { arrayOfNulls<Any>(2) } // [decoder, source]
    AndroidView(modifier = modifier, factory = { ctx ->
        SurfaceView(ctx).apply {
            holder.let { refs ->
                this.holder.addCallback(object : SurfaceHolder.Callback {
                    override fun surfaceCreated(h: SurfaceHolder) {
                        val dec = LowLatencyDecoder(h.surface, stream.h265).also { it.start() }
                        val src = sourceFor(stream.uri, stream.h265).also { it.start(dec::submit) }
                        refs[0] = dec; refs[1] = src
                    }
                    override fun surfaceChanged(h: SurfaceHolder, f: Int, w: Int, hh: Int) {}
                    override fun surfaceDestroyed(h: SurfaceHolder) {
                        (refs[1] as? VideoSource)?.stop(); (refs[0] as? LowLatencyDecoder)?.stop()
                    }
                })
            }
        }
    })
    DisposableEffect(stream) {
        onDispose { (holder[1] as? VideoSource)?.stop(); (holder[0] as? LowLatencyDecoder)?.stop() }
    }
}
