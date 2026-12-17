package app.tags

import android.graphics.Bitmap
import android.net.Uri
import android.util.Size as AndroidSize
import coil3.ImageLoader
import coil3.asImage
import coil3.decode.DataSource
import coil3.fetch.FetchResult
import coil3.fetch.Fetcher
import coil3.fetch.ImageFetchResult
import coil3.key.Keyer
import coil3.request.Options
import coil3.size.Size
import coil3.size.pxOrElse
import coil3.transform.Transformation
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A grid thumbnail: MediaStore keeps these ready, so the library scrolls without decoding
 *  originals. */
data class Thumb(val uri: String, val side: Int = 320)

class ThumbFetcher(private val data: Thumb, private val options: Options) : Fetcher {
    override suspend fun fetch(): FetchResult {
        val bmp = options.context.contentResolver.loadThumbnail(Uri.parse(data.uri), AndroidSize(data.side, data.side), null)
        return ImageFetchResult(bmp.asImage(), true, DataSource.DISK)
    }

    class Factory : Fetcher.Factory<Thumb> {
        override fun create(data: Thumb, options: Options, imageLoader: ImageLoader): Fetcher = ThumbFetcher(data, options)
    }
}

class ThumbKeyer : Keyer<Thumb> {
    override fun key(data: Thumb, options: Options): String = "thumb:${data.uri}:${data.side}"
}

/** A square around one face (box as fractions of the picture), with room for the hair. */
class FaceCrop(private val box: FloatArray) : Transformation() {
    override val cacheKey: String = "face:" + box.joinToString(",")

    override suspend fun transform(input: Bitmap, size: Size): Bitmap {
        val w = input.width; val h = input.height
        val cx = (box[0] + box[2] / 2) * w
        val cy = (box[1] + box[3] / 2) * h
        val side = (max(box[2] * w, box[3] * h) * 1.7f).coerceAtMost(min(w, h).toFloat()).coerceAtLeast(8f)
        val x0 = (cx - side / 2).coerceIn(0f, w - side).roundToInt()
        val y0 = (cy - side / 2).coerceIn(0f, h - side).roundToInt()
        val s = side.roundToInt().coerceAtMost(min(w - x0, h - y0))
        val crop = Bitmap.createBitmap(input, x0, y0, s, s)
        val target = size.width.pxOrElse { 256 }.coerceAtMost(s).coerceAtLeast(1)
        return if (target < s) Bitmap.createScaledBitmap(crop, target, target, true) else crop
    }
}
