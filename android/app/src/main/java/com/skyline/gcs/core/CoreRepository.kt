package com.skyline.gcs.core

import android.content.Context
import android.content.Intent
import com.skyline.gcs.link.BluetoothSppLink
import com.skyline.gcs.link.UsbSerialLink
import com.skyline.gcs.service.FlightService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import uniffi.skyline_core.GcsCore
import uniffi.skyline_core.GcsListener
import uniffi.skyline_core.LogEntryRec
import uniffi.skyline_core.TransferStatus
import uniffi.skyline_core.UiAlert
import uniffi.skyline_core.VehicleSnapshot

enum class LinkType { UDP, TCP, USB, BLUETOOTH, SIMULATOR, REPLAY }

data class VideoStream(val name: String, val uri: String, val h265: Boolean)

/**
 * Single owner of the Rust core. Rust pushes ≤30 Hz snapshots from its own threads; we only
 * store the latest into a StateFlow (no per-message work on the UI thread, no recomposition
 * storms). Compose collects with `collectAsStateWithLifecycle()`.
 */
class CoreRepository(private val ctx: Context) {
    val core: GcsCore = GcsCore(ctx.filesDir.absolutePath)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private val _snapshot = MutableStateFlow<VehicleSnapshot?>(null)
    val snapshot: StateFlow<VehicleSnapshot?> = _snapshot.asStateFlow()

    private val _alerts = MutableSharedFlow<UiAlert>(extraBufferCapacity = 32, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val alerts: SharedFlow<UiAlert> = _alerts.asSharedFlow()

    private val _transfers = MutableStateFlow<TransferStatus?>(null)
    val transfers: StateFlow<TransferStatus?> = _transfers.asStateFlow()

    private val _logs = MutableStateFlow<List<LogEntryRec>>(emptyList())
    val onboardLogs: StateFlow<List<LogEntryRec>> = _logs.asStateFlow()

    private val _logProgress = MutableStateFlow<Pair<Float, Boolean>?>(null)
    val logProgress: StateFlow<Pair<Float, Boolean>?> = _logProgress.asStateFlow()

    private val _video = MutableStateFlow<VideoStream?>(null)
    val video: StateFlow<VideoStream?> = _video.asStateFlow()

    private val _link = MutableStateFlow<LinkType?>(null)
    val link: StateFlow<LinkType?> = _link.asStateFlow()

    private var usb: UsbSerialLink? = null
    private var bt: BluetoothSppLink? = null

    init {
        core.setListener(object : GcsListener {
            override fun onSnapshot(snapshot: VehicleSnapshot) { _snapshot.value = snapshot }
            override fun onAlert(alert: UiAlert) { _alerts.tryEmit(alert) }
            override fun onTransfer(status: TransferStatus) { _transfers.value = status }
            override fun onLogList(entries: List<LogEntryRec>) { _logs.value = entries }
            override fun onLogProgress(id: UShort, received: UInt, total: UInt, done: Boolean) {
                _logProgress.value = (if (total == 0u) 1f else received.toFloat() / total.toFloat()) to done
            }
            override fun onVideoStream(name: String, uri: String, h265: Boolean) {
                if (uri.isNotBlank()) _video.value = VideoStream(name, uri, h265)
            }
        })
    }

    fun connectUdp(port: Int = 14550) = connect(LinkType.UDP) { core.connectUdp(port.toUShort()) }
    fun connectTcp(host: String, port: Int) = connect(LinkType.TCP) { core.connectTcp(host, port.toUShort()) }
    fun connectSimulator(
        trainingField: Boolean = true,
        windMs: Double = 0.0,
        windFromDeg: Double = 0.0,
        turbulence: Double = 0.0,
        homeLat: Double? = null,
        homeLon: Double? = null,
    ) = connect(LinkType.SIMULATOR) { core.connectSim(trainingField, windMs, windFromDeg, turbulence, homeLat, homeLon) }
    fun connectReplay(path: String) = connect(LinkType.REPLAY) { core.connectReplay(path) }

    fun connectUsb(link: UsbSerialLink) = connect(LinkType.USB) {
        val handle = core.connectBridge(false).toLong()
        usb = link.also { it.start(handle) }
    }

    fun connectBluetooth(link: BluetoothSppLink) = connect(LinkType.BLUETOOTH) {
        val handle = core.connectBridge(true).toLong()
        bt = link.also { it.start(handle) }
    }

    private fun connect(type: LinkType, open: () -> Unit) {
        disconnect()
        open()
        _link.value = type
        ctx.startForegroundService(Intent(ctx, FlightService::class.java))
    }

    fun disconnect() {
        core.setManualEnabled(false)
        usb?.stop(); usb = null           // stop JNI users first…
        bt?.stop(); bt = null
        core.disconnect()                 // …then free the handles
        _link.value = null
        _snapshot.value = null
        _video.value = null
        ctx.stopService(Intent(ctx, FlightService::class.java))
    }

    fun isSimulated() = core.isSimulated()

    /** Fire-and-forget command off the UI thread; failures surface as status alerts. */
    fun command(block: GcsCore.() -> Unit) {
        scope.launch {
            runCatching { core.block() }.onFailure { _alerts.tryEmit(UiAlert.StatusText(4.toUByte(), it.message ?: "command failed")) }
        }
    }
}
