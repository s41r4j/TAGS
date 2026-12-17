package app.tags.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

/* The photo editor's arithmetic, ported from the desktop's (ui/editor.js) so an edit looks the
   same on both. An edit is a recipe: geometry, adjustments, a filter and markup. It is drawn on
   a screen-sized preview while editing and once more at full size when saving. */

/** Crop, as fractions of the turned picture. */
data class Crop(val x: Float = 0f, val y: Float = 0f, val w: Float = 1f, val h: Float = 1f)

/** Markup: "pen" (points), "rect", "arrow" and "blur" (two corners). Coordinates are 0..1 of the
 *  output; width is thousandths of its diagonal. */
data class Mark(val t: String, val color: Int, val width: Float, val pts: List<Pair<Float, Float>>)

data class Recipe(
    val base: Int = 0,
    val rot: Int = 0,
    val flipX: Boolean = false,
    val flipY: Boolean = false,
    val angle: Float = 0f,
    val crop: Crop = Crop(),
    val adj: Map<String, Int> = emptyMap(),
    val filter: String = "none",
    val marks: List<Mark> = emptyList(),
    /** An Enhance result at less than full strength: blended with the picture it came from. */
    val mix: Float = 1f,
)

class Adjust(val key: String, val name: String, val lo: Int, val hi: Int, val group: String)

val ADJUST = listOf(
    Adjust("exposure", "Exposure", -100, 100, "Light"),
    Adjust("brightness", "Brightness", -100, 100, "Light"),
    Adjust("contrast", "Contrast", -100, 100, "Light"),
    Adjust("highlights", "Highlights", -100, 100, "Light"),
    Adjust("shadows", "Shadows", -100, 100, "Light"),
    Adjust("saturation", "Saturation", -100, 100, "Colour"),
    Adjust("warmth", "Warmth", -100, 100, "Colour"),
    Adjust("tint", "Tint", -100, 100, "Colour"),
    Adjust("sharpness", "Sharpness", 0, 100, "Detail & effects"),
    Adjust("blur", "Blur", 0, 100, "Detail & effects"),
    Adjust("grain", "Grain", 0, 100, "Detail & effects"),
    Adjust("vignette", "Vignette", 0, 100, "Detail & effects"),
)

class Filter(val name: String, val adj: Map<String, Int> = emptyMap(), val mono: Float = 0f, val sepia: Float = 0f)

val FILTERS: Map<String, Filter> = linkedMapOf(
    "none" to Filter("Original"),
    "vivid" to Filter("Vivid", mapOf("saturation" to 35, "contrast" to 15)),
    "warm" to Filter("Warm", mapOf("warmth" to 35, "saturation" to 5)),
    "cool" to Filter("Cool", mapOf("warmth" to -35, "tint" to -5)),
    "chrome" to Filter("Chrome", mapOf("contrast" to 20, "saturation" to 15, "highlights" to -15)),
    "drama" to Filter("Drama", mapOf("contrast" to 35, "shadows" to 20, "highlights" to -30, "saturation" to -10, "vignette" to 25)),
    "fade" to Filter("Fade", mapOf("contrast" to -25, "shadows" to 25, "saturation" to -20)),
    "matte" to Filter("Matte", mapOf("shadows" to 30, "contrast" to -10, "saturation" to -10)),
    "vintage" to Filter("Vintage", mapOf("contrast" to -10, "warmth" to 20, "vignette" to 30, "grain" to 20), sepia = 0.35f),
    "sepia" to Filter("Sepia", sepia = 1f),
    "mono" to Filter("Mono", mapOf("contrast" to 10), mono = 1f),
    "noir" to Filter("Noir", mapOf("contrast" to 45, "exposure" to -10, "vignette" to 35), mono = 1f),
)

val MARK_COLORS = intArrayOf(
    0xFFFF3B30.toInt(), 0xFFFF9500.toInt(), 0xFFFFCC00.toInt(), 0xFF34C759.toInt(),
    0xFF0A84FF.toInt(), 0xFFBF5AF2.toInt(), 0xFFFFFFFF.toInt(), 0xFF000000.toInt(),
)

