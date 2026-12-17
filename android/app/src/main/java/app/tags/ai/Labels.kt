package app.tags.ai

import android.content.Context
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.max
import kotlin.math.sqrt

/** The tag vocabulary and its precomputed SigLIP 2 text vectors (assets/vocab.json and
 *  labels.bin, made from the desktop's src/vocab.rs and labels.json). */
class Vocab(
    val labels: List<String>,
    val details: List<String>,
    val parents: List<Pair<String, Set<String>>>,
    /** One unit vector per label, then per people detail. */
    val vectors: Array<FloatArray>,
    val means: FloatArray,
) {
    val dim get() = vectors[0].size

    companion object {
        fun load(context: Context): Vocab {
            val j = JSONObject(context.assets.open("vocab.json").use { it.readBytes().decodeToString() })
            val labels = j.getJSONArray("labels").let { a -> List(a.length()) { a.getString(it) } }
            val details = j.getJSONArray("details").let { a -> List(a.length()) { a.getString(it) } }
            val parents = j.getJSONArray("parents").let { a ->
                List(a.length()) {
                    val p = a.getJSONArray(it)
                    val kids = p.getJSONArray(1)
                    p.getString(0) to List(kids.length()) { k -> kids.getString(k) }.toSet()
                }
            }
            val means = j.getJSONArray("means").let { a -> FloatArray(a.length()) { a.getDouble(it).toFloat() } }
            val dim = j.getInt("dim")
            val bytes = context.assets.open("labels.bin").use { it.readBytes() }
            val fb = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
            val n = labels.size + details.size
            require(fb.remaining() == n * dim) { "labels.bin doesn't match vocab.json" }
            val vectors = Array(n) { FloatArray(dim).also { v -> fb.get(v) } }
            return Vocab(labels, details, parents, vectors, means)
        }
    }

    fun parentsOf(label: String): List<String> = parents.filter { label in it.second }.map { it.first }
}

/** A label's score against one picture: cosine with "a photo of <label>" and the label's
 *  average cosine over everyday reference photos. */
data class Score(val label: String, val cos: Float, val mean: Float)

/** What other sources measured about the picture, used to overrule the image model. */
data class Evidence(val faces: Int? = null, val colorful: Boolean? = null) {
    fun vetoes(label: String): Boolean {
        faces?.let { n ->
            if (n == 1 && label in Tagging.MANY_PEOPLE) return true
            if (n >= 3 && label in Tagging.ONE_FACE) return true
            if (n == 0 && label in Tagging.NEEDS_FACE) return true
        }
        return label == "Holi" && colorful == false
    }
}

/** Tag selection, the same rules as the desktop's ai.rs (see there for how they were measured). */
object Tagging {
    val SCREEN = setOf(
        "screenshot", "phone screenshot", "desktop screenshot", "code editor", "terminal window",
        "source code", "web page", "app interface", "login screen", "error message", "chat messages",
        "social media post", "email", "spreadsheet",
    )
    private class Gate(val labels: Set<String>, val concept: List<String>, val gap: Float)
    private val GATES = listOf(
        Gate(
            setOf(
                "breakfast", "pizza", "burger", "sandwich", "pasta", "noodles", "ramen", "rice", "biryani",
                "curry", "roti", "dosa", "samosa", "sushi", "salad", "soup", "steak", "chicken dish",
                "fish dish", "seafood", "eggs", "bread", "cheese", "french fries", "tacos", "dumplings",
                "dessert", "cake", "cupcake", "cookies", "chocolate", "pastry", "street food", "buffet",
                "snacks",
            ),
            listOf("food", "meal"), 0.04f,
        ),
        Gate(
            setOf(
                "Diwali", "Holi", "Eid", "Christmas", "Halloween", "New Year celebration", "engagement",
                "baby shower", "religious ceremony", "prayer",
            ),
            listOf("festival", "party", "wedding", "ceremony"), 0.03f,
        ),
        Gate(setOf("saree", "lehenga", "kurta", "hijab", "turban"), listOf("traditional clothing"), 0.04f),
        Gate(setOf("Diwali"), listOf("candles", "fireworks", "lanterns", "fairy lights", "decorations"), 0.03f),
        Gate(setOf("Christmas"), listOf("Christmas tree", "decorations", "fairy lights", "gift box"), 0.03f),
        Gate(setOf("engagement"), listOf("ring", "bouquet", "flowers", "decorations"), 0.03f),
        Gate(setOf("birthday party"), listOf("birthday cake", "cake", "balloons", "candles", "decorations"), 0.03f),
    )
    val MANY_PEOPLE = setOf(
        "couple", "group of people", "group photo", "crowd", "friends", "family", "people hugging",
        "laughing people", "people standing in a line", "people sitting", "people walking",
        "people dancing", "people eating together",
    )
    val ONE_FACE = setOf("passport photo", "close-up of a face", "portrait")
    val NEEDS_FACE = setOf("smiling person", "laughing people", "passport photo", "close-up of a face")

