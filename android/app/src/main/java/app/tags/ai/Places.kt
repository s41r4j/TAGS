package app.tags.ai

import android.content.Context
import kotlin.math.asin
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.sqrt

/** Offline place names for GPS coordinates: the nearest of 34,000 towns and cities (GeoNames,
 *  CC BY 4.0, assets/places.tsv), the desktop's places.rs. Nothing leaves the phone. */
class Places private constructor(
    private val names: Array<String>,
    private val regions: Array<String>,
    private val countries: Array<String>,
    private val lat: DoubleArray,
    private val lon: DoubleArray,
    private val pop: DoubleArray,
    private val grid: Map<Long, IntArray>,
) {
    class Place(val name: String, val region: String, val country: String)

    companion object {
        private fun key(la: Int, lo: Int) = (la.toLong() shl 32) or (lo.toLong() and 0xffffffffL)

        fun load(context: Context): Places {
            val n = ArrayList<String>(); val r = ArrayList<String>(); val c = ArrayList<String>()
            val la = ArrayList<Double>(); val lo = ArrayList<Double>(); val p = ArrayList<Double>()
            val cells = HashMap<Long, MutableList<Int>>()
            context.assets.open("places.tsv").bufferedReader().useLines { lines ->
                for (line in lines) {
                    if (line.startsWith("#")) continue
                    val t = line.split('\t')
                    val a = t.getOrNull(3)?.toDoubleOrNull() ?: continue
                    val b = t.getOrNull(4)?.toDoubleOrNull() ?: continue
                    cells.getOrPut(key(floor(a).toInt(), floor(b).toInt())) { mutableListOf() } += n.size
                    n += t[0]; r += t.getOrElse(1) { "" }; c += t.getOrElse(2) { "" }
                    la += a; lo += b; p += t.getOrNull(5)?.toDoubleOrNull() ?: 15000.0
                }
            }
            return Places(
                n.toTypedArray(), r.toTypedArray(), c.toTypedArray(),
                la.toDoubleArray(), lo.toDoubleArray(), p.toDoubleArray(),
                cells.mapValues { it.value.toIntArray() },
            )
        }

        fun km(a1: Double, o1: Double, a2: Double, o2: Double): Double {
            val la1 = Math.toRadians(a1); val la2 = Math.toRadians(a2)
            val dla = la2 - la1; val dlo = Math.toRadians(o2 - o1)
            val h = sin(dla / 2).let { it * it } + cos(la1) * cos(la2) * sin(dlo / 2).let { it * it }
            return 2 * 6371.0 * asin(sqrt(h))
        }
    }

    /** The town or city within 60 km, weighing size against distance (ln population − km/4). */
    fun nearest(latitude: Double, longitude: Double): Place? {
        if (latitude !in -90.0..90.0 || longitude !in -180.0..180.0 || (latitude == 0.0 && longitude == 0.0)) return null
        val cy = floor(latitude).toInt(); val cx = floor(longitude).toInt()
        var best = -1; var bestScore = 0.0
        for (dy in -1..1) for (dx in -1..1) {
            val x = Math.floorMod(cx + dx + 180, 360) - 180
            for (i in grid[key(cy + dy, x)] ?: continue) {
                val d = km(latitude, longitude, lat[i], lon[i])
                if (d > 60) continue
                val score = ln(max(pop[i], 1.0)) - d / 4
                if (best < 0 || score > bestScore) { best = i; bestScore = score }
            }
        }
        return if (best < 0) null else Place(names[best], regions[best], countries[best])
    }
}
