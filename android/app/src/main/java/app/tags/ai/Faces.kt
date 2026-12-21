package app.tags.ai

import ai.onnxruntime.OrtSession
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** A face: box (x, y, w, h) and five landmarks in picture pixels, and the detector's score. */
class Face(var box: FloatArray, var kps: Array<FloatArray>, var score: Float)

/** A face ready for grouping: box as fractions of the picture, SFace identity vector. */
class FoundFace(val box: FloatArray, val embedding: FloatArray, val score: Float)

/** YuNet finds faces, SFace describes who they are (the desktop's ai.rs face pipeline). */
class FacePipeline(private val detector: OrtSession, private val recognizer: OrtSession) {

    /** YuNet on a 640×640 canvas whose top-left rw×rh holds the picture. */
    private fun yunet(canvas: Pixels, rw: Int, rh: Int): List<Face> {
        val input = Ort.tensor(Img.nchw(canvas, bgr = true, norm = false), 1, 3, 640, 640)
        val out = mutableListOf<Face>()
        input.use {
            detector.run(mapOf("input" to input)).use { r ->
                for (stride in intArrayOf(8, 16, 32)) {
                    fun get(p: String) = Ort.floats(r.get("${p}_$stride").get())
                    val cls = get("cls"); val obj = get("obj"); val bb = get("bbox"); val kps = get("kps")
                    val grid = 640 / stride
                    val n = minOf(cls.size, obj.size, bb.size / 4, kps.size / 10)
                    val s = stride.toFloat()
                    for (i in 0 until n) {
                        val score = sqrt(cls[i].coerceIn(0f, 1f) * obj[i].coerceIn(0f, 1f))
                        if (score < 0.75f) continue
                        val col = (i % grid).toFloat()
                        val row = (i / grid).toFloat()
                        val cx = (col + bb[4 * i]) * s
                        val cy = (row + bb[4 * i + 1]) * s
                        val bw = exp(bb[4 * i + 2].coerceIn(-10f, 10f)) * s
                        val bh = exp(bb[4 * i + 3].coerceIn(-10f, 10f)) * s
                        if (cx >= rw || cy >= rh || bw < 12f || bh < 12f) continue
                        val kp = Array(5) { j ->
                            floatArrayOf((col + kps[i * 10 + j * 2]) * s, (row + kps[i * 10 + j * 2 + 1]) * s)
                        }
                        out += Face(floatArrayOf(cx - bw / 2, cy - bh / 2, bw, bh), kp, score)
                    }
                }
            }
        }
        return out
    }

    /** Fit `im` (or a region of it) into the 640 canvas, detect, map back to `im`'s pixels. */
    private fun detectRegion(im: Pixels, x0: Int, y0: Int, w: Int, h: Int): List<Face> {
        val scale = min(640f / max(w, h), 1f)
        val rw = max(1, (w * scale).roundToInt())
        val rh = max(1, (h * scale).roundToInt())
        val whole = x0 == 0 && y0 == 0 && w == im.w && h == im.h
        val view = if (whole) im else Resample.crop(im, x0, y0, w, h)
        val canvas = Resample.canvas(Resample.resize(view, rw, rh), 640)
        val faces = yunet(canvas, rw, rh)
        for (f in faces) {
            f.box = floatArrayOf(f.box[0] / scale + x0, f.box[1] / scale + y0, f.box[2] / scale, f.box[3] / scale)
            for (k in f.kps) { k[0] = k[0] / scale + x0; k[1] = k[1] / scale + y0 }
        }
        return faces
    }

