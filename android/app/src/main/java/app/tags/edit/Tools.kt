package app.tags.edit

import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtSession
import android.content.Context
import android.graphics.Bitmap
import app.tags.ai.Ort
import app.tags.ai.Pixels
import app.tags.ai.Resample
import java.nio.FloatBuffer
import kotlin.math.ceil
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** The editor's AI tools, run only when asked for, on the phone: Enhance (Real-ESRGAN General
 *  x4v3, as on the desktop) and Remove background. Both can be stopped part way. */
class Stopped : Exception("Stopped")

class Job {
    @Volatile var stopped = false
    @Volatile var done = 0
    @Volatile var total = 1
    @Volatile private var run: OrtSession.RunOptions? = null

    fun stop() {
        stopped = true
        runCatching { run?.setTerminate(true) }
    }

    fun check() { if (stopped) throw Stopped() }

    fun <T> running(block: (OrtSession.RunOptions) -> T): T {
        val o = OrtSession.RunOptions()
        run = o
        try {
            check()
            return block(o)
        } catch (e: Exception) {
            if (stopped) throw Stopped()
            throw e
        } finally {
            run = null
            o.close()
        }
    }
}

object Enhance {
    const val ASSET = "models/enhance.ort"
    private const val T = 128
    private const val P = 8
    private const val STEP = T - 2 * P

    /** Pixels the model works on at most, so any photo is done in about a minute on a phone;
     *  bigger pictures are worked on smaller and scaled back up (as on the desktop, which
     *  allows twice as many). */
    const val WORK_PIXELS = 1.5e6
    /** Largest picture Enhance makes here (the desktop allows 64 MP; a phone's memory doesn't). */
    const val MAX_OUT = 16.0e6

    class Plan(val ww: Int, val wh: Int, val k: Int, val fw: Int, val fh: Int) {
        val tiles: Int get() = ceil(ww / STEP.toDouble()).toInt() * ceil(wh / STEP.toDouble()).toInt()
    }

    fun fits(w: Int, h: Int, scale: Int) = w.toDouble() * scale * h * scale <= MAX_OUT

    /** The working size the model sees, its own output factor (1, 2 or 4) and the final size. */
    fun plan(w: Int, h: Int, scale: Int): Plan {
        val s = scale.coerceIn(1, 4)
        val fw = w * s; val fh = h * s
        val work = min(1.0, sqrt(WORK_PIXELS / (w.toDouble() * h)))
        val ww = max((w * work).roundToInt(), min(T, w)); val wh = max((h * work).roundToInt(), min(T, h))
        val need = fw.toDouble() / ww
        val k = listOf(1, 2, 4).firstOrNull { it >= need - 1e-6 } ?: 4
        return Plan(ww, wh, k, fw, fh)
    }

    /** Restore and upscale in 128 px tiles that overlap by 8 px of context on each side, so tile
     *  seams don't show; each tile's ×4 output is brought to the needed factor before the
     *  overlap is cut away. Transparency is scaled separately. */
    fun run(context: Context, im: Bitmap, scale: Int, job: Job): Bitmap {
        val plan = plan(im.width, im.height, scale)
        val alpha = im.hasAlpha().takeIf { it }
        val src = Resample.resize(Pixels.of(im), plan.ww, plan.wh)
        val w = plan.ww; val h = plan.wh; val k = plan.k
        val out = IntArray(w * k * h * k)
        job.total = plan.tiles; job.done = 0
        val s = Ort.session(context, ASSET, threads = max(1, Runtime.getRuntime().availableProcessors().coerceAtMost(6) - 1))
        try {
            val n = T * T
            val t = FloatArray(3 * n)
            val big = T * 4
            var y = 0
            while (y < h) {
                var x = 0
                while (x < w) {
                    job.check()
                    val y0 = min(max(0, y - P), max(0, h - T))
                    val x0 = min(max(0, x - P), max(0, w - T))
                    // A picture smaller than a tile is padded with its own edge pixels (the
                    // desktop pads with black, which darkens the edges of tiny pictures).
                    for (ty in 0 until T) for (tx in 0 until T) {
                        val p = src.argb[min(y0 + ty, h - 1) * w + min(x0 + tx, w - 1)]; val i = ty * T + tx
                        t[i] = ((p shr 16) and 255) / 255f; t[n + i] = ((p shr 8) and 255) / 255f; t[2 * n + i] = (p and 255) / 255f
                    }
                    val v = job.running { o ->
                        OnnxTensor.createTensor(Ort.env, FloatBuffer.wrap(t), longArrayOf(1, 3, T.toLong(), T.toLong())).use { input ->
                            s.run(mapOf(s.inputNames.first() to input), o).use { r -> Ort.floats(r[0]) }
                        }
                    }
                    if (v.size != 3 * big * big) error("Unexpected Enhance output")
                    val tileArgb = IntArray(big * big) { i ->
                        fun q(c: Int) = (v[c * big * big + i].coerceIn(0f, 1f) * 255f + 0.5f).toInt()
                        (0xff shl 24) or (q(0) shl 16) or (q(1) shl 8) or q(2)
                    }
                    val tile = if (k == 4) Pixels(big, big, tileArgb) else Resample.resize(Pixels(big, big, tileArgb), T * k, T * k)
                    val sy = y - y0; val sx = x - x0
                    val hh = min(STEP, h - y); val ww = min(STEP, w - x)
                    val tw = tile.w
                    for (yy in 0 until hh * k) {
                        System.arraycopy(tile.argb, (sy * k + yy) * tw + sx * k, out, (y * k + yy) * (w * k) + x * k, ww * k)
                    }
                    job.done++
                    x += STEP
                }
                y += STEP
            }
        } finally {
            Ort.close(s)
        }
        var b = Bitmap.createBitmap(out, w * k, h * k, Bitmap.Config.ARGB_8888)
        if (b.width != plan.fw || b.height != plan.fh) {
            // A small step (the model's output is already within 2× of the size wanted).
            val sized = Bitmap.createScaledBitmap(b, plan.fw, plan.fh, true)
            if (sized !== b) b.recycle()
            b = sized
        }
        if (alpha == null) return b
        // Scale the transparency on its own and put it back.
        val a = Bitmap.createScaledBitmap(im.extractAlpha(), plan.fw, plan.fh, true)
        val row = IntArray(plan.fw); val arow = IntArray(plan.fw)
        val res = b.copy(Bitmap.Config.ARGB_8888, true); b.recycle()
        res.setHasAlpha(true)
        for (yy in 0 until plan.fh) {
            res.getPixels(row, 0, plan.fw, 0, yy, plan.fw, 1)
            a.getPixels(arow, 0, plan.fw, 0, yy, plan.fw, 1)
            for (i in row.indices) row[i] = (row[i] and 0xffffff) or (arow[i] and -0x1000000)
            res.setPixels(row, 0, plan.fw, 0, yy, plan.fw, 1)
        }
        a.recycle()
        return res
    }
}

