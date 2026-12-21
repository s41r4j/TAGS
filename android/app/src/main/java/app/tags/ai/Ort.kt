package app.tags.ai

import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtEnvironment
import ai.onnxruntime.OrtSession
import android.content.Context
import android.graphics.Bitmap
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import java.nio.channels.FileChannel

/** ONNX Runtime, shared by every model. Models are in ONNX Runtime's own format, stored
 *  uncompressed in the APK and memory-mapped from it: the runtime uses the weights where they
 *  lie, so they are never copied into memory (the system pages them in from the APK and can
 *  drop them again when memory is short). */
object Ort {
    val env: OrtEnvironment by lazy {
        OrtEnvironment.getEnvironment().also { e -> runCatching { e.setTelemetry(false) } }
    }

    fun threads(): Int = Runtime.getRuntime().availableProcessors().coerceIn(1, 8).let { (it / 2).coerceIn(1, 4) }

    fun session(context: Context, asset: String, threads: Int = threads()): OrtSession {
        val opts = OrtSession.SessionOptions().apply {
            setIntraOpNumThreads(threads)
            setInterOpNumThreads(1)
            // Already optimized when built; folding the 16-bit weights into 32-bit copies
            // would double the memory the models take.
            setOptimizationLevel(OrtSession.SessionOptions.OptLevel.BASIC_OPT)
            addConfigEntry("optimization.disable_specified_optimizers", "ConstantFolding")
            // Give working memory back after every run instead of keeping the largest run's
            // worth in an arena: the app runs in the background next to everything else.
            setCPUArenaAllocator(false)
            setMemoryPatternOptimization(false)
            addConfigEntry("session.use_ort_model_bytes_directly", "1")
            addConfigEntry("session.use_ort_model_bytes_for_initializers", "1")
        }
        val fd = context.assets.openFd(asset)
        val buf: ByteBuffer = FileInputStream(fd.fileDescriptor).use { s ->
            s.channel.map(FileChannel.MapMode.READ_ONLY, fd.startOffset, fd.length)
        }
        fd.close()
        val session = env.createSession(buf, opts)
        opts.close()
        // The session reads its weights from this mapping, so it must outlive the session.
        synchronized(mapped) { mapped[session] = buf }
        return session
    }

    private val mapped = java.util.IdentityHashMap<OrtSession, ByteBuffer>()

    /** Close a session from [session] and let its mapping go. */
    fun close(session: OrtSession?) {
        if (session == null) return
        session.close()
        synchronized(mapped) { mapped.remove(session) }
    }

    fun tensor(data: FloatArray, vararg shape: Long): OnnxTensor =
        OnnxTensor.createTensor(env, FloatBuffer.wrap(data), shape)

    fun tensor(data: LongArray, vararg shape: Long): OnnxTensor =
        OnnxTensor.createTensor(env, java.nio.LongBuffer.wrap(data), shape)

    fun floats(t: Any): FloatArray {
        val b = (t as OnnxTensor).floatBuffer
        // Already a copy on the heap: a second one would double what big outputs take.
        if (b.hasArray() && b.arrayOffset() == 0 && b.array().size == b.remaining()) return b.array()
        val out = FloatArray(b.remaining())
        b.get(out)
        return out
    }

    fun direct(n: Int): FloatBuffer =
        ByteBuffer.allocateDirect(n * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
}

/** Pixels as packed ARGB ints, with the picture's size. */
class Pixels(val w: Int, val h: Int, val argb: IntArray) {
    companion object {
        fun of(b: Bitmap): Pixels {
            val a = IntArray(b.width * b.height)
            b.getPixels(a, 0, b.width, 0, 0, b.width, b.height)
            return Pixels(b.width, b.height, a)
        }
    }
}

object Img {
    /** Planar CHW floats. `bgr` swaps channel order; `norm` maps 0..255 to -1..1. */
    fun nchw(p: Pixels, bgr: Boolean, norm: Boolean): FloatArray {
        val n = p.w * p.h
        val a = FloatArray(3 * n)
        for (i in 0 until n) {
            val c = p.argb[i]
            val r = ((c shr 16) and 0xff).toFloat()
            val g = ((c shr 8) and 0xff).toFloat()
            val b = (c and 0xff).toFloat()
            val c0 = if (bgr) b else r
            val c2 = if (bgr) r else b
            if (norm) {
                a[i] = c0 / 127.5f - 1f; a[n + i] = g / 127.5f - 1f; a[2 * n + i] = c2 / 127.5f - 1f
            } else {
                a[i] = c0; a[n + i] = g; a[2 * n + i] = c2
            }
        }
        return a
    }
}