/* ---------- geometry ---------- */

/** The picture's size after its quarter turns. */
fun frameOf(r: Recipe, w: Int, h: Int): Pair<Int, Int> = if (r.rot % 2 != 0) h to w else w to h

/** How much a straightened picture is enlarged so its corners stay filled. */
fun coverScale(w: Float, h: Float, a: Double): Float {
    val c = abs(cos(a)); val s = abs(sin(a))
    return max((w * c + h * s) / w, (w * s + h * c) / h).toFloat()
}

fun outputSize(r: Recipe, w: Int, h: Int): Pair<Int, Int> {
    val (fw, fh) = frameOf(r, w, h)
    return max(1, (r.crop.w * fw).roundToInt()) to max(1, (r.crop.h * fh).roundToInt())
}

/** The base picture to draw, with the picture it was made from if it's blended in (Enhance at
 *  less than full strength). `w`, `h` are the base's real size; the bitmaps may be smaller. */
class Source(val img: Bitmap, val w: Int, val h: Int, val under: Bitmap? = null)

/** Draw the base through turns, flips, straightening and crop onto a canvas `outW` wide.
 *  `full`: the whole turned picture, ignoring the crop (the crop screen shows it all). */
fun drawGeometry(canvas: Canvas, r: Recipe, src: Source, outW: Int, full: Boolean = false) {
    val (fw, fh) = frameOf(r, src.w, src.h)
    val W = fw.toFloat(); val H = fh.toFloat()
    val crop = if (full) Crop() else r.crop
    val k = outW / (crop.w * W)
    val a = r.angle * PI / 180
    val s = coverScale(W, H, a)
    val m = Matrix()
    // Built back to front: these are pre-multiplied in the same order the desktop's canvas
    // calls run, so the last step here is the first applied to the picture.
    m.preScale(k, k)
    m.preTranslate(-crop.x * W, -crop.y * H)
    m.preTranslate(W / 2, H / 2)
    m.preRotate(r.angle)
    m.preScale(s * (if (r.flipX) -1 else 1), s * (if (r.flipY) -1 else 1))
    m.preRotate(r.rot * 90f)
    canvas.save()
    canvas.concat(m)
    val dst = RectF(-src.w / 2f, -src.h / 2f, src.w / 2f, src.h / 2f)
    val p = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    val under = src.under
    if (under != null && r.mix < 1f) {
        canvas.drawBitmap(under, null, dst, p)
        p.alpha = (r.mix.coerceIn(0f, 1f) * 255).roundToInt()
    }
    canvas.drawBitmap(src.img, null, dst, p)
    canvas.restore()
}

/** A turned, straightened and cropped copy of `src`, `outW` × `outH`. */
fun renderGeometry(r: Recipe, src: Source, outW: Int, outH: Int, full: Boolean = false, alpha: Boolean = true): Bitmap {
    val b = Bitmap.createBitmap(outW, outH, Bitmap.Config.ARGB_8888)
    b.setHasAlpha(alpha)
    drawGeometry(Canvas(b), r, src, outW, full)
    return b
}

/* ---------- colour and texture ---------- */

class Effective(val v: Map<String, Float>, val mono: Float, val sepia: Float) {
    operator fun get(k: String): Float = v[k] ?: 0f
}

fun effective(r: Recipe): Effective {
    val f = FILTERS[r.filter] ?: FILTERS.getValue("none")
    val v = HashMap<String, Float>()
    for (a in ADJUST) v[a.key] = ((r.adj[a.key] ?: 0) + (f.adj[a.key] ?: 0)).coerceIn(a.lo, a.hi) / 100f
    return Effective(v, f.mono, f.sepia)
}

private fun toLin(x: Double) = if (x <= 0.04045) x / 12.92 else ((x + 0.055) / 1.055).pow(2.4)
private fun toSrgb(x: Double) = if (x <= 0.0031308) x * 12.92 else 1.055 * x.pow(1 / 2.4) - 0.055

