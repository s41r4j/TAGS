package app.tags.ai

import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtSession
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** Text in pictures: PP-OCRv6 small detection and recognition, the desktop's ocr.rs.
 *  Detection marks where text is; each line is cut out upright and read. */
class Ocr(private val det: OrtSession, private val rec: OrtSession, private val chars: List<String>) {
    companion object {
        /** Bump when reading changes, to read every picture again. */
        const val VERSION = 1
        const val LIMIT = 960
        const val THRESH = 0.3f
        const val BOX = 0.5f
        const val MIN_CONF = 0.8f
        const val HEIGHT = 48
        const val MAX_LINES = 600
        /** Widest batch read at once, in pixels across its lines. Each 8 pixels give 18,710
         *  numbers: eight 3200-pixel lines together would need 700 MB, this about 120 MB. */
        const val BATCH_WIDTH = 6400

        /** Lines (narrowest first) in batches of up to eight, fewer when they are wide. */
        fun batches(order: List<Int>, width: (Int) -> Int): List<List<Int>> {
            val out = ArrayList<MutableList<Int>>()
            for (i in order) {
                val last = out.lastOrNull()
                if (last != null && last.size < 8 && (last.size + 1) * width(i) <= BATCH_WIDTH) last += i
                else out += mutableListOf(i)
            }
            return out
        }

        // Separate a percentage from an adjacent word, preserving URL escapes and codes.
        private val joinedPercent = Regex("(?<=\\d%)(?=[A-Za-z]{2,}\\b)")
        fun spaced(text: String): String =
            if ('%' !in text || '/' in text || '@' in text) text else joinedPercent.replace(text, " ")

        /** A rotated rectangle's corners: top-left, top-right, bottom-right, bottom-left. */
        class Quad(val p: Array<FloatArray>)

        private fun cross(o: FloatArray, a: FloatArray, b: FloatArray) =
            (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

        fun convexHull(pts: MutableList<FloatArray>): List<FloatArray> {
            pts.sortWith(compareBy<FloatArray>({ it[0] }, { it[1] }))
            val h = ArrayList<FloatArray>(pts.size * 2)
            for (p in pts) {
                while (h.size >= 2 && cross(h[h.size - 2], h[h.size - 1], p) <= 0f) h.removeAt(h.size - 1)
                h += p
            }
            val lower = h.size + 1
            for (i in pts.size - 2 downTo 0) {
                val p = pts[i]
                while (h.size >= lower && cross(h[h.size - 2], h[h.size - 1], p) <= 0f) h.removeAt(h.size - 1)
                h += p
            }
            if (h.isNotEmpty()) h.removeAt(h.size - 1)
            return h
        }

        /** Minimum-area rectangle: centre, unit direction of one side, length along it and across. */
        fun minAreaRect(pts: MutableList<FloatArray>): FloatArray? {
            val hull = convexHull(pts)
            if (hull.size < 3) return null
            var best: FloatArray? = null
            var bestArea = Float.MAX_VALUE
            for (i in hull.indices) {
                val a = hull[i]; val b = hull[(i + 1) % hull.size]
                val dx = b[0] - a[0]; val dy = b[1] - a[1]
                val len = sqrt(dx * dx + dy * dy)
                if (len < 1e-6f) continue
                val ux = dx / len; val uy = dy / len
                val vx = -uy; val vy = ux
                var u0 = Float.MAX_VALUE; var u1 = -Float.MAX_VALUE; var v0 = Float.MAX_VALUE; var v1 = -Float.MAX_VALUE
                for (p in hull) {
                    val pu = p[0] * ux + p[1] * uy
                    val pv = p[0] * vx + p[1] * vy
                    u0 = min(u0, pu); u1 = max(u1, pu); v0 = min(v0, pv); v1 = max(v1, pv)
                }
                val area = (u1 - u0) * (v1 - v0)
                if (best == null || area < bestArea) {
                    bestArea = area
                    val cu = (u0 + u1) / 2; val cv = (v0 + v1) / 2
                    best = floatArrayOf(cu * ux + cv * vx, cu * uy + cv * vy, ux, uy, u1 - u0, v1 - v0)
                }
            }
            return best
        }

        private fun upright(cx: Float, cy: Float, ux: Float, uy: Float, w: Float, h: Float): Quad {
            val vx = -uy; val vy = ux
            var ax: FloatArray; val aw: Float; var bx: FloatArray; val bh: Float
            if (abs(ux) >= abs(uy)) { ax = floatArrayOf(ux, uy); aw = w; bx = floatArrayOf(vx, vy); bh = h }
            else { ax = floatArrayOf(vx, vy); aw = h; bx = floatArrayOf(ux, uy); bh = w }
            if (ax[0] < 0) ax = floatArrayOf(-ax[0], -ax[1])
            if (bx[1] < 0) bx = floatArrayOf(-bx[0], -bx[1])
            fun p(sa: Float, sb: Float) = floatArrayOf(
                cx + sa * ax[0] * aw / 2 + sb * bx[0] * bh / 2,
                cy + sa * ax[1] * aw / 2 + sb * bx[1] * bh / 2,
            )
            return Quad(arrayOf(p(-1f, -1f), p(1f, -1f), p(1f, 1f), p(-1f, 1f)))
        }

        /** Text boxes from the detector's probability map (w×h), in map pixels. */
        fun boxes(prob: FloatArray, w: Int, h: Int): List<Quad> {
            val label = IntArray(w * h)
            val out = mutableListOf<Quad>()
            var next = 0
            val stack = IntArray(w * h)
            for (start in 0 until w * h) {
                if (label[start] != 0 || prob[start] <= THRESH) continue
                next++
                label[start] = next
                var sp = 0
                stack[sp++] = start
                val rowMin = HashMap<Int, Int>(); val rowMax = HashMap<Int, Int>()
                var n = 0
                while (sp > 0) {
                    val i = stack[--sp]
                    n++
                    val x = i % w; val y = i / w
                    rowMin[y] = min(rowMin[y] ?: x, x); rowMax[y] = max(rowMax[y] ?: x, x)
                    fun visit(j: Int) {
                        if (label[j] == 0 && prob[j] > THRESH) { label[j] = next; stack[sp++] = j }
                    }
                    if (x > 0) visit(i - 1)
                    if (x + 1 < w) visit(i + 1)
                    if (y > 0) visit(i - w)
                    if (y + 1 < h) visit(i + w)
                }
                if (n < 4) continue
                val pts = ArrayList<FloatArray>(rowMin.size * 2)
                for ((y, a) in rowMin) {
                    pts += floatArrayOf(a.toFloat(), y.toFloat()); pts += floatArrayOf(rowMax[y]!!.toFloat(), y.toFloat())
                }
                val r = minAreaRect(pts) ?: continue
                val cx = r[0]; val cy = r[1]; val ux = r[2]; val uy = r[3]
                var rw = r[4]; var rh = r[5]
                if (min(rw, rh) < 2f) continue
                rw += 1f; rh += 1f
                val vx = -uy; val vy = ux
                // Mean probability inside the rectangle.
                val cs = arrayOf(
                    floatArrayOf(-1f, -1f), floatArrayOf(1f, -1f), floatArrayOf(1f, 1f), floatArrayOf(-1f, 1f),
                ).map { (su, sv) -> floatArrayOf(cx + su * ux * rw / 2 + sv * vx * rh / 2, cy + su * uy * rw / 2 + sv * vy * rh / 2) }
                val x0 = cs.minOf { it[0] }; val x1 = cs.maxOf { it[0] }
                val y0 = cs.minOf { it[1] }; val y1 = cs.maxOf { it[1] }
                var sum = 0f; var cnt = 0
                for (yy in max(floor(y0), 0f).toInt()..min(ceil(y1).toInt(), h - 1)) {
                    for (xx in max(floor(x0), 0f).toInt()..min(ceil(x1).toInt(), w - 1)) {
                        val dx = xx - cx; val dy = yy - cy
                        if (abs(dx * ux + dy * uy) <= rw / 2 && abs(dx * vx + dy * vy) <= rh / 2) {
                            sum += prob[yy * w + xx]; cnt++
                        }
                    }
                }
                if (cnt == 0 || sum / cnt < BOX) continue
                // The detector marks a shrunken core of each line; grow it back (unclip 1.5).
                val d = rw * rh * 1.5f / (2f * (rw + rh))
                rw += 2 * d; rh += 2 * d
                if (min(rw, rh) < 5f) continue
                out += upright(cx, cy, ux, uy, rw, rh)
            }
            return out
        }

        /** Top to bottom in lines, then left to right. */
        fun readingOrder(quads: List<Quad>): List<Quad> {
            fun top(q: Quad) = min(q.p[0][1], q.p[1][1])
            fun height(q: Quad) = abs(q.p[3][1] - q.p[0][1])
            val sorted = quads.sortedBy { top(it) }
            var line = 0; var lineTop = Float.NEGATIVE_INFINITY; var lineH = 0f
            val keyed = sorted.map { q ->
                if (top(q) - lineTop >= min(lineH, height(q)) / 2) {
                    line++; lineTop = top(q); lineH = height(q)
                }
                Triple(line, q.p[0][0], q)
            }
            return keyed.sortedWith(compareBy({ it.first }, { it.second })).map { it.third }
        }

        /** Greedy CTC decoding: text and the mean probability of the characters kept. */
        fun ctc(probs: FloatArray, off: Int, steps: Int, classes: Int, chars: List<String>): Pair<String, Float> {
            val s = StringBuilder()
            var sum = 0f; var n = 0; var prev = 0
            for (t in 0 until steps) {
                var best = 0; var p = -Float.MAX_VALUE
                val base = off + t * classes
                for (i in 0 until classes) { val x = probs[base + i]; if (x > p) { p = x; best = i } }
                if (best != 0 && best != prev) {
                    if (best <= chars.size) s.append(chars[best - 1]) else s.append(' ')
                    sum += p; n++
                }
                prev = best
            }
            return s.toString() to (if (n == 0) 0f else sum / n)
        }

        /** Cut a quad out, HEIGHT tall and upright; tall boxes are turned a quarter. */
        fun cut(im: Pixels, q: Quad): Pixels? {
            val tl = q.p[0]; val tr = q.p[1]; val bl = q.p[3]
            fun dist(a: FloatArray, b: FloatArray) = sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]))
            val w = dist(tl, tr); val h = dist(tl, bl)
            if (w < 2 || h < 2) return null
            val vertical = h >= 1.5f * w
            val lineW = if (vertical) h else w
            val lineH = if (vertical) w else h
            val ow = ceil(HEIGHT * lineW / lineH).toInt().coerceIn(16, 3200)
            val oh = HEIGHT
            val out = IntArray(ow * oh)
            val iw = im.w.toFloat(); val ih = im.h.toFloat()
            for (oy in 0 until oh) for (ox in 0 until ow) {
                val s = (ox + 0.5f) / ow; val t = (oy + 0.5f) / oh
                val a = if (vertical) 1 - t else s
                val b = if (vertical) s else t
                val x = (tl[0] + a * (tr[0] - tl[0]) + b * (bl[0] - tl[0]) - 0.5f).coerceIn(0f, iw - 1)
                val y = (tl[1] + a * (tr[1] - tl[1]) + b * (bl[1] - tl[1]) - 0.5f).coerceIn(0f, ih - 1)
                val x0 = floor(x).toInt(); val y0 = floor(y).toInt()
                val x1 = min(x0 + 1, im.w - 1); val y1 = min(y0 + 1, im.h - 1)
                val fx = x - x0; val fy = y - y0
                val p00 = im.argb[y0 * im.w + x0]; val p10 = im.argb[y0 * im.w + x1]
                val p01 = im.argb[y1 * im.w + x0]; val p11 = im.argb[y1 * im.w + x1]
                var c = 0xff000000.toInt()
                for (sh in intArrayOf(16, 8, 0)) {
                    fun ch(p: Int) = ((p shr sh) and 0xff).toFloat()
                    val top = ch(p00) * (1 - fx) + ch(p10) * fx
                    val bot = ch(p01) * (1 - fx) + ch(p11) * fx
                    c = c or ((top * (1 - fy) + bot * fy).roundToInt().coerceIn(0, 255) shl sh)
                }
                out[oy * ow + ox] = c
            }
            return Pixels(ow, oh, out)
        }
    }

    /** Text lines in the picture, top to bottom. */
    suspend fun read(preview: Pixels, stop: suspend () -> Boolean, detail: () -> Pixels = { preview }): List<String>? {
        val w = preview.w; val h = preview.h
        if (w < 8 || h < 8) return emptyList()
        val s = min(LIMIT.toFloat() / max(w, h), 1f)
        fun r32(x: Int) = max(((x * s) / 32f).roundToInt() * 32, 32)
        val nw = r32(w); val nh = r32(h)
        val sp = Resample.resize(preview, nw, nh)
        val n = nw * nh
        val x = FloatArray(3 * n)
        val mean = floatArrayOf(0.485f, 0.456f, 0.406f); val std = floatArrayOf(0.229f, 0.224f, 0.225f)
        for (i in 0 until n) {
            val c = sp.argb[i]
            x[i] = ((c and 0xff) / 255f - mean[0]) / std[0]
            x[n + i] = (((c shr 8) and 0xff) / 255f - mean[1]) / std[1]
            x[2 * n + i] = (((c shr 16) and 0xff) / 255f - mean[2]) / std[2]
        }
        val prob = Ort.tensor(x, 1, 3, nh.toLong(), nw.toLong()).use { t ->
            det.run(mapOf(det.inputNames.first() to t)).use { r -> Ort.floats(r.get(0)) }
        }
        check(prob.size == n) { "Unexpected text detector output" }
        val detected = boxes(prob, nw, nh)
        if (detected.isEmpty()) return emptyList()
        val full = detail()
        val sx = full.w.toFloat() / nw; val sy = full.h.toFloat() / nh
        val quads = readingOrder(detected.onEach { q -> for (p in q.p) { p[0] *= sx; p[1] *= sy } }).take(MAX_LINES)
        val crops = quads.map { cut(full, it) }
        val order = crops.indices.filter { crops[it] != null }.sortedBy { crops[it]!!.w }
        val text = arrayOfNulls<String>(crops.size)
        for ((batch, chunk) in batches(order) { crops[it]!!.w }.withIndex()) {
            if (batch > 0 && batch % 3 == 0 && stop()) return null
            val wmax = chunk.maxOf { crops[it]!!.w }
            val plane = HEIGHT * wmax
            val xb = FloatArray(chunk.size * 3 * plane)
            for ((k, i) in chunk.withIndex()) {
                val c = crops[i]!!
                for (py in 0 until c.h) for (px in 0 until c.w) {
                    val p = c.argb[py * c.w + px]
                    val o = k * 3 * plane + py * wmax + px
                    xb[o] = ((p and 0xff) / 255f - 0.5f) / 0.5f
                    xb[o + plane] = (((p shr 8) and 0xff) / 255f - 0.5f) / 0.5f
                    xb[o + 2 * plane] = (((p shr 16) and 0xff) / 255f - 0.5f) / 0.5f
                }
            }
            Ort.tensor(xb, chunk.size.toLong(), 3, HEIGHT.toLong(), wmax.toLong()).use { t ->
                rec.run(mapOf(rec.inputNames.first() to t)).use { r ->
                    val out = r.get(0) as OnnxTensor
                    val shape = out.info.shape
                    val steps = shape[1].toInt(); val classes = shape[2].toInt()
                    val probs = Ort.floats(out)
                    for ((k, i) in chunk.withIndex()) {
                        val (str, conf) = ctc(probs, k * steps * classes, steps, classes, chars)
                        val tt = str.trim()
                        if (conf >= MIN_CONF && tt.isNotEmpty()) text[i] = spaced(tt)
                    }
                }
            }
        }
        return text.filterNotNull()
    }
}
