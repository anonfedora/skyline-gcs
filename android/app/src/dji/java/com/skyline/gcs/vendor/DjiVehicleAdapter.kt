package com.skyline.gcs.vendor

import android.content.Context
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.core.NativeBridge
import dji.sdk.keyvalue.key.BatteryKey
import dji.sdk.keyvalue.key.FlightControllerKey
import dji.sdk.keyvalue.key.KeyTools
import dji.sdk.keyvalue.value.common.EmptyMsg
import dji.sdk.keyvalue.value.flightcontroller.FlightMode
import dji.v5.common.callback.CommonCallbacks
import dji.v5.common.error.IDJIError
import dji.v5.common.register.DJISDKInitEvent
import dji.v5.manager.KeyManager
import dji.v5.manager.SDKManager
import dji.v5.manager.aircraft.virtualstick.VirtualStickManager
import dji.v5.manager.interfaces.SDKManagerCallback
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.skyline_core.DjiCommand
import uniffi.skyline_core.DjiShim
import uniffi.skyline_core.DjiTelemetry
import uniffi.skyline_core.UiMode
import java.nio.ByteBuffer

/**
 * DJI aircraft behind the same vehicle interface (flavor `dji` only).
 *
 * DJI telemetry (MSDK V5 KeyManager) → [DjiShim] → MAVLink bytes → normal Rust session via the
 * byte bridge. Session commands → [DjiShim.onGcsBytes] → [DjiCommand] → MSDK actions. The UI,
 * HUD, logs, checklist and alerts are unchanged.
 *
 * Safety: DJI geofencing (GEO zones / FlySafe database), altitude limits and obstacle sensing
 * are left exactly as DJI configures them. Nothing here unlocks or bypasses them.
 *
 * Capability matrix (verify per model in DJI's MSDK V5 supported-products list):
 *  | Model                     | Telemetry | Virtual stick | Waypoint V3 (KMZ) | Obstacle sensing |
 *  |---------------------------|-----------|---------------|-------------------|------------------|
 *  | Mini 3 / Mini 3 Pro       | yes       | yes           | yes               | Pro only         |
 *  | Mini 4 Pro                | yes       | yes           | yes               | omnidirectional  |
 *  | Mavic 3 Enterprise series | yes       | yes           | yes               | omnidirectional  |
 *  | Matrice 30 / 350 RTK      | yes       | yes           | yes               | omnidirectional  |
 *
 * NOTE: written against MSDK V5 APIs; must be compiled and flight-tested with a real DJI app key
 * and aircraft. Not verified in CI (DJI SDK requires registration).
 */
object DjiVehicleAdapter {
    private val shim = DjiShim()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val km get() = KeyManager.getInstance()
    @Volatile private var t = DjiTelemetry(0.0, 0.0, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, -1, 0f, 0u, false, false, null, null, null, 0u)

    fun start(ctx: Context, repo: CoreRepository): Boolean {
        SDKManager.getInstance().init(ctx, object : SDKManagerCallback {
            override fun onRegisterSuccess() { listen() }
            override fun onRegisterFailure(error: IDJIError) {}
            override fun onProductDisconnect(productId: Int) {}
            override fun onProductConnect(productId: Int) {}
            override fun onProductChanged(productId: Int) {}
            override fun onInitProcess(event: DJISDKInitEvent, totalProcess: Int) {
                if (event == DJISDKInitEvent.INITIALIZE_COMPLETE) SDKManager.getInstance().registerApp()
            }
            override fun onDatabaseDownloadProgress(current: Long, total: Long) {}
        })
        val handle = repo.core.connectBridge(false).toLong() // same byte bridge as USB radios
        pumpTelemetry(handle)
        pumpCommands(handle)
        return true
    }

    private fun <T> on(key: dji.sdk.keyvalue.key.DJIKey<T>, f: (T) -> Unit) = km.listen(key, this) { _, v -> if (v != null) f(v) }

