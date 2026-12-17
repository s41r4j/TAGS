package app.tags.ai

import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** Picture resizing exactly as the desktop does it (the Rust `image` crate 0.25: `thumbnail`
 *  and `resize_exact` with the triangle filter), so the models see the same pixels on the
 *  phone as on a computer and give the same tags. */
object Resample {
    /** `image::math::resize_dimensions` with fill = false. */
    fun fitDims(w: Int, h: Int, nw: Int, nh: Int): Pair<Int, Int> {
        val ratio = min(nw.toDouble() / w, nh.toDouble() / h)
        return max((w * ratio).roundToLong(), 1).toInt() to max((h * ratio).roundToLong(), 1).toInt()
    }

    /** The desktop's working copy: `DynamicImage::thumbnail(side, side)` when larger. */
    fun workingCopy(p: Pixels, side: Int): Pixels {
        if (max(p.w, p.h) <= side) return p
        val (w, h) = fitDims(p.w, p.h, side, side)
        return thumbnail(p, w, h)
    }

    /** `imageops::thumbnail`: each source pixel counts towards one target pixel. */
    fun thumbnail(p: Pixels, nw: Int, nh: Int): Pixels {
        val width = p.w; val height = p.h
        val out = IntArray(nw * nh)
        val xr = width.toFloat() / nw; val yr = height.toFloat() / nh
        val a = p.argb
        fun ch(c: Int, k: Int) = (c shr k) and 0xff
        for (oy in 0 until nh) {
            val bottomf = oy * yr; val topf = bottomf + yr
            val bottom = ceil(bottomf).toInt().coerceIn(0, height - 1)
            val top = ceil(topf).toInt().coerceIn(bottom, height)
            for (ox in 0 until nw) {
                val leftf = ox * xr; val rightf = leftf + xr
                val left = ceil(leftf).toInt().coerceIn(0, width - 1)
                val right = ceil(rightf).toInt().coerceIn(left, width)
                var r: Int; var g: Int; var b: Int
                if (bottom != top && left != right) {
                    var sr = 0L; var sg = 0L; var sb = 0L
                    for (y in bottom until top) {
                        val row = y * width
                        for (x in left until right) {
                            val c = a[row + x]; sr += ch(c, 16); sg += ch(c, 8); sb += ch(c, 0)
                        }
                    }
                    val n = ((right - left) * (top - bottom)).toLong()
                    val round = n / 2
                    r = ((sr + round) / n).toInt(); g = ((sg + round) / n).toInt(); b = ((sb + round) / n).toInt()
                } else if (bottom != top) {
                    val fract = (frac(leftf) + frac(rightf)) / 2f
                    val l = right - 1
                    var lr = 0L; var lg = 0L; var lb = 0L; var rr = 0L; var rg = 0L; var rb = 0L
                    for (y in bottom until top) {
                        val c1 = a[y * width + l]; val c2 = a[y * width + l + 1]
                        lr += ch(c1, 16); lg += ch(c1, 8); lb += ch(c1, 0)
                        rr += ch(c2, 16); rg += ch(c2, 8); rb += ch(c2, 0)
                    }
                    val fr = fract / (top - bottom); val fl = (1f - fract) / (top - bottom)
                    r = (fl * lr + fr * rr).toInt(); g = (fl * lg + fr * rg).toInt(); b = (fl * lb + fr * rb).toInt()
                } else if (left != right) {
                    val fract = (frac(topf) + frac(bottomf)) / 2f
                    val bt = top - 1
                    var br = 0L; var bg = 0L; var bb = 0L; var tr = 0L; var tg = 0L; var tb = 0L
                    for (x in left until right) {
                        val c1 = a[bt * width + x]; val c2 = a[(bt + 1) * width + x]
                        br += ch(c1, 16); bg += ch(c1, 8); bb += ch(c1, 0)
                        tr += ch(c2, 16); tg += ch(c2, 8); tb += ch(c2, 0)
                    }
                    val ft = fract / (right - left); val fb = (1f - fract) / (right - left)
                    r = (fb * br + ft * tr).toInt(); g = (fb * bg + ft * tg).toInt(); b = (fb * bb + ft * tb).toInt()
                } else {
                    val fv = (frac(topf) + frac(bottomf)) / 2f
                    val fh = (frac(leftf) + frac(rightf)) / 2f
                    val l = right - 1; val bt = top - 1
                    val bl = a[bt * width + l]; val tl = a[(bt + 1) * width + l]
                    val brc = a[bt * width + l + 1]; val trc = a[(bt + 1) * width + l + 1]
                    val ftr = fv * fh; val ftl = fv * (1 - fh); val fbr = (1 - fv) * fh; val fbl = (1 - fv) * (1 - fh)
                    fun mix(k: Int) = (fbr * ch(brc, k) + ftr * ch(trc, k) + fbl * ch(bl, k) + ftl * ch(tl, k)).toInt()
                    r = mix(16); g = mix(8); b = mix(0)
                }
                out[oy * nw + ox] = (0xff shl 24) or (r.coerceIn(0, 255) shl 16) or (g.coerceIn(0, 255) shl 8) or b.coerceIn(0, 255)
            }
        }
        return Pixels(nw, nh, out)
    }

