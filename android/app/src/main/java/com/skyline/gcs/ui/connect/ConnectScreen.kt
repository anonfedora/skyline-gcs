package com.skyline.gcs.ui.connect

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Looper
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.link.BluetoothSppLink
import com.skyline.gcs.link.UsbSerialLink
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Connection screen. Every link type ends in the same Rust session; the simulator is just
 * another link ("Fly in simulator"), so all features work identically against it.
 */
@SuppressLint("MissingPermission")
@Composable
fun ConnectScreen(repo: CoreRepository, onConnected: () -> Unit) {
    val ctx = LocalContext.current
    val link by repo.link.collectAsStateWithLifecycle()
    val snap by repo.snapshot.collectAsStateWithLifecycle()
    var host by remember { mutableStateOf("192.168.4.1") }
    var tcpPort by remember { mutableStateOf("5760") }
    var udpPort by remember { mutableStateOf("14550") }
    var baud by remember { mutableStateOf("57600") }
    var status by remember { mutableStateOf("") }
    var useMyLocation by remember { mutableStateOf(true) }
    var locating by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val btPerm = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val locPerm = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val locationGranted = ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
        ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    // Last known fix if one's already cached (instant); otherwise ask for a single fresh fix —
    // a brand-new install/emulator has no cached location until some app has requested one.
    suspend fun currentLocation(): Pair<Double, Double>? {
        if (!useMyLocation || !locationGranted) return null
        val lm = ctx.getSystemService(Context.LOCATION_SERVICE) as LocationManager
        // Only trust a cached fix if it's recent — an old cached network/passive location can be
        // from anywhere the phone last was, which is worse than just asking for a fresh one.
        listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER, LocationManager.PASSIVE_PROVIDER)
            .mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }
            .filter { System.currentTimeMillis() - it.time < 120_000 }
            .maxByOrNull { it.time }
            ?.let { return it.latitude to it.longitude }

        val provider = when {
            lm.isProviderEnabled(LocationManager.GPS_PROVIDER) -> LocationManager.GPS_PROVIDER
            lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER) -> LocationManager.NETWORK_PROVIDER
            else -> return null
        }
        return withTimeoutOrNull(10_000) {
            suspendCancellableCoroutine<Pair<Double, Double>?> { cont ->
                val listener = object : LocationListener {
                    override fun onLocationChanged(location: Location) {
                        lm.removeUpdates(this)
                        if (cont.isActive) cont.resumeWith(Result.success(location.latitude to location.longitude))
                    }
                }
                cont.invokeOnCancellation { lm.removeUpdates(listener) }
                try {
                    lm.requestLocationUpdates(provider, 0L, 0f, listener, Looper.getMainLooper())
                } catch (e: SecurityException) {
                    if (cont.isActive) cont.resumeWith(Result.success(null))
                }
            }
        }
    }

    fun flySimulator(windy: Boolean) {
        locating = true
        scope.launch {
            val loc = currentLocation()
            locating = false
            if (windy) repo.connectSimulator(true, windMs = 6.0, windFromDeg = 45.0, turbulence = 0.2, homeLat = loc?.first, homeLon = loc?.second)
            else repo.connectSimulator(trainingField = true, homeLat = loc?.first, homeLon = loc?.second)
            onConnected()
        }
    }

    Column(Modifier.fillMaxSize().padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Connect", style = androidx.compose.material3.MaterialTheme.typography.headlineSmall)
        Text(if (link == null) "Not connected" else "Link: $link · ${if (snap?.connected == true) "vehicle online (${snap?.modeLabel})" else "waiting for heartbeat…"}")

        Card { Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Built-in simulator — practise and test missions without a drone")
            if (locationGranted) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Switch(checked = useMyLocation, onCheckedChange = { useMyLocation = it })
                    Text("Fly from my current location")
                }
            } else {
                OutlinedButton(onClick = { locPerm.launch(Manifest.permission.ACCESS_FINE_LOCATION) }) { Text("Allow location to fly from here") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(enabled = !locating, onClick = { flySimulator(windy = false) }) { Text(if (locating) "Locating…" else "Fly in simulator") }
                OutlinedButton(enabled = !locating, onClick = { flySimulator(windy = true) }) { Text("Simulator: windy") }
            }
        } }

        Card { Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("USB telemetry radio (SiK 433/915, RFD900, flight controller USB)")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(baud, { baud = it }, label = { Text("Baud") }, singleLine = true, modifier = Modifier.weight(1f))
                Button(onClick = {
                    val l = UsbSerialLink(ctx, baud.toIntOrNull() ?: 57600).open()
                    if (l == null) status = "No USB radio found, or permission requested — tap again after allowing."
                    else { repo.connectUsb(l); onConnected() }
                }) { Text("Connect USB") }
            }
        } }

        Card { Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Wi-Fi telemetry / PC SITL")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(udpPort, { udpPort = it }, label = { Text("UDP listen port") }, singleLine = true, modifier = Modifier.weight(1f))
                Button(onClick = { repo.connectUdp(udpPort.toIntOrNull() ?: 14550); onConnected() }) { Text("Listen UDP") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(host, { host = it }, label = { Text("TCP host") }, singleLine = true, modifier = Modifier.weight(2f))
                OutlinedTextField(tcpPort, { tcpPort = it }, label = { Text("Port") }, singleLine = true, modifier = Modifier.weight(1f))
                Button(onClick = { repo.connectTcp(host, tcpPort.toIntOrNull() ?: 5760); onConnected() }) { Text("TCP") }
            }
        } }

        Card { Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Bluetooth SPP (paired HC-05/HC-06/ESP32 bridges)")
            val bm = ctx.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager
            val paired = runCatching { bm.adapter?.bondedDevices?.toList() }.getOrNull().orEmpty()
            if (paired.isEmpty()) OutlinedButton(onClick = { btPerm.launch(Manifest.permission.BLUETOOTH_CONNECT) }) { Text("Allow Bluetooth / refresh") }
            paired.forEach { d ->
                OutlinedButton(onClick = {
                    val l = BluetoothSppLink(d).open()
                    if (l == null) status = "Could not open ${d.name}" else { repo.connectBluetooth(l); onConnected() }
                }) { Text(d.name ?: d.address) }
            }
        } }

        com.skyline.gcs.vendor.VendorLinks.options.forEach { v ->
            Card { Column(Modifier.padding(12.dp)) {
                Button(onClick = { if (v.connect(ctx, repo)) onConnected() else status = "${v.label}: not available" }) { Text(v.label) }
            } }
        }

        if (link != null) OutlinedButton(onClick = { repo.disconnect() }) { Text("Disconnect") }
        if (status.isNotEmpty()) Text(status)
    }
}
