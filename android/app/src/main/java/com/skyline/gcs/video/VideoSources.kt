package com.skyline.gcs.video

import android.util.Base64
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI

interface VideoSource {
    fun start(sink: (ByteArray) -> Unit)
    fun stop()
}

/**
 * Raw UDP video: RTP/H.264|H.265 (e.g. `udp://0.0.0.0:5600`, the ArduPilot/companion-computer
 * default) or plain Annex-B over UDP when packets don't look like RTP.
 */
class UdpVideoSource(private val port: Int, private val h265: Boolean) : VideoSource {
    @Volatile private var running = false
    private var sock: DatagramSocket? = null

    override fun start(sink: (ByteArray) -> Unit) {
        running = true
        Thread({
            val s = DatagramSocket(null).apply { reuseAddress = true; receiveBufferSize = 2 * 1024 * 1024; bind(InetSocketAddress(port)) }
            sock = s
            val buf = ByteArray(65536)
            val pkt = DatagramPacket(buf, buf.size)
            val rtp = RtpDepacketizer(h265, sink)
            val annexB = AnnexBSplitter(sink)
            while (running) {
                runCatching { s.receive(pkt) }.onFailure { if (!running) return@Thread }
                val isRtp = pkt.length >= 12 && (buf[0].toInt() and 0xC0) == 0x80
                if (isRtp) rtp.onRtp(buf, pkt.length) else annexB.push(buf, pkt.length)
            }
        }, "video-udp").start()
    }

    override fun stop() { running = false; sock?.close() }
}

/** Splits a raw Annex-B byte stream into access units at AUD / new-slice boundaries. */
class AnnexBSplitter(private val sink: (ByteArray) -> Unit) {
    private val acc = java.io.ByteArrayOutputStream()
    fun push(b: ByteArray, len: Int) {
        // Treat each datagram that starts with a start code + AUD(9) or SPS(7) as a new AU.
        val starts = len > 4 && b[0] == 0.toByte() && b[1] == 0.toByte() && (b[2] == 1.toByte() || (b[2] == 0.toByte() && b[3] == 1.toByte()))
        if (starts && acc.size() > 0) {
            val nal = b[if (b[2] == 1.toByte()) 3 else 4].toInt() and 0x1F
            if (nal == 9 || nal == 7 || nal == 5 || nal == 1) { sink(acc.toByteArray()); acc.reset() }
        }
        acc.write(b, 0, len)
    }
}

/**
 * Minimal RTSP client (RFC 2326) using RTP-over-TCP interleaving: works through NAT and on lossy
 * Wi-Fi without UDP port juggling. Supports Basic auth in the URI (rtsp://user:pass@host/path).
 */
class RtspVideoSource(private val uri: String, private val h265: Boolean) : VideoSource {
    @Volatile private var running = false
    private var socket: Socket? = null

    override fun start(sink: (ByteArray) -> Unit) {
        running = true
        Thread({ runCatching { session(sink) } }, "video-rtsp").start()
    }

    private fun session(sink: (ByteArray) -> Unit) {
        val u = URI(uri)
        val s = Socket().apply { tcpNoDelay = true; receiveBufferSize = 1 shl 20; connect(InetSocketAddress(u.host, if (u.port > 0) u.port else 554), 4000) }
        socket = s
        val out = s.getOutputStream()
        // ONE buffered stream for both the RTSP text replies and the interleaved RTP that follows,
        // so no bytes are lost between the PLAY reply and the first '$' frame.
        val inp = java.io.BufferedInputStream(s.getInputStream(), 1 shl 16)
        fun readLine(): String? {
            val sb = StringBuilder()
            while (true) {
                val c = inp.read(); if (c < 0) return if (sb.isEmpty()) null else sb.toString()
                if (c == '\n'.code) return sb.toString().trimEnd('\r')
                sb.append(c.toChar())
            }
        }
        val auth = u.userInfo?.let { "Authorization: Basic " + Base64.encodeToString(it.toByteArray(), Base64.NO_WRAP) + "\r\n" } ?: ""
        val base = "rtsp://${u.host}${if (u.port > 0) ":${u.port}" else ""}${u.rawPath ?: ""}${u.rawQuery?.let { "?$it" } ?: ""}"
        var cseq = 1
        fun req(method: String, url: String, extra: String = ""): Map<String, String> {
            send(out, "$method $url RTSP/1.0\r\nCSeq: ${cseq++}\r\nUser-Agent: SkylineGCS\r\n$auth$extra\r\n")
            val headers = mutableMapOf<String, String>()
            val status = readLine() ?: error("closed")
            require(status.contains(" 200")) { "RTSP $method failed: $status" }
            while (true) {
                val l = readLine() ?: break
                if (l.isEmpty()) break
                val i = l.indexOf(':'); if (i > 0) headers[l.substring(0, i).trim().lowercase()] = l.substring(i + 1).trim()
            }
            headers["content-length"]?.toIntOrNull()?.let { n ->
                val b = ByteArray(n); var r = 0
                while (r < n) { val k = inp.read(b, r, n - r); if (k < 0) break; r += k }
                headers["body"] = String(b, 0, r)
            }
            return headers
        }
        req("OPTIONS", base)
        val sdp = req("DESCRIBE", base, "Accept: application/sdp\r\n")["body"].orEmpty()
        val control = sdp.lines().map { it.trim() }.firstOrNull { it.startsWith("a=control:") && !it.endsWith("*") }?.removePrefix("a=control:") ?: ""
        val track = when {
            control.startsWith("rtsp://") -> control
            control.isEmpty() -> base
            else -> base.trimEnd('/') + "/" + control
        }
        val setup = req("SETUP", track, "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n")
        val sessionId = setup["session"]?.substringBefore(';') ?: ""
        req("PLAY", base, "Session: $sessionId\r\nRange: npt=0.000-\r\n")

        val dep = RtpDepacketizer(h265, sink)
        val buf = ByteArray(65536)
        val raw = inp
        while (running) {
            val magic = raw.read(); if (magic < 0) break
            if (magic != '$'.code) continue
            val ch = raw.read()
            val len = (raw.read() shl 8) or raw.read()
            var r = 0
            while (r < len) { val n = raw.read(buf, r, len - r); if (n < 0) return; r += n }
            if (ch == 0) dep.onRtp(buf, len)
        }
    }

    private fun send(o: OutputStream, s: String) { o.write(s.toByteArray()); o.flush() }

    override fun stop() { running = false; runCatching { socket?.close() } }
}

fun sourceFor(uri: String, h265: Boolean): VideoSource = when {
    uri.startsWith("rtsp://") -> RtspVideoSource(uri, h265)
    uri.startsWith("udp://") -> UdpVideoSource(uri.substringAfterLast(':').toIntOrNull() ?: 5600, h265)
    else -> UdpVideoSource(5600, h265)
}
