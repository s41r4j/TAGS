package app.tags.index

/** Shared by all index workers under Indexer's mutex. Times use elapsed realtime. */
internal class IndexPace {
    private var resumeAt = 0L
    private var sampleAt = 0L

    // Aim for one part work to four parts rest even on phones without thermal reporting.
    fun restMs(workMs: Long): Long = (4 * workMs).coerceAtLeast(100L)

    fun cooling(now: Long, throttled: Boolean, forecast: () -> Float): Boolean {
        if (now < resumeAt) return true
        // Android recommends at least 10 seconds between headroom queries. NaN means unavailable.
        val warm = if (now >= sampleAt) {
            sampleAt = now + 10_000
            forecast() >= 0.65f
        } else false
        if (throttled || warm) {
            resumeAt = now + 300_000
            return true
        }
        return false
    }
}
