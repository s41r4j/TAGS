package app.tags

import app.tags.ai.Colors
import app.tags.ai.Evidence
import app.tags.ai.Ocr
import app.tags.ai.Pixels
import app.tags.ai.Score
import app.tags.ai.Tagging
import app.tags.ai.Vocab
import app.tags.data.Query
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.cos
import kotlin.math.sin

/** The same cases as the desktop's tests (src/ai.rs, src/ocr.rs, src/db.rs), so both
 *  versions of Tags decide alike. */
class LogicTest {
    private val vocab = Vocab(
        labels = emptyList(), details = emptyList(),
        parents = listOf(
            "screenshot" to setOf("web page", "code editor"),
            "food" to setOf("dosa"),
            "people" to setOf("couple", "people hugging"),
        ),
        vectors = arrayOf(FloatArray(1)), means = FloatArray(0),
    )

    private fun s(l: String, c: Float, m: Float) = Score(l, c, m)
    private fun names(x: List<Pair<String, Float>>) = x.map { it.first }

    @Test
    fun prefersSpecificLabelsAndAddsParents() {
        val t = Tagging.select(listOf(s("person", 0.120f, 0.078f), s("gift box", 0.112f, 0.020f), s("Christmas tree", 0.110f, 0.025f), s("sky", 0.060f, 0.062f)), Evidence(), vocab)
        assertEquals(listOf("gift box", "Christmas tree"), names(t).take(2))
        assertTrue("sky" !in names(t))
        assertEquals(1f, t[0].second)
    }

    @Test
    fun screenLabelsNeedAScreen() {
        val portrait = Tagging.select(listOf(s("smiling person", 0.124f, 0.050f), s("code editor", 0.101f, 0.010f)), Evidence(), vocab)
        assertTrue("code editor" !in names(portrait))
        val shot = Tagging.select(listOf(s("web page", 0.151f, 0.012f), s("smiling person", 0.090f, 0.050f)), Evidence(), vocab)
        assertEquals("web page", shot[0].first)
        assertTrue("screenshot" in names(shot))
    }

    @Test
    fun specificDishesNeedAFoodPicture() {
        val selfie = Tagging.select(listOf(s("selfie", 0.117f, 0.064f), s("dosa", 0.102f, 0.040f), s("food", 0.045f, 0.050f)), Evidence(), vocab)
        assertTrue("dosa" !in names(selfie) && "food" !in names(selfie))
        val plate = Tagging.select(listOf(s("dosa", 0.15f, 0.040f), s("food", 0.14f, 0.050f)), Evidence(), vocab)
        assertEquals("dosa", plate[0].first)
    }

    @Test
    fun otherSourcesOverruleTheImageModel() {
        val scores = listOf(s("couple", 0.12f, 0.02f), s("people hugging", 0.118f, 0.02f), s("selfie", 0.115f, 0.03f))
        val one = names(Tagging.select(scores, Evidence(faces = 1), vocab))
        assertTrue("couple" !in one && "people hugging" !in one && "selfie" in one)
        assertTrue("couple" in names(Tagging.select(scores, Evidence(faces = 2), vocab)))
        val holi = listOf(s("Holi", 0.12f, 0.02f), s("festival", 0.118f, 0.02f))
        assertTrue("Holi" !in names(Tagging.select(holi, Evidence(colorful = false), vocab)))
        assertTrue("Holi" in names(Tagging.select(holi, Evidence(colorful = true), vocab)))
    }

    @Test
    fun rejectsWeakMatches() {
        assertTrue(Tagging.select(listOf(s("beach", 0.05f, 0f), s("ocean", 0.045f, 0f)), Evidence(), vocab).isEmpty())
    }

    @Test
    fun compactEmbeddingsKeepDirection() {
        val a = Tagging.compact(floatArrayOf(1f, 2f, 3f))
        val b = Tagging.compact(floatArrayOf(2f, 4f, 6f))
        assertTrue(Tagging.cosine(a, b) > 0.99f)
    }

