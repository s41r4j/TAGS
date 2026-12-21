package app.tags

import app.tags.index.IndexPace
import org.junit.Assert.*
import org.junit.Test

class IndexPaceTest {
    private val pace = IndexPace()

    @Test fun largeLibraryRestsEvenWithoutSensors() {
        var active = 0L
        var elapsed = 0L
        repeat(6_000) { i ->
            assertFalse(pace.cooling(elapsed, false) { Float.NaN })
            val work = if (i % 10 == 0) 800L else 80L
            active += work
            elapsed += work + pace.restMs(work)
        }
        assertEquals(active * 5, elapsed)
        assertEquals(100L, pace.restMs(0))
    }

    @Test fun warningBetweenForecastsStopsWorkAndRequiresCoolRecheck() {
        assertFalse(pace.cooling(0, false) { 0.2f })
        assertTrue(pace.cooling(1, true) { error("too soon") })
        assertTrue(pace.cooling(300_000, false) { error("still resting") })
        assertTrue(pace.cooling(300_001, true) { 0.2f })
        assertFalse(pace.cooling(600_001, false) { 0.2f })
    }

    @Test fun forecastStopsBeforeThrottling() {
        assertFalse(pace.cooling(0, false) { 0.64f })
        assertFalse(pace.cooling(9_999, false) { error("too soon") })
        assertTrue(pace.cooling(10_000, false) { 0.65f })
        assertFalse(pace.cooling(310_000, false) { Float.NaN })
    }
}
