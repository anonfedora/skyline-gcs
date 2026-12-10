package com.skyline.gcs.video

/** Annex-B helpers (pure Kotlin). */
object NalUtil {
    /** Iterate Annex-B NAL unit types. */
    fun nalTypes(au: ByteArray, h265: Boolean): List<Int> {
        val out = mutableListOf<Int>()
        var i = 0
        while (i + 3 < au.size) {
            val sc3 = au[i] == 0.toByte() && au[i + 1] == 0.toByte() && au[i + 2] == 1.toByte()
            if (sc3 && i + 3 < au.size) {
                val b = au[i + 3].toInt() and 0xFF
                out += if (h265) (b shr 1) and 0x3F else b and 0x1F
                i += 3
            } else i++
        }
        return out
    }

    fun containsParameterSets(au: ByteArray, h265: Boolean): Boolean {
        val t = nalTypes(au, h265)
        return if (h265) t.containsAll(listOf(32, 33, 34)) else t.containsAll(listOf(7, 8))
    }
}
