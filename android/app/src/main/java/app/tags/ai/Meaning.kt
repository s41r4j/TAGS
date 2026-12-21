package app.tags.ai

import ai.onnxruntime.OrtSession
import android.content.Context
import android.util.Half
import app.tags.data.Db
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.FileChannel
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sqrt

/**
 * Search by meaning: "dog on a beach at sunset" finds the photos that show it, whatever their
 * tags say. The words go through SigLIP 2's text model, which puts them in the same space as
 * the picture vector every analysed photo already has; the closest photos are the answer. The
 * same as the desktop's (src/meaning.rs, src/vindex.rs), with the same thresholds.
 *
 * Only in the full APK (the model is about 400 MB). It is loaded on the first search and let go
 * after 90 seconds without one; the weights are read from the APK where they lie.
 */
class Meaning(private val context: Context, private val db: Db) {
    companion object {
        /** Results start at this cosine; below it are photos that merely share a style. */
        const val MIN_COS = 0.10f
        /** With nothing above MIN_COS, the closest photos down to this are near matches. */
        const val NEAR_COS = 0.07f
        const val DIM = 768
        private const val LENGTH = 64
        private const val IDLE_MS = 90_000L

        /** The phrase the model sees: short queries read like the labels it learned from. */
        fun phrase(q: String): String {
            val t = q.trim().lowercase()
            return if (t.split(Regex("\\s+")).filter { it.isNotEmpty() }.size <= 2) "a photo of $t" else t
        }

        fun available(context: Context): Boolean =
            runCatching { context.assets.openFd("meaning/text.ort").close(); true }.getOrDefault(false)
    }

    class Hit(val id: Long, val score: Float)
    class Result(val hits: List<Hit>, val near: Boolean)

    private var words: Words? = null
    private var session: OrtSession? = null
    private var table: ByteBuffer? = null
    private var rows = 0
    private var group = 16
    private var scalesAt = 0
    private var used = 0L
    private val recent = LinkedHashMap<String, FloatArray>()
    private val timer = Executors.newSingleThreadScheduledExecutor { r -> Thread(r, "meaning-idle").apply { isDaemon = true } }
    private var idle: ScheduledFuture<*>? = null

    private fun map(asset: String): ByteBuffer {
        val fd = context.assets.openFd(asset)
        return FileInputStream(fd.fileDescriptor).use { s -> s.channel.map(FileChannel.MapMode.READ_ONLY, fd.startOffset, fd.length) }
            .also { fd.close() }
    }

    @Synchronized
    private fun load() {
        if (session != null) return
        words = Words(map("meaning/tokenizer.bin"))
        val t = map("meaning/words.bin").order(ByteOrder.LITTLE_ENDIAN)
        val magic = ByteArray(4).also { t.get(it) }
        require(String(magic, Charsets.US_ASCII) == "EMB1") { "Not a word table" }
        rows = t.int
        val dim = t.int
        group = t.int
        require(dim == DIM && DIM % group == 0)
        scalesAt = 16 + rows * DIM
        table = t
        session = Ort.session(context, "meaning/text.ort")
    }

    @Synchronized
    fun release() {
        Ort.close(session)
        session = null; words = null; table = null
    }

    private fun scheduleRelease() {
        idle?.cancel(false)
        idle = timer.schedule({ synchronized(this) { if (System.currentTimeMillis() - used >= IDLE_MS) release() } }, IDLE_MS, TimeUnit.MILLISECONDS)
    }

    /** The unit vector of a phrase. */
    @Synchronized
    fun encode(text: String): FloatArray {
        recent[text]?.let { return it }
        load()
        used = System.currentTimeMillis()
        val w = words!!; val t = table!!
        val ids = w.ids(text, LENGTH)
        val per = DIM / group
        val x = FloatArray(LENGTH * DIM)
        for ((p, id) in ids.withIndex()) {
            val row = id.coerceIn(0, rows - 1)
            val q = 16 + row * DIM
            val s = scalesAt + row * per * 2
            for (g in 0 until per) {
                @android.annotation.SuppressLint("HalfFloat") // the table stores fp16 scales; widening is the point
                val scale = Half.toFloat(t.getShort(s + g * 2))
                for (k in 0 until group) {
                    val c = g * group + k
                    x[p * DIM + c] = t.get(q + c) * scale
                }
            }
        }
        val v = Ort.tensor(x, 1, LENGTH.toLong(), DIM.toLong()).use { input ->
            session!!.run(mapOf("inputs_embeds" to input)).use { out -> Ort.floats(out.get("pooler_output").get()) }
        }
        var n = 0f
        for (a in v) n += a * a
        n = sqrt(n).coerceAtLeast(1e-9f)
        for (i in v.indices) v[i] /= n
        recent[text] = v
        if (recent.size > 64) recent.remove(recent.keys.first())
        scheduleRelease()
        return v
    }

    // ------------------------------------------------------------------ the library's vectors

    private class Vector(val bytes: ByteArray) {
        val inv: Float
        init {
            var n = 0
            for (x in bytes) n += x * x
            inv = if (n == 0) 0f else 1f / sqrt(n.toFloat())
        }
    }

    private val vectors = LinkedHashMap<Long, MutableList<Vector>>()
    private var stamp = -1L

    private fun updateVectors() {
        val (next, ids) = db.since(stamp)
        if (next == stamp) return
        val (items, frames) = db.vectors(ids)
        if (ids == null) vectors.clear() else for (id in ids) vectors.remove(id)
        for ((id, bytes) in items) if (bytes.size == DIM) vectors[id] = mutableListOf(Vector(bytes))
        for ((id, bytes) in frames) if (bytes.size == DIM) vectors[id]?.add(Vector(bytes))
        stamp = next
    }

    private fun dot(q: ByteArray, v: ByteArray, off: Int): Int {
        var s = 0
        for (i in 0 until DIM) s += q[i] * v[off + i]
        return s
    }

    /**
     * Analysed items ranked by how well they match the words, best first, and whether these
     * are only near matches. A video's score is the
     * better of its average and its best frame.
     */
    @Synchronized
    fun rank(query: String, cancelled: () -> Boolean = { false }): Result {
        if (cancelled()) throw kotlinx.coroutines.CancellationException()
        val q = encode(phrase(query))
        updateVectors()
        val m = q.fold(0f) { a, b -> max(a, abs(b)) }.coerceAtLeast(1e-9f)
        val qi = ByteArray(DIM) { (q[it] / m * 127f).roundToInt().toByte() }
        val qs = m / 127f
        val n = vectors.size
        val scores = FloatArray(n)
        val ids = LongArray(n)
        var i = 0
        for ((id, rows) in vectors) {
            if (i % 256 == 0 && cancelled()) throw kotlinx.coroutines.CancellationException()
            ids[i] = id
            scores[i++] = rows.maxOf { dot(qi, it.bytes, 0) * qs * it.inv }
        }
        val order = (0 until n).filter { scores[it] >= NEAR_COS }.sortedByDescending { scores[it] }
        val near = order.isEmpty() || scores[order[0]] < MIN_COS
        val kept = if (near) order.take(24) else order.filter { scores[it] >= MIN_COS }.take(2000)
        if (android.util.Log.isLoggable(SEARCH_LOG, android.util.Log.DEBUG)) {
            android.util.Log.d(SEARCH_LOG, "meaning \"$query\": " + kept.take(8).joinToString { "%d %.4f".format(ids[it], scores[it]) })
        }
        return Result(kept.map { Hit(ids[it], scores[it]) }, near)
    }
}

private const val SEARCH_LOG = "TagsSearch"