    private fun frac(x: Float) = x - floor(x)

    private class Taps(val left: IntArray, val weights: Array<FloatArray>)

    private fun taps(src: Int, dst: Int): Taps {
        val ratio = src.toFloat() / dst
        val sratio = if (ratio < 1f) 1f else ratio
        val support = 1f * sratio
        val lefts = IntArray(dst)
        val ws = Array(dst) { o ->
            val input = (o + 0.5f) * ratio
            val left = floor(input - support).toLong().coerceIn(0, (src - 1).toLong()).toInt()
            val right = ceil(input + support).toLong().coerceIn((left + 1).toLong(), src.toLong()).toInt()
            val c = input - 0.5f
            val w = FloatArray(right - left) { i ->
                val x = kotlin.math.abs((left + i - c) / sratio)
                if (x < 1f) 1f - x else 0f
            }
            val sum = w.sum()
            for (i in w.indices) w[i] /= sum
            lefts[o] = left
            w
        }
        return Taps(lefts, ws)
    }

    /** `imageops::resize` with `FilterType::Triangle`: rows first into floats, then columns,
     *  rounded to the nearest value. */
    fun resize(p: Pixels, nw: Int, nh: Int): Pixels {
        if (nw == p.w && nh == p.h) return p
        val w = p.w; val h = p.h
        val vt = taps(h, nh)
        val mid = FloatArray(w * nh * 3)
        val a = p.argb
        for (oy in 0 until nh) {
            val left = vt.left[oy]; val ws = vt.weights[oy]
            for (x in 0 until w) {
                var r = 0f; var g = 0f; var b = 0f
                for (i in ws.indices) {
                    val c = a[(left + i) * w + x]; val k = ws[i]
                    r += ((c shr 16) and 0xff) * k; g += ((c shr 8) and 0xff) * k; b += (c and 0xff) * k
                }
                val o = (oy * w + x) * 3
                mid[o] = r; mid[o + 1] = g; mid[o + 2] = b
            }
        }
        val ht = taps(w, nw)
        val out = IntArray(nw * nh)
        for (ox in 0 until nw) {
            val left = ht.left[ox]; val ws = ht.weights[ox]
            for (y in 0 until nh) {
                var r = 0f; var g = 0f; var b = 0f
                val row = y * w
                for (i in ws.indices) {
                    val o = (row + left + i) * 3; val k = ws[i]
                    r += mid[o] * k; g += mid[o + 1] * k; b += mid[o + 2] * k
                }
                out[y * nw + ox] = (0xff shl 24) or (near(r) shl 16) or (near(g) shl 8) or near(b)
            }
        }
        return Pixels(nw, nh, out)
    }

    private fun near(x: Float): Int = x.coerceIn(0f, 255f).roundToInt()

    fun crop(p: Pixels, x0: Int, y0: Int, w: Int, h: Int): Pixels {
        val x = x0.coerceIn(0, p.w - 1); val y = y0.coerceIn(0, p.h - 1)
        val cw = min(w, p.w - x); val ch = min(h, p.h - y)
        val out = IntArray(cw * ch)
        for (r in 0 until ch) System.arraycopy(p.argb, (y + r) * p.w + x, out, r * cw, cw)
        return Pixels(cw, ch, out)
    }

    /** `p` in the top-left of a black size×size picture. */
    fun canvas(p: Pixels, size: Int): Pixels {
        val out = IntArray(size * size) { 0xff000000.toInt() }
        for (r in 0 until min(p.h, size)) System.arraycopy(p.argb, r * p.w, out, r * size, min(p.w, size))
        return Pixels(size, size, out)
    }
}