    /** Labels ranked by cos − ½·mean; up to six within 0.02 of the best that are also within
     *  0.03 of the strongest raw match and at least 0.07, then their broader parents. */
    fun select(scores: List<Score>, evidence: Evidence, vocab: Vocab): List<Pair<String, Float>> {
        val window = 0.02f
        if (scores.isEmpty()) return emptyList()
        val top = scores.maxOf { it.cos }
        val bestScreen = scores.filter { it.label in SCREEN }.maxOfOrNull { it.cos } ?: -1f
        val bestOther = scores.filter { it.label !in SCREEN }.maxOfOrNull { it.cos } ?: -1f
        val screenOk = bestScreen >= bestOther - 0.004f
        val byLabel = scores.associateBy { it.label }
        fun gated(s: Score) = GATES.any { g ->
            s.label in g.labels && (g.concept.mapNotNull { byLabel[it]?.cos }.maxOrNull() ?: -1f) < top - g.gap
        }
        val ranked = scores
            .filter { screenOk || it.label !in SCREEN }
            .filter { !gated(it) && !evidence.vetoes(it.label) }
            .map { Triple(it.label, it.cos - 0.5f * it.mean, it.cos) }
            .sortedByDescending { it.second }
        val best = ranked.firstOrNull()?.second ?: return emptyList()
        val floor = max(top - 0.03f, 0.07f)
        val out = ranked.take(6)
            .filter { it.second >= best - window && it.third >= floor }
            .map { it.first to ((1f - (best - it.second) / (2f * window)).coerceIn(0.5f, 1f)) }
            .toMutableList()
        val implied = mutableListOf<Pair<String, Float>>()
        for ((label, conf) in out) {
            for ((parent, kids) in vocab.parents) {
                if (label in kids && out.none { it.first == parent } && implied.none { it.first == parent }) {
                    implied += parent to conf
                }
            }
        }
        return out + implied
    }

    fun dot(a: FloatArray, b: FloatArray): Float {
        var s = 0f
        for (i in a.indices) s += a[i] * b[i]
        return s
    }

    fun unit(v: FloatArray): FloatArray {
        var n = 0f
        for (x in v) n += x * x
        n = max(sqrt(n), 1e-9f)
        return FloatArray(v.size) { v[it] / n }
    }

    /** The desktop's int8 embedding storage (fingerprint::compact): scaled by the largest value. */
    fun compact(v: FloatArray): ByteArray {
        var scale = 0f
        for (x in v) scale = max(scale, kotlin.math.abs(x))
        scale = max(scale, 1e-9f)
        return ByteArray(v.size) { (v[it] / scale * 127f).let { x -> Math.round(x).coerceIn(-127, 127) }.toByte() }
    }

    fun unitOf(e: ByteArray): FloatArray = unit(FloatArray(e.size) { e[it].toFloat() })

    fun cosine(a: ByteArray, b: ByteArray): Float {
        if (a.size != b.size || a.isEmpty()) return -1f
        var ab = 0f; var aa = 0f; var bb = 0f
        for (i in a.indices) {
            val x = a[i].toFloat(); val y = b[i].toFloat()
            ab += x * y; aa += x * x; bb += y * y
        }
        return ab / max(sqrt(aa * bb), 1e-9f)
    }
}

/** Named colours measured from pixels (the desktop's fingerprint::color_names). */
object Colors {
    private val NAMES = arrayOf(
        "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink", "brown", "beige",
        "black", "white", "gray",
    )

    /** `p` is the picture resized to 96×96. */
    fun names(p: Pixels): List<Pair<String, Float>> {
        val count = IntArray(13)
        for (c in p.argb) {
            val r = ((c shr 16) and 0xff) / 255f
            val g = ((c shr 8) and 0xff) / 255f
            val b = (c and 0xff) / 255f
            val hi = maxOf(r, g, b)
            val lo = minOf(r, g, b)
            val v = hi
            val s = if (hi > 0f) (hi - lo) / hi else 0f
            val h = when {
                hi == lo -> 0f
                hi == r -> 60f * (((g - b) / (hi - lo)).mod(6f))
                hi == g -> 60f * ((b - r) / (hi - lo) + 2f)
                else -> 60f * ((r - g) / (hi - lo) + 4f)
            }
            val i = when {
                v < 0.2f || (v < 0.3f && s < 0.5f) -> 10
                s < 0.14f || (s < 0.22f && v < 0.5f) -> if (v > 0.86f) 11 else 12
                h >= 12f && h < 45f && (s < 0.55f || v < 0.6f) -> if (v < 0.62f) 8 else 9
                h >= 45f && h < 65f && v < 0.5f -> 8
                !(h >= 12f && h < 345f) -> if (s < 0.5f && v > 0.75f) 7 else 0
                h < 40f -> 1
                h < 68f -> 2
                h < 165f -> 3
                h < 195f -> 4
                h < 255f -> 5
                h < 290f -> 6
                else -> 7
            }
            count[i]++
        }
        val total = p.argb.size.toFloat()
        val out = NAMES.indices.map { NAMES[it] to count[it] / total }
            .filter { (n, share) ->
                share >= when (n) {
                    "brown", "beige" -> 0.08f
                    "black", "white", "gray" -> 0.12f
                    else -> 0.03f
                }
            }
            .sortedByDescending { it.second }
            .toMutableList()
        val vivid = count.take(8).sum() / total
        if (vivid < 0.02f) {
            out += "black and white" to (1f - vivid)
        } else if (out.count { it.first in NAMES.take(8) && it.second >= 0.05f } >= 3) {
            out += "colorful" to vivid
        }
        return out
    }

    fun vivid(colors: List<Pair<String, Float>>): Int = colors.count { (n, c) ->
        c >= 0.05f && n !in setOf("black", "white", "gray", "brown", "beige", "black and white", "colorful")
    }
}
