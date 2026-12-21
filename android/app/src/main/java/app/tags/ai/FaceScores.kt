package app.tags.ai

import kotlin.math.sqrt

/** SFace vectors have 128 signed bytes. Their integer dot products fit exactly in Int. */
internal object FaceScores {
    fun norm(v: ByteArray): Int {
        var n = 0
        for (x in v) n += x * x
        return n
    }

    fun similarity(a: ByteArray, b: ByteArray, aa: Int, bb: Int): Float {
        if (a.size != b.size || a.isEmpty()) return -1f
        var dot = 0
        for (i in a.indices) dot += a[i] * b[i]
        return dot / sqrt(aa.toFloat() * bb).coerceAtLeast(1e-9f)
    }
}
