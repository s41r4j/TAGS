package app.tags.edit

import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** The video editor's recipe: the same JSON as the desktop's (src/video_edit.rs `Recipe`), so
 *  the two describe an edit the same way. Clips name their file by content URI here ("uri");
 *  the desktop uses its library hash ("hash").
 *
 *  Not on the phone yet: crossfades, a cover frame, and blur / sharpening / grain / vignette
 *  on video (the colour adjustments and filters are the same). Media3's sequences join clips
 *  with cuts, and its effects run on the GPU without those four. */
const val STILL_SECONDS = 3.0

data class VClip(
    val uri: String,
    /** "video" or "image". */
    val kind: String,
    /** Trim in seconds of the source; a picture runs from 0 to its time on screen. */
    val start: Double,
    val end: Double,
    val speed: Double = 1.0,
    /** 0 (muted) to 2. */
    val volume: Double = 1.0,
) {
    val length: Double get() = max(0.0, (end - start) / speed.coerceIn(0.25, 4.0))
    val video: Boolean get() = kind == "video"
}

data class VRecipe(
    val clips: List<VClip> = emptyList(),
    /** "original", "9:16", "1:1", "4:5", "16:9". */
    val aspect: String = "original",
    /** "fill" crops to the frame, "fit" adds black bars. */
    val fit: String = "fill",
    /** Quarter turns clockwise. */
    val rotate: Int = 0,
    val filter: String = "none",
    val adj: Map<String, Int> = emptyMap(),
    /** Short side of the output at most. */
    val size: Int = 1080,
    val mute: Boolean = false,
) {
    val length: Double get() = clips.sumOf { it.length }

    /** Where each clip starts in the finished video. */
    fun starts(): List<Double> {
        var t = 0.0
        return clips.map { c -> t.also { t += c.length } }
    }

    /** Clip index and seconds into it at time t of the finished video. */
    fun at(t: Double): Pair<Int, Double> {
        var s = 0.0
        clips.forEachIndexed { i, c ->
            if (t < s + c.length || i == clips.size - 1) return i to (t - s).coerceIn(0.0, c.length)
            s += c.length
        }
        return 0 to 0.0
    }

    /** The photo editor's recipe with the same look (colour only). */
    fun look(): Recipe = Recipe(adj = adj, filter = filter)

    fun toJson(): String = JSONObject().apply {
        put("v", 1)
        put("clips", JSONArray().apply {
            for (c in clips) put(JSONObject().apply {
                put("uri", c.uri); put("kind", c.kind); put("in", c.start); put("out", c.end); put("speed", c.speed); put("volume", c.volume)
            })
        })
        put("aspect", aspect); put("fit", fit); put("rotate", rotate); put("filter", filter)
        put("adj", JSONObject().apply { for ((k, v) in adj) put(k, v) })
        put("transition", "none"); put("fade", 0.5); put("cover", -1); put("size", size); put("mute", mute)
    }.toString()

    companion object {
        fun fromJson(s: String): VRecipe {
            val o = JSONObject(s)
            val a = o.optJSONArray("clips") ?: JSONArray()
            val clips = (0 until a.length()).map { i ->
                val c = a.getJSONObject(i)
                VClip(c.optString("uri", c.optString("hash")), c.optString("kind", "video"), c.optDouble("in", 0.0), c.optDouble("out", STILL_SECONDS), c.optDouble("speed", 1.0), c.optDouble("volume", 1.0))
            }
            val adj = o.optJSONObject("adj")
            return VRecipe(
                clips, o.optString("aspect", "original"), o.optString("fit", "fill"), o.optInt("rotate", 0),
                o.optString("filter", "none"), adj?.keys()?.asSequence()?.associateWith { adj.getInt(it) } ?: emptyMap(),
                o.optInt("size", 1080), o.optBoolean("mute", false),
            )
        }
    }
}

/** Output size, as the desktop's frame_size(): the frame's shape at `size` on the short side,
 *  never larger than the first clip, even numbers, at most 3840 on the long side. */
fun frameSize(r: VRecipe, firstW: Int, firstH: Int): Pair<Int, Int> {
    var w = max(1, firstW); var h = max(1, firstH)
    if (r.rotate % 2 == 1) { val t = w; w = h; h = t }
    val shape = when (r.aspect) {
        "9:16" -> 9.0 / 16; "1:1" -> 1.0; "4:5" -> 4.0 / 5; "16:9" -> 16.0 / 9; "4:3" -> 4.0 / 3; "3:4" -> 3.0 / 4
        else -> w.toDouble() / h
    }
    val short = min(max(2, min(w, h)).toDouble(), r.size.coerceIn(240, 2160).toDouble())
    var ow = if (shape >= 1) short * shape else short
    var oh = if (shape >= 1) short else short / shape
    val long = max(ow, oh)
    if (long > 3840) { ow *= 3840 / long; oh *= 3840 / long }
    fun even(x: Double) = max(2, (x / 2).roundToInt() * 2)
    return even(ow) to even(oh)
}

/** The colour plan as a 3D LUT for Media3 (`lut[r][g][b]` = ARGB), or null when it changes
 *  nothing: the same tables and matrix as the photo editor, so filters match. */
fun lutCube(r: VRecipe, n: Int = 33): Array<Array<IntArray>>? {
    val plan = colourPlan(effective(r.look()))
    if (plan.flat) return null
    val m = plan.m
    fun lerp(t: IntArray, x: Double): Double {
        val i = min(254, x.toInt()); val f = x - i
        return t[i] * (1 - f) + t[i + 1] * f
    }
    fun ch(x: Double) = (x.coerceIn(0.0, 255.0) + 0.5).toInt()
    return Array(n) { ri ->
        Array(n) { gi ->
            IntArray(n) { bi ->
                val at = { k: Int -> k * 255.0 / (n - 1) }
                val x = lerp(plan.luts[0], at(ri)); val y = lerp(plan.luts[1], at(gi)); val z = lerp(plan.luts[2], at(bi))
                val ro = m[0] * x + m[1] * y + m[2] * z
                val go = m[3] * x + m[4] * y + m[5] * z
                val bo = m[6] * x + m[7] * y + m[8] * z
                (0xFF shl 24) or (ch(ro) shl 16) or (ch(go) shl 8) or ch(bo)
            }
        }
    }
}