    /** Recognisable faces and the count of all faces. `full` is the picture as decoded,
     *  `work` its working copy (at most 1024 pixels). */
    suspend fun find(work: Pixels, detail: () -> Pixels, stop: suspend () -> Boolean): Pair<List<FoundFace>, Int>? {
        val boxes = detectRegion(work, 0, 0, work.w, work.h)
        if (boxes.isEmpty()) return emptyList<FoundFace>() to 0
        val full = detail()
        val w = full.w; val h = full.h
        val k = w.toFloat() / work.w
        if (k != 1f) for (b in boxes) {
            for (i in 0..3) b.box[i] *= k
            for (p in b.kps) { p[0] *= k; p[1] *= k }
        }
        val kept = mutableListOf<Face>()
        for (b in boxes.sortedByDescending { it.score }) {
            if (kept.all { iou(it.box, b.box) < 0.3f }) {
                kept += b
                if (kept.size >= 30) break
            }
        }
        val count = kept.size
        // Faces under ~40 px give unreliable identities; they still count as people.
        kept.retainAll { min(it.box[2], it.box[3]) >= 40f }
        if (kept.isEmpty()) return emptyList<FoundFace>() to count
        // Landmarks found on a shrunken picture are coarse: find each face again in a close crop.
        if (640f / max(w, h) < 0.9f) {
            for ((i, face) in kept.take(16).withIndex()) {
                if (i % 4 == 0 && stop()) return null
                val b = face.box
                val cx = b[0] + b[2] / 2; val cy = b[1] + b[3] / 2
                val side = max(b[2], b[3]) * 2.4f
                val x0 = max(cx - side / 2, 0f).toInt()
                val y0 = max(cy - side / 2, 0f).toInt()
                val x1 = min((cx + side / 2).toInt(), w)
                val y1 = min((cy + side / 2).toInt(), h)
                if (x1 <= x0 + 16 || y1 <= y0 + 16) continue
                val near = detectRegion(full, x0, y0, x1 - x0, y1 - y0)
                    .filter { iou(it.box, b) > 0.4f }
                    .maxByOrNull { it.score }
                if (near != null) {
                    face.box = near.box; face.kps = near.kps; face.score = max(face.score, near.score)
                }
            }
        }
        val out = kept.mapIndexed { i, f ->
            if (i > 0 && i % 4 == 0 && stop()) return null
            val aligned = align(full, f.kps)
            val v = Ort.tensor(Img.nchw(aligned, bgr = false, norm = false), 1, 3, 112, 112).use { t ->
                recognizer.run(mapOf("data" to t)).use { r -> Ort.floats(r.get(0)) }
            }
            val b = f.box
            FoundFace(
                floatArrayOf(
                    (b[0] / w).coerceIn(0f, 1f), (b[1] / h).coerceIn(0f, 1f),
                    (b[2] / w).coerceIn(0f, 1f), (b[3] / h).coerceIn(0f, 1f),
                ),
                v, f.score,
            )
        }
        return out to count
    }

    companion object {
        fun iou(a: FloatArray, b: FloatArray): Float {
            val x = min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0])
            val y = min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1])
            val i = max(x, 0f) * max(y, 0f)
            return i / max(a[2] * a[3] + b[2] * b[3] - i, 1e-6f)
        }

        private val DST = arrayOf(
            floatArrayOf(38.2946f, 51.6963f), floatArrayOf(73.5318f, 51.5014f), floatArrayOf(56.0252f, 71.7366f),
            floatArrayOf(41.5493f, 92.3655f), floatArrayOf(70.7299f, 92.2041f),
        )

        /** Similarity transform from the five landmarks to SFace's template, 112×112. */
        fun align(im: Pixels, src: Array<FloatArray>): Pixels {
            fun mean(p: Array<FloatArray>) = floatArrayOf(p.sumOf { it[0].toDouble() }.toFloat() / 5, p.sumOf { it[1].toDouble() }.toFloat() / 5)
            val sm = mean(src); val dm = mean(DST)
            var a = 0f; var b = 0f; var den = 0f
            for (i in 0 until 5) {
                val x = src[i][0] - sm[0]; val y = src[i][1] - sm[1]
                val u = DST[i][0] - dm[0]; val v = DST[i][1] - dm[1]
                a += x * u + y * v
                b += x * v - y * u
                den += x * x + y * y
            }
            a /= max(den, 1e-6f); b /= max(den, 1e-6f)
            val tx = dm[0] - a * sm[0] + b * sm[1]
            val ty = dm[1] - b * sm[0] - a * sm[1]
            val d = max(a * a + b * b, 1e-8f)
            val out = IntArray(112 * 112) { 0xff000000.toInt() }
            for (y in 0 until 112) for (x in 0 until 112) {
                val u = x - tx; val v = y - ty
                val sx = (a * u + b * v) / d
                val sy = (-b * u + a * v) / d
                if (sx >= 0 && sy >= 0 && sx < im.w - 1 && sy < im.h - 1) {
                    val x0 = floor(sx).toInt(); val y0 = floor(sy).toInt()
                    val fx = sx - x0; val fy = sy - y0
                    val p00 = im.argb[y0 * im.w + x0]; val p10 = im.argb[y0 * im.w + x0 + 1]
                    val p01 = im.argb[(y0 + 1) * im.w + x0]; val p11 = im.argb[(y0 + 1) * im.w + x0 + 1]
                    var c = 0xff000000.toInt()
                    for (sh in intArrayOf(16, 8, 0)) {
                        fun ch(p: Int) = ((p shr sh) and 0xff).toFloat()
                        val v2 = (1 - fy) * ((1 - fx) * ch(p00) + fx * ch(p10)) + fy * ((1 - fx) * ch(p01) + fx * ch(p11))
                        c = c or (v2.roundToInt().coerceIn(0, 255) shl sh)
                    }
                    out[y * 112 + x] = c
                }
            }
            return Pixels(112, 112, out)
        }
    }
}
