package app.tags

import app.tags.ai.FaceScores
import app.tags.ai.Ocr
import app.tags.ai.Tagging
import app.tags.ai.VideoSamples
import kotlin.random.Random
import org.junit.Assert.*
import org.junit.Test

class IndexEfficiencyTest {
    @Test fun percentagesDoNotJoinWords() {
        assertEquals("50% OFF", Ocr.spaced("50%OFF"))
        assertEquals("https://x/3%AB", Ocr.spaced("https://x/3%AB"))
        assertEquals("30%", Ocr.spaced("30%"))
    }

    @Test fun exactFaceScoresMatchTheOriginal() {
        val rng = Random(31)
        repeat(1000) {
            val a = rng.nextBytes(128)
            val b = rng.nextBytes(128)
            assertEquals(Tagging.cosine(a, b), FaceScores.similarity(a, b, FaceScores.norm(a), FaceScores.norm(b)), 0f)
        }
    }

    @Test fun videoSamplingTracksChangesAndFallsBack() {
        val shots = listOf(0, 0, 0xffffff, 0xffffff, 0xffffff, 0, 0)
        val probes = shots.mapIndexed { i, rgb -> 1000L + i * 2000L to intArrayOf(rgb) }
        assertEquals(listOf(2000L, 7000L, 12000L), VideoSamples.select(14000, probes))
        assertEquals(listOf(1500L, 5000L, 8500L), VideoSamples.select(10000, emptyList()))
        assertEquals(listOf(500L), VideoSamples.select(1000, emptyList()))
    }
}