class ColourPlan(val luts: Array<IntArray>, val m: FloatArray, val identity: Boolean) {
    val flat: Boolean get() = identity && luts.all { t -> t.indices.all { t[it] == it } }
}

/** One lookup table per channel for every per-channel step, then one colour matrix. */
fun colourPlan(v: Effective): ColourPlan {
    val warmth = v["warmth"].toDouble(); val tint = v["tint"].toDouble()
    val gain = doubleArrayOf(1 + 0.22 * warmth + 0.08 * tint, 1 - 0.18 * tint, 1 - 0.22 * warmth + 0.08 * tint)
    val ev = 2.0.pow(v["exposure"] * 2.0)
    val gamma = 2.0.pow(-v["brightness"] * 0.8)
    val sh = v["shadows"].toDouble(); val hl = v["highlights"].toDouble(); val ct = v["contrast"].toDouble()
    val luts = Array(3) { c ->
        IntArray(256) { i ->
            var x = toSrgb(min(1.0, toLin(i / 255.0) * ev * gain[c]))
            x = x.pow(gamma)
            x += sh * 1.5 * x * (1 - x) * (1 - x)
            x += hl * 1.5 * x * x * (1 - x)
            x = (x - 0.5) * (if (ct >= 0) 1 + ct * 1.2 else 1 + ct * 0.8) + 0.5
            (x.coerceIn(0.0, 1.0) * 255).roundToInt()
        }
    }
    // Saturation, then mono / sepia blended in.
    val s = 1 + v["saturation"]
    val lr = 0.2126f; val lg = 0.7152f; val lb = 0.0722f
    var m = floatArrayOf(
        lr * (1 - s) + s, lg * (1 - s), lb * (1 - s),
        lr * (1 - s), lg * (1 - s) + s, lb * (1 - s),
        lr * (1 - s), lg * (1 - s), lb * (1 - s) + s,
    )
    val id = floatArrayOf(1f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f)
    fun mix(a: FloatArray, b: FloatArray, t: Float) = FloatArray(9) { a[it] * (1 - t) + b[it] * t }
    fun mul(a: FloatArray, b: FloatArray) = FloatArray(9) { i ->
        val r = i / 3; val c = i % 3
        a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c]
    }
    if (v.mono > 0) m = mul(mix(id, floatArrayOf(lr, lg, lb, lr, lg, lb, lr, lg, lb), v.mono), m)
    if (v.sepia > 0) m = mul(mix(id, floatArrayOf(0.393f, 0.769f, 0.189f, 0.349f, 0.686f, 0.168f, 0.272f, 0.534f, 0.131f), v.sepia), m)
    val identity = m.indices.all { abs(m[it] - id[it]) < 1e-6f }
    return ColourPlan(luts, m, identity)
}

private fun clamp255(x: Float): Int = if (x <= 0f) 0 else if (x >= 255f) 255 else (x + 0.5f).toInt()

/** Three box blurs ≈ a Gaussian, on packed ARGB; alpha kept. `tmp` is scratch the same size. */
fun boxBlur(d: IntArray, w: Int, h: Int, radius: Float, tmp: IntArray = IntArray(d.size)) {
    val r = max(1, radius.roundToInt())
    val div = 2 * r + 1
    fun pass(src: IntArray, dst: IntArray, len: Int, lines: Int, stride: Int, step: Int) {
        for (line in 0 until lines) {
            val o = line * stride
            var ar = 0; var ag = 0; var ab = 0
            for (i in -r..r) {
                val p = src[o + i.coerceIn(0, len - 1) * step]
                ar += (p shr 16) and 255; ag += (p shr 8) and 255; ab += p and 255
            }
            for (i in 0 until len) {
                val here = src[o + i * step]
                dst[o + i * step] = (here and -0x1000000) or
                    (((ar + div / 2) / div) shl 16) or (((ag + div / 2) / div) shl 8) or ((ab + div / 2) / div)
                val add = src[o + min(len - 1, i + r + 1) * step]
                val sub = src[o + max(0, i - r) * step]
                ar += ((add shr 16) and 255) - ((sub shr 16) and 255)
                ag += ((add shr 8) and 255) - ((sub shr 8) and 255)
                ab += (add and 255) - (sub and 255)
            }
        }
    }
    repeat(3) {
        pass(d, tmp, w, h, w, 1)
        pass(tmp, d, h, w, 1, w)
    }
}

