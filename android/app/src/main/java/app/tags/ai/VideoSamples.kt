package app.tags.ai

import kotlin.math.abs

internal object VideoSamples {
    fun select(duration: Long, samples: List<Pair<Long, IntArray>>): List<Long> {
        if (duration <= 3000) return listOf(duration / 2)
        val even = listOf(duration * 15 / 100, duration / 2, duration * 85 / 100)
        val cuts = samples.zipWithNext().mapNotNull { (a, b) ->
            if (a.second.size != b.second.size || a.second.isEmpty()) return@mapNotNull null
            var change = 0L
            for (i in a.second.indices) {
                val x = a.second[i]; val y = b.second[i]
                for (shift in 0..16 step 8) change += abs(((x shr shift) and 255) - ((y shr shift) and 255))
            }
            val mean = change / (3 * a.second.size)
            if (mean >= 36) (a.first + b.first) / 2 to mean else null
        }.sortedByDescending { it.second }.take(2).map { it.first }.sorted()
        if (cuts.isEmpty()) return even
        val bounds = listOf(0L) + cuts + duration
        val moments = bounds.zipWithNext { a, b -> (a + b) / 2 }.toMutableList()
        if (moments.size == 2) {
            val (a, b) = bounds.zipWithNext().maxBy { it.second - it.first }
            moments.remove((a + b) / 2)
            moments += a + (b - a) / 3
            moments += b - (b - a) / 3
        }
        return moments.sorted()
    }
}