    @Test
    fun readingOrderIsLinesThenLeftToRight() {
        fun q(x: Float, y: Float) = Ocr.Companion.Quad(arrayOf(floatArrayOf(x, y), floatArrayOf(x + 10, y), floatArrayOf(x + 10, y + 10), floatArrayOf(x, y + 10)))
        val v = (0 until 40).map { q(((it * 37) % 50).toFloat(), it * 4f) } + q(1f, 0.5f)
        assertEquals(41, Ocr.readingOrder(v).size)
        val w = Ocr.readingOrder(listOf(q(30f, 0f), q(0f, 2f), q(15f, 40f), q(2f, 41f)))
        assertEquals(listOf(0f, 30f, 2f, 15f), w.map { it.p[0][0] })
    }

    @Test
    fun findsATiltedBoxAndReadsUpright() {
        val w = 80; val h = 60
        val p = FloatArray(w * h)
        val a = Math.toRadians(10.0)
        for (y in 0 until h) for (x in 0 until w) {
            val dx = x - 40.0; val dy = y - 30.0
            val u = dx * cos(a) + dy * sin(a); val v = -dx * sin(a) + dy * cos(a)
            if (kotlin.math.abs(u) <= 20 && kotlin.math.abs(v) <= 5) p[y * w + x] = 0.9f
        }
        val b = Ocr.boxes(p, w, h)
        assertEquals(1, b.size)
        val (tl, tr, br, bl) = b[0].p
        assertTrue(tr[0] > tl[0] && tr[1] > tl[1] && br[1] > tr[1] && bl[0] < br[0])
        val width = kotlin.math.sqrt((tr[0] - tl[0]) * (tr[0] - tl[0]) + (tr[1] - tl[1]) * (tr[1] - tl[1]))
        assertTrue("$width", width in 48f..60f)
    }

    @Test
    fun ctcMergesRepeatsAndDropsBlanks() {
        val rows = listOf(
            floatArrayOf(0.1f, 0.9f, 0f, 0f), floatArrayOf(0.1f, 0.9f, 0f, 0f), floatArrayOf(0.9f, 0.1f, 0f, 0f),
            floatArrayOf(0.1f, 0.9f, 0f, 0f), floatArrayOf(0f, 0f, 0.2f, 0.8f), floatArrayOf(0f, 0f, 0.8f, 0.2f),
        )
        val flat = rows.flatMap { it.toList() }.toFloatArray()
        val (t, conf) = Ocr.ctc(flat, 0, 6, 4, listOf("a", "b"))
        assertEquals("aa b", t)
        assertTrue(conf > 0.8f)
    }

    @Test
    fun searchUnderstandsPluralsAndSynonyms() {
        assertEquals("(beaches* OR beach* OR beache*)", Query.match("Beaches", enhanced = true))
        assertEquals("beaches* OR beach* OR beache*", Query.match("Beaches", enhanced = false))
        assertEquals("(outside* OR outdoors*) dog*", Query.match("outside dog", enhanced = true))
        assertEquals("wed*", Query.match("wed", enhanced = true))
        assertEquals("", Query.match("  !! ", enhanced = true))
        assertEquals("glass* receipt*", Query.match("glass receipt", enhanced = true))
    }

    @Test
    fun smallVividAreasAreNamed() {
        // 96×96: mostly white with a red block of 5%.
        val px = IntArray(96 * 96) { 0xFFFFFFFF.toInt() }
        for (i in 0 until 470) px[i] = 0xFFE01010.toInt()
        val names = Colors.names(Pixels(96, 96, px)).map { it.first }
        assertTrue(names.toString(), "red" in names && "white" in names)
        val gray = IntArray(96 * 96) { 0xFF808080.toInt() }
        assertTrue("black and white" in Colors.names(Pixels(96, 96, gray)).map { it.first })
    }
}