/** True when the recipe changes colour or texture at all. */
fun develops(r: Recipe): Boolean {
    val v = effective(r)
    return !colourPlan(v).flat || v["blur"] != 0f || v["sharpness"] != 0f || v["vignette"] != 0f || v["grain"] != 0f
}

/** Colour, blur, sharpening, vignette and grain, in place. `px` is how many output pixels one
 *  pixel here stands for, so the preview matches the saved file. */
fun develop(bmp: Bitmap, r: Recipe, px: Float) {
    if (!develops(r)) return
    val w = bmp.width; val h = bmp.height
    val d = IntArray(w * h)
    bmp.getPixels(d, 0, w, 0, 0, w, h)
    develop(d, w, h, r, px)
    bmp.setPixels(d, 0, w, 0, 0, w, h)
}

/** [develop] on packed ARGB pixels, in place (the unit tests check this against the desktop). */
fun develop(d: IntArray, w: Int, h: Int, r: Recipe, px: Float) {
    val v = effective(r)
    val plan = colourPlan(v)
    val flat = plan.flat
    if (!flat) {
        val R = plan.luts[0]; val G = plan.luts[1]; val B = plan.luts[2]; val m = plan.m
        for (i in d.indices) {
            val p = d[i]
            val r0 = R[(p shr 16) and 255]; val g0 = G[(p shr 8) and 255]; val b0 = B[p and 255]
            d[i] = if (plan.identity) (p and -0x1000000) or (r0 shl 16) or (g0 shl 8) or b0
            else (p and -0x1000000) or
                (clamp255(m[0] * r0 + m[1] * g0 + m[2] * b0) shl 16) or
                (clamp255(m[3] * r0 + m[4] * g0 + m[5] * b0) shl 8) or
                clamp255(m[6] * r0 + m[7] * g0 + m[8] * b0)
        }
    }
    val diag = hypot(w.toFloat(), h.toFloat()) * px
    var tmp: IntArray? = null
    if (v["blur"] > 0f) {
        tmp = IntArray(d.size)
        boxBlur(d, w, h, (v["blur"] * 0.012f * diag) / px / 2, tmp)
    }
    if (v["sharpness"] > 0f) {
        val soft = d.copyOf()
        boxBlur(soft, w, h, max(1f, 1.2f / px), tmp ?: IntArray(d.size).also { tmp = it })
        tmp = null
        val amt = v["sharpness"] * 1.6f * min(1f, 1f / px + 0.35f)
        for (i in d.indices) {
            val p = d[i]; val q = soft[i]
            fun ch(sh: Int): Int {
                val a = (p shr sh) and 255; val b = (q shr sh) and 255
                return clamp255(a + amt * (a - b))
            }
            d[i] = (p and -0x1000000) or (ch(16) shl 16) or (ch(8) shl 8) or ch(0)
        }
    }
    tmp = null
    val vig = v["vignette"]; val grain = v["grain"]
    if (vig > 0f || grain > 0f) {
        val cx = w / 2f; val cy = h / 2f; val rr = hypot(cx, cy)
        val amp = grain * 46f
        var seed = 1234567L
        for (y in 0 until h) {
            for (x in 0 until w) {
                val i = y * w + x
                var f = 1f
                if (vig > 0f) {
                    val rad = hypot(x - cx, y - cy) / rr
                    val t = ((rad - 0.4f) / 0.6f).coerceIn(0f, 1f)
                    f = 1 - vig * 0.8f * t * t * (3 - 2 * t)
                }
                var n = 0f
                if (amp > 0f) {
                    seed = (seed * 1103515245L + 12345L) and 0x7fffffffL
                    n = ((seed.toFloat() / 0x7fffffff) - 0.5f) * amp
                }
                val p = d[i]
                d[i] = (p and -0x1000000) or
                    (clamp255(((p shr 16) and 255) * f + n) shl 16) or
                    (clamp255(((p shr 8) and 255) * f + n) shl 8) or
                    clamp255((p and 255) * f + n)
            }
        }
    }
}