    private fun listen() {
        on(KeyTools.createKey(FlightControllerKey.KeyAircraftLocation3D)) { t = t.copy(lat = it.latitude, lon = it.longitude, altRelM = it.altitude.toFloat()) }
        on(KeyTools.createKey(FlightControllerKey.KeyAircraftAttitude)) { t = t.copy(rollDeg = it.roll.toFloat(), pitchDeg = it.pitch.toFloat(), yawDeg = it.yaw.toFloat()) }
        on(KeyTools.createKey(FlightControllerKey.KeyAircraftVelocity)) { t = t.copy(vn = it.x.toFloat(), ve = it.y.toFloat(), vd = it.z.toFloat()) }
        on(KeyTools.createKey(FlightControllerKey.KeyGPSSatelliteCount)) { t = t.copy(satellites = it.toUByte(), gpsOk = it >= 8) }
        on(KeyTools.createKey(FlightControllerKey.KeyAreMotorsOn)) { t = t.copy(motorsOn = it) }
        on(KeyTools.createKey(FlightControllerKey.KeyHomeLocation)) { t = t.copy(homeLat = it.latitude, homeLon = it.longitude) }
        on(KeyTools.createKey(FlightControllerKey.KeyFlightMode)) { t = t.copy(mode = mapMode(it)) }
        on(KeyTools.createKey(BatteryKey.KeyChargeRemainingInPercent)) { t = t.copy(batteryPct = it.toByte()) }
        on(KeyTools.createKey(BatteryKey.KeyVoltage)) { t = t.copy(batteryV = it / 1000f) }
    }

    private fun mapMode(m: FlightMode): UiMode = when (m) {
        FlightMode.GPS_NORMAL, FlightMode.GPS_SPORT, FlightMode.GPS_TRIPOD -> UiMode.LOITER
        FlightMode.ATTI -> UiMode.ALT_HOLD
        FlightMode.GO_HOME -> UiMode.RTL
        FlightMode.AUTO_LANDING -> UiMode.LAND
        FlightMode.WAYPOINT -> UiMode.AUTO
        FlightMode.VIRTUAL_STICK -> UiMode.GUIDED
        else -> UiMode.OTHER
    }

    private fun pumpTelemetry(handle: Long) = scope.launch {
        val buf = ByteBuffer.allocateDirect(4096)
        var ms = 0u
        while (isActive) {
            val bytes = shim.telemetry(t.copy(timeMs = ms))
            buf.clear(); buf.put(bytes)
            NativeBridge.pushSerial(handle, buf, bytes.size)
            delay(100); ms += 100u // 10 Hz
        }
    }

    private fun pumpCommands(handle: Long) = scope.launch {
        val buf = ByteBuffer.allocateDirect(4096)
        val arr = ByteArray(4096)
        while (isActive) {
            val n = NativeBridge.popSerial(handle, buf); if (n < 0) break
            buf.position(0); buf.get(arr, 0, n)
            for (c in shim.onGcsBytes(arr.copyOf(n))) execute(c)
            val reply = shim.takeOutput()
            if (reply.isNotEmpty()) { val b = ByteBuffer.allocateDirect(reply.size).put(reply); NativeBridge.pushSerial(handle, b, reply.size) }
        }
    }

    private val noop = object : CommonCallbacks.CompletionCallbackWithParam<EmptyMsg> {
        override fun onSuccess(p: EmptyMsg?) {}
        override fun onFailure(e: IDJIError) {}
    }

    private fun execute(c: DjiCommand) {
        when (c) {
            is DjiCommand.Takeoff -> km.performAction(KeyTools.createKey(FlightControllerKey.KeyStartTakeoff), noop)
            is DjiCommand.Land -> km.performAction(KeyTools.createKey(FlightControllerKey.KeyStartAutoLanding), noop)
            is DjiCommand.GoHome -> km.performAction(KeyTools.createKey(FlightControllerKey.KeyStartGoHome), noop)
            is DjiCommand.MotorsOn -> Unit // DJI starts motors as part of take-off; no separate arm
            is DjiCommand.MotorsOff -> Unit // DJI stops motors automatically after landing
            is DjiCommand.Sticks -> {
                val vs = VirtualStickManager.getInstance()
                // MSDK stick range ±660
                vs.leftStick.verticalPosition = ((c.throttle * 2f - 1f) * 660).toInt()
                vs.leftStick.horizontalPosition = (c.yaw * 660).toInt()
                vs.rightStick.verticalPosition = (c.pitch * 660).toInt()
                vs.rightStick.horizontalPosition = (c.roll * 660).toInt()
            }
            is DjiCommand.MissionReady -> DjiWaypoints.uploadKmz(c.items)
            is DjiCommand.StartMission -> DjiWaypoints.start()
            is DjiCommand.PauseMission -> DjiWaypoints.pause()
        }
    }
}
