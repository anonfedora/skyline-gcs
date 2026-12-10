package com.skyline.gcs.safety

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.speech.tts.TextToSpeech
import com.skyline.gcs.core.CoreRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import uniffi.skyline_core.UiAlert
import java.util.Locale

/**
 * Spoken alerts (Android TTS) + vibration + tones. Alerts are edge-triggered in Rust, so each
 * event is spoken once. Uses the alarm audio stream so it's audible over media volume = 0.
 */
class SpokenAlerts(ctx: Context, repo: CoreRepository) {
    private var ready = false
    private val tts: TextToSpeech = TextToSpeech(ctx) { status ->
        ready = status == TextToSpeech.SUCCESS
        if (ready) tts.language = Locale.UK // clear English voice; Nigerian English if installed
    }.apply {
        setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
    }
    private val tone = ToneGenerator(AudioManager.STREAM_ALARM, 90)
    private val vib: Vibrator = if (android.os.Build.VERSION.SDK_INT >= 31)
        (ctx.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager).defaultVibrator
    else @Suppress("DEPRECATION") (ctx.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator)
    @Volatile var enabled = true

    init {
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            repo.alerts.collect { handle(it) }
        }
    }

    private fun say(text: String, urgent: Boolean) {
        if (!enabled) return
        if (urgent) {
            vib.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 200, 100, 200), -1))
            tone.startTone(ToneGenerator.TONE_CDMA_ALERT_CALL_GUARD, 300)
        }
        if (ready) tts.speak(text, if (urgent) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD, null, text)
    }

    private fun handle(a: UiAlert) = when (a) {
        is UiAlert.LowBattery -> say("Low battery, ${a.pct} percent", true)
        is UiAlert.CriticalBattery -> say("Critical battery. Landing.", true)
        is UiAlert.GpsLost -> say("GPS lost", true)
        is UiAlert.GpsRecovered -> say("GPS recovered", false)
        is UiAlert.Failsafe -> say("Failsafe. ${a.text}", true)
        is UiAlert.ReturningHome -> say("Returning home", false)
        is UiAlert.Landing -> say("Landing", false)
        is UiAlert.ObstacleNear -> say("Obstacle, ${a.metres.toInt()} metres", true)
        is UiAlert.LinkLost -> say("Telemetry lost", true)
        is UiAlert.LinkRestored -> say("Telemetry restored", false)
        is UiAlert.StatusText -> if (a.severity.toInt() <= 2) say(a.text, true) else Unit
    }
}