/* ---------- markup ---------- */

/** Privacy blur first, then pen, boxes and arrows. */
fun drawMarks(bmp: Bitmap, marks: List<Mark>) {
    if (marks.isEmpty()) return
    val c = Canvas(bmp)
    val w = bmp.width.toFloat(); val h = bmp.height.toFloat()
    val diag = hypot(w, h)
    for (m in marks) {
        if (m.t != "blur" || m.pts.size < 2) continue
        val (a, b) = m.pts[0] to m.pts[1]
        val x = (min(a.first, b.first) * w).roundToInt().coerceIn(0, bmp.width - 1)
        val y = (min(a.second, b.second) * h).roundToInt().coerceIn(0, bmp.height - 1)
        val rw = (abs(b.first - a.first) * w).roundToInt().coerceAtMost(bmp.width - x)
        val rh = (abs(b.second - a.second) * h).roundToInt().coerceAtMost(bmp.height - y)
        if (rw < 2 || rh < 2) continue
        val block = max(6, (max(rw, rh) / 14f).roundToInt())
        val small = Bitmap.createScaledBitmap(Bitmap.createBitmap(bmp, x, y, rw, rh), max(1, (rw.toFloat() / block).roundToInt()), max(1, (rh.toFloat() / block).roundToInt()), true)
        // Blocks, not a blur: no smoothing when scaling back up (Android smooths by default).
        c.drawBitmap(small, null, Rect(x, y, x + rw, y + rh), Paint().apply { isFilterBitmap = false; isAntiAlias = false })
        small.recycle()
    }
    for (m in marks) {
        if (m.t == "blur") continue
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = m.color
            strokeWidth = m.width / 1000f * diag
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        when (m.t) {
            "pen" -> if (m.pts.isNotEmpty()) {
                val path = Path()
                path.moveTo(m.pts[0].first * w, m.pts[0].second * h)
                for (i in 1 until m.pts.size - 1) {
                    val (x0, y0) = m.pts[i]; val (x1, y1) = m.pts[i + 1]
                    path.quadTo(x0 * w, y0 * h, (x0 + x1) / 2 * w, (y0 + y1) / 2 * h)
                }
                val last = m.pts.last()
                path.lineTo(last.first * w + 0.01f, last.second * h)
                c.drawPath(path, p)
            }
            "rect" -> if (m.pts.size >= 2) {
                val (a, b) = m.pts[0] to m.pts[1]
                c.drawRect(min(a.first, b.first) * w, min(a.second, b.second) * h, max(a.first, b.first) * w, max(a.second, b.second) * h, p)
            }
            "arrow" -> if (m.pts.size >= 2) {
                val x0 = m.pts[0].first * w; val y0 = m.pts[0].second * h
                val x1 = m.pts[1].first * w; val y1 = m.pts[1].second * h
                if (hypot(x1 - x0, y1 - y0) < 2) continue
                val ang = atan2(y1 - y0, x1 - x0)
                val head = max(p.strokeWidth * 3.2f, 10f)
                c.drawLine(x0, y0, x1 - cos(ang) * head * 0.6f, y1 - sin(ang) * head * 0.6f, p)
                val tip = Path().apply {
                    moveTo(x1, y1)
                    lineTo(x1 - head * cos(ang - 0.45f), y1 - head * sin(ang - 0.45f))
                    lineTo(x1 - head * cos(ang + 0.45f), y1 - head * sin(ang + 0.45f))
                    close()
                }
                p.style = Paint.Style.FILL_AND_STROKE
                p.strokeWidth = 1f
                c.drawPath(tip, p)
            }
        }
    }
}

