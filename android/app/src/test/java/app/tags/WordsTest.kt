package app.tags

import app.tags.ai.Meaning
import app.tags.ai.Words
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.io.RandomAccessFile
import java.nio.channels.FileChannel

/** The app's tokenizer against the reference library (tokens.json, written with the
 *  tokenizer by scripts/android_assets.py; skipped when they haven't been built). */
class WordsTest {
    private val bin = File("src/full/assets/meaning/tokenizer.bin")
    private val cases = File("src/test/resources/tokens.json")

    private fun words(): Words {
        val ch = RandomAccessFile(bin, "r").channel
        return Words(ch.map(FileChannel.MapMode.READ_ONLY, 0, ch.size()))
    }

    @Test
    fun sameTokensAsTheReference() {
        assumeTrue("tokenizer not built", bin.isFile && cases.isFile)
        val w = words()
        val all = JSONArray(cases.readText())
        var wrong = 0
        val first = StringBuilder()
        for (i in 0 until all.length()) {
            val o = all.getJSONObject(i)
            val text = o.getString("text")
            val want = o.getJSONArray("ids").let { a -> List(a.length()) { a.getInt(it) } }
            val got = w.encode(text)
            if (got != want) {
                if (wrong < 5) first.append("\n  ").append(text.take(40)).append(": ").append(got.take(12)).append(" vs ").append(want.take(12))
                wrong++
            }
        }
        assertEquals("${all.length()} texts, $wrong differ:$first", 0, wrong)
    }

    @Test
    fun modelInputIs64WithEndMarker() {
        assumeTrue("tokenizer not built", bin.isFile)
        val w = words()
        val ids = w.ids("a photo of dog")
        assertEquals(64, ids.size)
        val n = w.encode("a photo of dog").size
        assertEquals(w.encode("a photo of dog"), ids.take(n))
        assertEquals(w.pad, ids[n])
        assertEquals(w.eos, ids[63])
        val long = w.ids("word ".repeat(200))
        assertEquals(w.eos, long[63])
    }

    @Test
    fun phrasing() {
        assertEquals("a photo of dog", Meaning.phrase(" Dog "))
        assertEquals("dog on a beach", Meaning.phrase("Dog on a beach"))
    }
}
