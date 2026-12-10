package com.skyline.gcs.video

import java.io.ByteArrayOutputStream

/**
 * RTP → Annex-B access units for H.264 (RFC 6184: single NAL, STAP-A, FU-A) and H.265
 * (RFC 7798: single NAL, AP, FU). An access unit is emitted on the RTP marker bit. A sequence
 * gap drops the partial unit (no corrupted frames reach the decoder).
 */
class RtpDepacketizer(private val h265: Boolean, private val onAccessUnit: (ByteArray) -> Unit) {
    private val au = ByteArrayOutputStream(256 * 1024)
    private var lastSeq = -1
    private var corrupt = false
    private val sc = byteArrayOf(0, 0, 0, 1)

    fun onRtp(pkt: ByteArray, len: Int = pkt.size) {
        if (len < 12) return
        val cc = pkt[0].toInt() and 0x0F
        val ext = (pkt[0].toInt() shr 4) and 1
        val marker = (pkt[1].toInt() and 0x80) != 0
        val seq = ((pkt[2].toInt() and 0xFF) shl 8) or (pkt[3].toInt() and 0xFF)
        if (lastSeq >= 0 && seq != ((lastSeq + 1) and 0xFFFF)) corrupt = true
        lastSeq = seq
        var off = 12 + cc * 4
        if (ext == 1 && len >= off + 4) off += 4 + (((pkt[off + 2].toInt() and 0xFF) shl 8) or (pkt[off + 3].toInt() and 0xFF)) * 4
        if (off >= len) return
        if (h265) h265Payload(pkt, off, len) else h264Payload(pkt, off, len)
        if (marker) {
            if (!corrupt && au.size() > 0) onAccessUnit(au.toByteArray())
            au.reset(); corrupt = false
        }
    }

    private fun h264Payload(p: ByteArray, off: Int, len: Int) {
        val type = p[off].toInt() and 0x1F
        when (type) {
            in 1..23 -> { au.write(sc); au.write(p, off, len - off) }
            24 -> { // STAP-A
                var i = off + 1
                while (i + 2 <= len) {
                    val n = ((p[i].toInt() and 0xFF) shl 8) or (p[i + 1].toInt() and 0xFF)
                    i += 2
                    if (i + n > len) break
                    au.write(sc); au.write(p, i, n); i += n
                }
            }
            28 -> { // FU-A
                val fuHeader = p[off + 1].toInt()
                val start = fuHeader and 0x80 != 0
                if (start) {
                    au.write(sc)
                    au.write((p[off].toInt() and 0xE0) or (fuHeader and 0x1F))
                }
                au.write(p, off + 2, len - off - 2)
            }
        }
    }

    private fun h265Payload(p: ByteArray, off: Int, len: Int) {
        if (len - off < 3) return
        val type = (p[off].toInt() shr 1) and 0x3F
        when (type) {
            48 -> { // aggregation packet
                var i = off + 2
                while (i + 2 <= len) {
                    val n = ((p[i].toInt() and 0xFF) shl 8) or (p[i + 1].toInt() and 0xFF)
                    i += 2
                    if (i + n > len) break
                    au.write(sc); au.write(p, i, n); i += n
                }
            }
            49 -> { // fragmentation unit
                val fu = p[off + 2].toInt()
                if (fu and 0x80 != 0) {
                    au.write(sc)
                    val t = fu and 0x3F
                    au.write((p[off].toInt() and 0x81) or (t shl 1))
                    au.write(p[off + 1].toInt())
                }
                au.write(p, off + 3, len - off - 3)
            }
            else -> { au.write(sc); au.write(p, off, len - off) }
        }
    }
}
