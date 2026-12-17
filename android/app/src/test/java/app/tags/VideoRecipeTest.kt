package app.tags

import app.tags.edit.Recipe
import app.tags.edit.VClip
import app.tags.edit.VRecipe
import app.tags.edit.colourPlan
import app.tags.edit.effective
import app.tags.edit.frameSize
import app.tags.edit.lutCube
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The video recipe against the desktop's (src/video_edit.rs): same sizes, same JSON, and a
 *  colour LUT that is the photo editor's colour plan. */
class VideoRecipeTest {
    @Test
    fun sizesMatchTheDesktop() {
        // The same cases as video_edit.rs sizes_lengths_and_tempo.
        assertEquals(1920 to 1080, frameSize(VRecipe(), 1920, 1080))
        assertEquals(1080 to 1920, frameSize(VRecipe(aspect = "9:16"), 1920, 1080))
        assertEquals(720 to 720, frameSize(VRecipe(aspect = "1:1", size = 720), 3840, 2160))
        assertEquals(720 to 1280, frameSize(VRecipe(rotate = 1), 1280, 720))
        // 9:16 at the first clip's short side (360), not the 480 asked for.
        assertEquals(360 to 640, frameSize(VRecipe(aspect = "9:16", size = 480), 640, 360))
    }

    @Test
    fun lengthsSplitsAndJson() {
        val r = VRecipe(clips = listOf(VClip("a", "video", 0.0, 4.0), VClip("b", "video", 2.0, 6.0, speed = 2.0), VClip("c", "image", 0.0, 3.0)))
        assertEquals(9.0, r.length, 1e-9)
        assertEquals(listOf(0.0, 4.0, 6.0), r.starts())
        assertEquals(1 to 1.0, r.at(5.0))
        val back = VRecipe.fromJson(r.copy(filter = "warm", adj = mapOf("exposure" to 20), aspect = "4:5", mute = true).toJson())
        assertEquals(r.copy(filter = "warm", adj = mapOf("exposure" to 20), aspect = "4:5", mute = true), back)
        // A desktop recipe (clips by hash) reads too.
        val desk = VRecipe.fromJson("""{"v":1,"clips":[{"hash":"ab12","kind":"video","in":0.5,"out":3.5,"speed":1.5,"volume":0.8}],"aspect":"9:16","fit":"fit","filter":"vintage","adj":{"exposure":10},"transition":"crossfade","fade":0.5,"cover":1.0,"size":480}""")
        assertEquals(VClip("ab12", "video", 0.5, 3.5, 1.5, 0.8), desk.clips[0])
        assertEquals("fit", desk.fit)
        assertEquals(480, desk.size)
    }

    @Test
    fun editedNames() {
        assertEquals("clip", app.tags.edit.VideoExport.editedStem("clip.mp4"))
        assertEquals("clip", app.tags.edit.VideoExport.editedStem("clip (edited).mp4"))
        assertEquals("clip", app.tags.edit.VideoExport.editedStem("clip (edited) (1).mp4"))
        assertEquals("clip (2)", app.tags.edit.VideoExport.editedStem("clip (2).mov"))
        assertEquals("Video", app.tags.edit.VideoExport.editedStem(".mp4"))
    }

    @Test
    fun lutIsThePhotoEditorsColour() {
        assertNull(lutCube(VRecipe()))
        for (f in listOf("warm", "mono", "vintage", "noir")) {
            val r = VRecipe(filter = f, adj = mapOf("contrast" to 30, "warmth" to -20))
            val lut = lutCube(r)!!
            val plan = colourPlan(effective(Recipe(adj = r.adj, filter = f)))
            // Lattice points 0 and 32 sit on 0 and 255 exactly: the LUT there is the plan itself.
            for (ri in listOf(0, 32)) for (gi in listOf(0, 32)) for (bi in listOf(0, 32)) {
                val x = plan.luts[0][ri * 255 / 32].toFloat(); val y = plan.luts[1][gi * 255 / 32].toFloat(); val z = plan.luts[2][bi * 255 / 32].toFloat()
                val m = plan.m
                val want = listOf(m[0] * x + m[1] * y + m[2] * z, m[3] * x + m[4] * y + m[5] * z, m[6] * x + m[7] * y + m[8] * z).map { (it.coerceIn(0f, 255f) + 0.5f).toInt() }
                val v = lut[ri][gi][bi]
                assertEquals("$f $ri $gi $bi", want, listOf((v shr 16) and 255, (v shr 8) and 255, v and 255))
            }
        }
    }
}
