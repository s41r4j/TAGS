package app.tags

import app.tags.edit.Crop
import app.tags.edit.Enhance
import app.tags.edit.Recipe
import app.tags.edit.clampCrop
import app.tags.edit.colourPlan
import app.tags.edit.develop
import app.tags.edit.effective
import app.tags.edit.fitAspect
import app.tags.edit.outputSize
import app.tags.edit.turn
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs
import kotlin.math.max

/** The photo editor's arithmetic against the desktop's own (editor_reference.json, written by
 *  running ui/editor.js with scripts/android_editor_reference.js), so an edit looks the same
 *  on the phone as on a computer. */
class EditorTest {
    private val ref = JSONObject(File("src/test/resources/editor_reference.json").readText())

    private fun recipe(o: JSONObject): Recipe {
        val a = o.getJSONObject("adj")
        return Recipe(adj = a.keys().asSequence().associateWith { a.getInt(it) }, filter = o.getString("filter"))
    }

    private fun picture(): IntArray {
        val p = ref.getJSONArray("picture")
        return IntArray(p.length() / 4) { i ->
            (p.getInt(i * 4 + 3) shl 24) or (p.getInt(i * 4) shl 16) or (p.getInt(i * 4 + 1) shl 8) or p.getInt(i * 4 + 2)
        }
    }

    @Test
    fun colourTablesMatchTheDesktop() {
        val cases = ref.getJSONArray("cases")
        for (i in 0 until cases.length()) {
            val c = cases.getJSONObject(i)
            val plan = colourPlan(effective(recipe(c)))
            val luts = c.getJSONArray("luts")
            for (ch in 0..2) {
                val want = luts.getJSONArray(ch)
                for (k in 0 until 256) {
                    // Rounding a value that lands on .5 may go either way.
                    assertTrue("${c.getString("name")}: channel $ch, $k", abs(plan.luts[ch][k] - want.getInt(k)) <= 1)
                }
            }
            val m = c.getJSONArray("matrix")
            for (k in 0 until 9) assertEquals(c.getString("name"), m.getDouble(k), plan.m[k].toDouble(), 1e-5)
        }
    }

    @Test
    fun developedPixelsMatchTheDesktop() {
        val w = ref.getInt("width"); val h = ref.getInt("height")
        val cases = ref.getJSONArray("cases")
        var checked = 0
        for (i in 0 until cases.length()) {
            val c = cases.getJSONObject(i)
            val d = picture()
            develop(d, w, h, recipe(c), c.getDouble("px").toFloat())
            val want = c.getJSONArray("pixels")
            if (c.getBoolean("grain")) {
                // Grain is random noise (the two use different number generators): compare the
                // average brightness only.
                var a = 0.0; var b = 0.0
                for (k in d.indices) {
                    a += ((d[k] shr 16) and 255) + ((d[k] shr 8) and 255) + (d[k] and 255)
                    b += want.getInt(k * 4) + want.getInt(k * 4 + 1) + want.getInt(k * 4 + 2)
                }
                assertEquals(c.getString("name"), b / d.size / 3, a / d.size / 3, 1.5)
                continue
            }
            var worst = 0
            for (k in d.indices) {
                worst = max(worst, abs(((d[k] shr 16) and 255) - want.getInt(k * 4)))
                worst = max(worst, abs(((d[k] shr 8) and 255) - want.getInt(k * 4 + 1)))
                worst = max(worst, abs((d[k] and 255) - want.getInt(k * 4 + 2)))
            }
            // Within 2 of 255: rounding differs by one step here and there, and blurs add up.
            assertTrue("${c.getString("name")}: off by $worst", worst <= 2)
            checked++
        }
        assertTrue(checked >= 15)
    }

    @Test
    fun geometryAsOnTheDesktop() {
        // A quarter turn swaps the output's sides and keeps the crop on the same part.
        val r = Recipe(crop = Crop(0.1f, 0.2f, 0.5f, 0.4f))
        val t = turn(r, 1)
        assertEquals(1, t.rot)
        assertEquals(1 - 0.2f - 0.4f, t.crop.x, 1e-6f); assertEquals(0.1f, t.crop.y, 1e-6f)
        assertEquals(0.4f, t.crop.w, 1e-6f); assertEquals(0.5f, t.crop.h, 1e-6f)
        val back = turn(t, -1).crop
        assertEquals(r.crop.x, back.x, 1e-6f); assertEquals(r.crop.y, back.y, 1e-6f)
        assertEquals(r.crop.w, back.w, 1e-6f); assertEquals(r.crop.h, back.h, 1e-6f)
        assertEquals(400 to 300, outputSize(Recipe(rot = 1), 300, 400))
        // A square inside a 4:3 picture is as tall as the picture, centred.
        val sq = fitAspect(Recipe(), 400, 300, 1f)
        assertEquals(0.75f, sq.w, 1e-4f); assertEquals(1f, sq.h, 1e-4f); assertEquals(0.125f, sq.x, 1e-4f)
        // Crops stay inside the picture.
        assertEquals(Crop(0.5f, 0f, 0.5f, 1f), clampCrop(Crop(0.9f, -0.2f, 0.5f, 1.4f)))
    }

    @Test
    fun enhancePlanIsBounded() {
        // As src/tools.rs plans it, with the phone's smaller working size.
        val small = Enhance.plan(640, 480, 2)
        assertEquals(1280, small.fw); assertEquals(2, small.k); assertEquals(640, small.ww)
        val big = Enhance.plan(4000, 3000, 1)
        assertTrue(big.ww.toDouble() * big.wh <= Enhance.WORK_PIXELS * 1.01)
        assertEquals(4000, big.fw); assertEquals(4, big.k)
        assertTrue(Enhance.fits(2000, 2000, 2)); assertTrue(!Enhance.fits(2000, 2000, 4))
    }
}