/* ---------- auto ---------- */

/** Exposure, contrast, shadows, highlights and saturation from the picture's own levels. */
fun autoAdjust(bmp: Bitmap): Map<String, Int> {
    val k = min(1f, 320f / max(bmp.width, bmp.height))
    val t = if (k < 1f) Bitmap.createScaledBitmap(bmp, max(1, (bmp.width * k).roundToInt()), max(1, (bmp.height * k).roundToInt()), true) else bmp
    val d = IntArray(t.width * t.height)
    t.getPixels(d, 0, t.width, 0, 0, t.width, t.height)
    if (t !== bmp) t.recycle()
    val lum = ArrayList<Float>(d.size)
    var chroma = 0.0; var n = 0
    for (p in d) {
        if ((p ushr 24) < 8) continue
        val r = ((p shr 16) and 255) / 255f; val g = ((p shr 8) and 255) / 255f; val b = (p and 255) / 255f
        lum += 0.2126f * r + 0.7152f * g + 0.0722f * b
        chroma += (max(r, max(g, b)) - min(r, min(g, b))).toDouble(); n++
    }
    if (lum.isEmpty()) return emptyMap()
    lum.sort()
    fun q(p: Double) = lum[min(lum.size - 1, (p * lum.size).toInt())].toDouble()
    val lo = q(0.01); val mid = q(0.5); val hi = q(0.99)
    val sat = chroma / n
    fun cl(v: Double, a: Int, b: Int) = v.coerceIn(a.toDouble(), b.toDouble()).roundToInt()
    val log2 = { x: Double -> kotlin.math.ln(x) / kotlin.math.ln(2.0) }
    val a = linkedMapOf(
        "exposure" to cl((log2(toLin(0.46) / max(0.005, toLin(mid))) / 2) * 100 * 0.7, -45, 45),
        "contrast" to cl((0.85 - (hi - lo)) * 70, -10, 30),
        "shadows" to if (lo < 0.04) cl((0.04 - lo) * 500, 0, 25) else 0,
        "highlights" to if (hi > 0.97) -cl((hi - 0.97) * 900, 0, 30) else 0,
        "saturation" to if (sat < 0.18) cl((0.18 - sat) * 120, 0, 15) else 0,
    )
    return a.filterValues { it != 0 }
}

/** Turn what's on screen a quarter (d = 1 clockwise), keeping the crop on the same part of the
 *  picture. With one flip on, a quarter turn of the source runs the other way on screen. */
fun turn(r: Recipe, d: Int): Recipe {
    val rot = (r.rot + (if (r.flipX != r.flipY) -d else d) + 4) % 4
    val c = r.crop
    val crop = if (d > 0) Crop(1 - c.y - c.h, c.x, c.h, c.w) else Crop(c.y, 1 - c.x - c.w, c.h, c.w)
    return r.copy(rot = rot, crop = crop)
}

fun clampCrop(c: Crop): Crop {
    val w = c.w.coerceIn(0.02f, 1f); val h = c.h.coerceIn(0.02f, 1f)
    return Crop(c.x.coerceIn(0f, 1 - w), c.y.coerceIn(0f, 1 - h), w, h)
}

/** The largest crop of aspect `ratio` (width / height of the output) inside the current one,
 *  around its centre. */
fun fitAspect(r: Recipe, w: Int, h: Int, ratio: Float): Crop {
    val (fw, fh) = frameOf(r, w, h)
    val c = r.crop
    val cx = c.x + c.w / 2; val cy = c.y + c.h / 2
    var nw = c.w; var nh = c.w * fw / ratio / fh
    if (nh > c.h) { nh = c.h; nw = c.h * fh * ratio / fw }
    return clampCrop(Crop(cx - nw / 2, cy - nh / 2, nw, nh))
}
