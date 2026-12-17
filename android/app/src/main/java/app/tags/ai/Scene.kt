package app.tags.ai

import android.content.Context
import org.json.JSONObject
import kotlin.math.abs

/** Scene tags worked out from the stored image embedding and what else is known (the
 *  desktop's scene.rs): indoors / outdoors, the photo's subject, graphic, orientation, how
 *  many people, time of day, and people details. */
class Scene(private val vectors: Map<String, FloatArray>, private val vocab: Vocab) {
    companion object {
        const val UNSURE = 0.005f
        val NOT_PHOTO = setOf(
            "screenshot", "document", "text", "chart", "artwork", "logo", "icon", "illustration", "cartoon",
            "anime", "3D render", "digital art", "wallpaper", "meme", "comic", "drawing", "sketch",
            "infographic", "QR code", "barcode", "web page", "app interface", "presentation slide",
        )
        val CLOSE_UP = setOf("selfie", "mirror selfie", "close-up of a face", "passport photo", "portrait")
        val NEEDS: Map<String, List<String>> = mapOf(
            "person eating" to listOf("food", "meal", "breakfast", "pizza", "burger", "sandwich", "noodles", "ice cream", "snacks", "street food", "buffet", "people eating together", "restaurant"),
            "person drinking" to listOf("coffee", "tea", "juice", "beer", "wine", "cocktail", "soft drink", "cup", "mug", "glass", "wine glass", "bottle", "water bottle", "bar", "cafe"),
            "person on a boat" to listOf("boat", "ship", "sailboat", "kayak"),
            "person in the water" to listOf("ocean", "sea waves", "lake", "river", "pond", "swimming pool", "person swimming", "surfing", "beach", "waterfall"),
            "person riding a horse" to listOf("horse"),
            "person with a dog" to listOf("dog", "puppy", "pet"),
            "person holding a baby" to listOf("baby", "child"),
            "person playing football" to listOf("football match", "ball", "sports event", "stadium", "grass field"),
            "person playing basketball" to listOf("basketball game", "ball"),
            "person playing drums" to listOf("drums", "concert", "stage"),
            "performer on stage" to listOf("stage", "concert", "microphone", "theater"),
            "audience" to listOf("concert", "stage", "crowd", "conference", "sports event", "stadium", "theater"),
            "musician" to listOf("guitar", "piano", "drums", "violin", "microphone", "concert", "person playing guitar", "person singing"),
            "athlete" to listOf("sports event", "marathon", "football match", "basketball game", "tennis", "stadium", "sportswear", "person running", "gym workout"),
            "sports jersey" to listOf("sportswear", "uniform", "sports event", "football match", "basketball game"),
            "chef" to listOf("kitchen", "person cooking", "food", "restaurant"),
            "apron" to listOf("kitchen", "person cooking", "food", "restaurant"),
            "police officer" to listOf("uniform"),
            "soldier" to listOf("uniform"),
            "construction worker" to listOf("construction site", "helmet", "factory"),
            "hard hat" to listOf("construction site", "helmet", "factory"),
            "cowboy hat" to listOf("hat"),
            "graduation gown" to listOf("graduation", "ceremony"),
            "person climbing" to listOf("mountains", "hills", "cave", "person hiking", "hiking", "canyon"),
            "silhouette of a person" to listOf("silhouette", "sunset", "sunrise", "golden hour"),
        )

        fun load(context: Context, vocab: Vocab): Scene {
            val j = JSONObject(context.assets.open("scene.json").use { it.readBytes().decodeToString() })
            val v = j.getJSONObject("vectors")
            val map = v.keys().asSequence().associateWith { k ->
                val a = v.getJSONArray(k)
                FloatArray(a.length()) { a.getDouble(it).toFloat() }
            }
            return Scene(map, vocab)
        }
    }

    data class Facts(
        val photo: Boolean? = null,
        val io: String? = null,
        val subject: String? = null,
        val shape: String? = null,
        val people: String? = null,
        val time: String? = null,
    )

    fun decide(embedding: ByteArray?, w: Int, h: Int, faces: Int, tags: Collection<String>, hour: Int?): Facts {
        var photo: Boolean? = null
        var io: String? = null
        var subject: String? = null
        var shape: String? = null
        if (w > 0 && h > 0) {
            val r = w.toDouble() / h
            shape = when {
                r >= 2.0 || r <= 0.5 -> "panoramic"
                r > 1.05 -> "horizontal"
                r < 1.0 / 1.05 -> "vertical"
                else -> "square"
            }
        }
        val saidNotPhoto = tags.any { it in NOT_PHOTO }
        if (embedding != null && embedding.isNotEmpty()) {
            val e = Tagging.unitOf(embedding)
            fun s(k: String) = vectors[k]?.takeIf { it.size == e.size }?.let { Tagging.dot(e, it) }
            val p = s("photo"); val g = s("graphic")
            if (p != null && g != null) {
                val isPhoto = p > g && !saidNotPhoto
                photo = isPhoto
                if (isPhoto) {
                    val i = s("indoors"); val o = s("outdoors")
                    if (i != null && o != null && abs(i - o) >= UNSURE && "passport photo" !in tags) {
                        io = if (i > o) "indoors" else "outdoors"
                    }
                    subject = if (faces > 0) "people photo" else listOf(
                        "people" to "people photo", "place" to "place photo",
                        "object" to "object photo", "animal" to "animal photo",
                    ).mapNotNull { (k, t) -> s(k)?.let { it to t } }.maxByOrNull { it.first }?.second
                }
            }
        } else if (saidNotPhoto) {
            photo = false
        }
        var people: String? = null
        var time: String? = null
        if (photo != false) {
            people = when (faces) { 0 -> null; 1 -> "1 person"; 2 -> "2 people"; else -> "3+ people" }
            time = hour?.let {
                when (it) { in 5..11 -> "morning"; in 12..16 -> "afternoon"; in 17..20 -> "evening"; else -> "night time" }
            }
        }
        return Facts(photo, io, subject, shape, people, time)
    }

    /** People details: at most two, ranked like the main tags, with what they need in view. */
    fun details(e: FloatArray, tags: Collection<String>): List<Pair<String, Float>> {
        if (tags.any { it in CLOSE_UP }) return emptyList()
        val n = vocab.labels.size
        val main = HashMap<String, Float>(n)
        for (i in 0 until n) main[vocab.labels[i]] = Tagging.dot(e, vocab.vectors[i])
        val top = main.values.maxOrNull() ?: return emptyList()
        fun seen(name: String): Boolean = NEEDS[name]?.let { need -> need.any { (main[it] ?: -9f) >= top - 0.025f } } ?: true
        val ranked = vocab.details.indices.map { k ->
            val c = Tagging.dot(e, vocab.vectors[n + k])
            Triple(vocab.details[k], c - 0.5f * vocab.means[n + k], c)
        }.sortedByDescending { it.second }
        val best = ranked.firstOrNull()?.second ?: return emptyList()
        return ranked.take(2)
            .filter { (name, r, c) -> r >= best - 0.01f && c >= top - 0.02f && seen(name) }
            .map { (name, r, _) -> name to (1f - (best - r) / 0.02f).coerceIn(0.5f, 1f) }
    }
}
