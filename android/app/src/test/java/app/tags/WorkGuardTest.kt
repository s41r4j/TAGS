package app.tags

import app.tags.ai.Ocr
import app.tags.index.WorkGuard
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class WorkGuardTest {
    @get:Rule val dir = TemporaryFolder()

    @Test fun skipsAnItemOnlyAfterItEndsTheAppTwice() {
        fun restart() = WorkGuard(dir.root)
        assertNull(restart().culprit())
        restart().begin("tag", 7)
        assertNull(restart().culprit())
        restart().begin("tag", 7)
        assertEquals("tag" to 7L, restart().culprit())
        assertNull(restart().culprit())
        // Finished work leaves nothing behind.
        restart().run { begin("read", 8); end() }
        assertNull(restart().culprit())
    }

    @Test fun wideLinesAreReadInSmallerBatches() {
        val widths = List(10) { 100 } + List(9) { 3200 }
        val out = Ocr.batches(widths.indices.toList()) { widths[it] }
        assertEquals(widths.indices.toList(), out.flatten())
        assertEquals(listOf(8, 2, 2, 2, 2, 2, 1), out.map { it.size })
        assertTrue(out.all { b -> b.size * b.maxOf { widths[it] } <= Ocr.BATCH_WIDTH })
    }
}
