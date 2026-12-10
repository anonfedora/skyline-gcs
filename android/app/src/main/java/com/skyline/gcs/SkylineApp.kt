package com.skyline.gcs

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import com.skyline.gcs.compliance.FlightRecorder
import com.skyline.gcs.compliance.PermitStore
import com.skyline.gcs.compliance.RetentionWorker
import com.skyline.gcs.input.GamepadInput
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.safety.SpokenAlerts
import com.skyline.gcs.settings.AppSettings

/** Process-wide singletons. Kept tiny: no DI framework (saves APK size and startup time). */
class SkylineApp : Application() {
    lateinit var core: CoreRepository
        private set
    lateinit var settings: AppSettings
        private set
    lateinit var alerts: SpokenAlerts
        private set
    lateinit var gamepad: GamepadInput
        private set

    override fun onCreate() {
        super.onCreate()
        instance = this
        settings = AppSettings(this)
        core = CoreRepository(this)
        alerts = SpokenAlerts(this, core)
        gamepad = GamepadInput(core).also { it.load(this) }
        FlightRecorder(this, core) { kotlinx.coroutines.runBlocking { settings.flow.first().pilotName } }.start()
        CoroutineScope(Dispatchers.IO).launch { PermitStore.refresh(this@SkylineApp) }
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL_FLIGHT, getString(R.string.notif_channel_flight), NotificationManager.IMPORTANCE_LOW)
        )
        RetentionWorker.schedule(this)
    }

    companion object {
        const val CHANNEL_FLIGHT = "flight"
        lateinit var instance: SkylineApp
            private set
    }
}
