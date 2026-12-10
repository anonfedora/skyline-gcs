package com.skyline.gcs.link

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.hardware.usb.UsbManager
import com.hoho.android.usbserial.driver.UsbSerialPort
import com.hoho.android.usbserial.driver.UsbSerialProber
import com.skyline.gcs.core.NativeBridge
import java.nio.ByteBuffer
import kotlin.concurrent.thread

/**
 * USB telemetry radios (SiK 433/915 MHz, RFD900, flight controllers over USB) through
 * usb-serial-for-android: FTDI, CP210x, CH340, CDC-ACM. Bytes go straight into Rust via
 * direct ByteBuffers (no JVM heap copies); MAVLink parsing happens on Rust threads.
 */
class UsbSerialLink(private val ctx: Context, private val baud: Int = 57600) {
    private var port: UsbSerialPort? = null
    @Volatile private var running = false
    private var reader: Thread? = null
    private var writer: Thread? = null

    /** Returns null when no supported device is attached or permission is pending. */
    fun open(): UsbSerialLink? {
        val um = ctx.getSystemService(Context.USB_SERVICE) as UsbManager
        val driver = UsbSerialProber.getDefaultProber().findAllDrivers(um).firstOrNull() ?: return null
        if (!um.hasPermission(driver.device)) {
            val pi = PendingIntent.getBroadcast(ctx, 0, Intent(ACTION_PERMISSION).setPackage(ctx.packageName), PendingIntent.FLAG_IMMUTABLE)
            um.requestPermission(driver.device, pi)
            return null
        }
        val conn = um.openDevice(driver.device) ?: return null
        port = driver.ports.first().apply {
            open(conn)
            setParameters(baud, 8, UsbSerialPort.STOPBITS_1, UsbSerialPort.PARITY_NONE)
            dtr = true
            rts = true
        }
        return this
    }

    fun start(handle: Long) {
        val p = port ?: return
        running = true
        reader = thread(name = "usb-rx", priority = Thread.MAX_PRIORITY) {
            val buf = ByteBuffer.allocateDirect(4096)
            val arr = ByteArray(4096)
            while (running) {
                val n = try { p.read(arr, 200) } catch (_: Exception) { -1 }
                if (n < 0) break
                if (n > 0) {
                    buf.clear(); buf.put(arr, 0, n)
                    NativeBridge.pushSerial(handle, buf, n)
                }
            }
        }
        writer = thread(name = "usb-tx") {
            val buf = ByteBuffer.allocateDirect(4096)
            val arr = ByteArray(4096)
            while (running) {
                val n = NativeBridge.popSerial(handle, buf)
                if (n < 0) break
                buf.position(0); buf.get(arr, 0, n)
                try { p.write(arr.copyOf(n), 500) } catch (_: Exception) { break }
            }
        }
    }

    fun stop() {
        running = false
        runCatching { port?.close() }
        reader?.join(500); writer?.interrupt()
        port = null
    }

    companion object { const val ACTION_PERMISSION = "com.skyline.gcs.USB_PERMISSION" }
}
