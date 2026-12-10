package com.skyline.gcs.link

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothSocket
import com.skyline.gcs.core.NativeBridge
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.util.UUID
import kotlin.concurrent.thread

/** Classic Bluetooth SPP (HC-05/HC-06 and ESP32 MAVLink bridges). Requires BLUETOOTH_CONNECT. */
@SuppressLint("MissingPermission")
class BluetoothSppLink(private val device: BluetoothDevice) {
    private var socket: BluetoothSocket? = null
    @Volatile private var running = false

    fun open(): BluetoothSppLink? = runCatching {
        socket = device.createRfcommSocketToServiceRecord(SPP).apply { connect() }
        this
    }.getOrNull()

    fun start(handle: Long) {
        val s = socket ?: return
        val inp: InputStream = s.inputStream
        val out: OutputStream = s.outputStream
        running = true
        thread(name = "bt-rx", priority = Thread.MAX_PRIORITY) {
            val arr = ByteArray(2048)
            val buf = ByteBuffer.allocateDirect(2048)
            while (running) {
                val n = try { inp.read(arr) } catch (_: Exception) { -1 }
                if (n < 0) break
                buf.clear(); buf.put(arr, 0, n)
                NativeBridge.pushSerial(handle, buf, n)
            }
        }
        thread(name = "bt-tx") {
            val buf = ByteBuffer.allocateDirect(2048)
            val arr = ByteArray(2048)
            while (running) {
                val n = NativeBridge.popSerial(handle, buf)
                if (n < 0) break
                buf.position(0); buf.get(arr, 0, n)
                try { out.write(arr, 0, n); out.flush() } catch (_: Exception) { break }
            }
        }
    }

    fun stop() {
        running = false
        runCatching { socket?.close() }
        socket = null
    }

    companion object { val SPP: UUID = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB") }
}
