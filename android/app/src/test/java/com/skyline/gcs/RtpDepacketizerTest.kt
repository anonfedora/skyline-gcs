package com.skyline.gcs

import com.skyline.gcs.video.NalUtil
import com.skyline.gcs.video.RtpDepacketizer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class RtpDepacketizerTest {
    private fun rtp(seq: Int, marker: Boolean, payload: ByteArray) = byteArrayOf(
        0x80.toByte(), (if (marker) 0x80 or 96 else 96).toByte(), (seq shr 8).toByte(), seq.toByte(),
        0, 0, 0, 0, 0, 0, 0, 1,
    ) + payload

    @Test fun reassemblesFuA() {
        val nal = byteArrayOf(0x65) + ByteArray(3000) { (it % 251).toByte() } // IDR slice
        val out = mutableListOf<ByteArray>()
        val d = RtpDepacketizer(false) { out += it }
        val body = nal.copyOfRange(1, nal.size)
        val chunks = body.toList().chunked(1200).map { it.toByteArray() }
        chunks.forEachIndexed { i, c ->
            val fuInd = ((nal[0].toInt() and 0xE0) or 28).toByte()
            val fuHdr = ((if (i == 0) 0x80 else 0) or (if (i == chunks.lastIndex) 0x40 else 0) or (nal[0].toInt() and 0x1F)).toByte()
            d.onRtp(rtp(100 + i, i == chunks.lastIndex, byteArrayOf(fuInd, fuHdr) + c))
        }
        assertEquals(1, out.size)
        assertArrayEquals(byteArrayOf(0, 0, 0, 1) + nal, out[0])
    }

    @Test fun stapAAndParameterSets() {
        val sps = byteArrayOf(0x67, 0x42, 0x00, 0x1f); val pps = byteArrayOf(0x68, 0xce.toByte(), 0x3c, 0x80.toByte())
        val stap = byteArrayOf(24, 0, sps.size.toByte()) + sps + byteArrayOf(0, pps.size.toByte()) + pps
        val out = mutableListOf<ByteArray>()
        RtpDepacketizer(false) { out += it }.onRtp(rtp(1, true, stap))
        assertEquals(true, NalUtil.containsParameterSets(out[0], false))
    }

    @Test fun sequenceGapDropsCorruptFrame() {
        val out = mutableListOf<ByteArray>()
        val d = RtpDepacketizer(false) { out += it }
        d.onRtp(rtp(10, false, byteArrayOf(0x41, 1, 2)))
        d.onRtp(rtp(12, true, byteArrayOf(0x41, 3, 4))) // 11 lost
        assertEquals(0, out.size)
        d.onRtp(rtp(13, true, byteArrayOf(0x41, 5)))
        assertEquals(1, out.size)
    }
}