object Cutout {
    const val ASSET = "models/cutout.ort"
    private const val S = 320
    private val MEAN = floatArrayOf(0.485f, 0.456f, 0.406f)
    private val STD = floatArrayOf(0.229f, 0.224f, 0.225f)

    fun available(context: Context): Boolean = runCatching { context.assets.openFd(ASSET).close() }.isSuccess

    /** Keeps the main subject on a transparent background: the model finds it at 320 × 320,
     *  and its mask is scaled back to full size as the picture's transparency. */
    fun run(context: Context, im: Bitmap, job: Job): Bitmap {
        job.total = 1; job.done = 0
        val all = Pixels.of(im)
        val small = Resample.resize(all, S, S)
        val n = S * S
        // As rembg prepares it for this model: scaled by the brightest value, then ImageNet's.
        var top = 1
        for (p in small.argb) top = max(top, max((p shr 16) and 255, max((p shr 8) and 255, p and 255)))
        val t = FloatArray(3 * n)
        for (i in 0 until n) {
            val p = small.argb[i]
            for (c in 0..2) {
                val v = ((p shr (16 - 8 * c)) and 255) / top.toFloat()
                t[c * n + i] = (v - MEAN[c]) / STD[c]
            }
        }
        val s = Ort.session(context, ASSET, threads = max(1, Runtime.getRuntime().availableProcessors().coerceAtMost(6) - 1))
        val m = try {
            job.running { o ->
                OnnxTensor.createTensor(Ort.env, FloatBuffer.wrap(t), longArrayOf(1, 3, S.toLong(), S.toLong())).use { input ->
                    s.run(mapOf(s.inputNames.first() to input), o).use { r -> Ort.floats(r[0]) }
                }
            }
        } finally {
            Ort.close(s)
        }
        job.check()
        val mask = m.copyOf(n)
        // Some exports end in a sigmoid and some don't: bring raw scores to 0..1 first.
        if (mask.any { it < -0.01f || it > 1.01f }) for (i in mask.indices) mask[i] = 1f / (1f + exp(-mask[i]))
        val lo = mask.min(); val hi = mask.max()
        val span = max(1e-6f, hi - lo)
        val grey = IntArray(n) {
            val g = (((mask[it] - lo) / span) * 255f + 0.5f).toInt().coerceIn(0, 255)
            (0xff shl 24) or (g shl 16) or (g shl 8) or g
        }
        val big = Resample.resize(Pixels(S, S, grey), im.width, im.height)
        val out = all.argb
        for (i in out.indices) {
            val a0 = out[i] ushr 24; val a1 = big.argb[i] and 255
            out[i] = (out[i] and 0xffffff) or (((a0 * a1 + 127) / 255) shl 24)
        }
        job.done = 1
        val b = Bitmap.createBitmap(out, im.width, im.height, Bitmap.Config.ARGB_8888)
        b.setHasAlpha(true)
        return b
    }
}
