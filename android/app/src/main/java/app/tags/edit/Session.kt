package app.tags.edit

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.exifinterface.media.ExifInterface
import java.io.File
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** One picture the editor works on: the original, then each AI result. `from` is the picture
 *  and recipe an Enhance result was made from, so it can be blended back in (Strength). */
class Base(val full: Bitmap, val preview: Bitmap, val alpha: Boolean, val kind: String, val from: Pair<Int, Recipe>? = null) {
    var underPreview: Bitmap? = null
}

/** An editing session: the pictures, the recipe's history, and rendering. Nothing here touches
 *  the original file; saving writes a new one next to it. */
class Session(val uri: Uri, val bases: MutableList<Base> = java.util.concurrent.CopyOnWriteArrayList()) {
    companion object {
        /** Pixels the editor works on at most: a phone's memory holds a few copies of this. */
        const val MAX_PIXELS = 16_000_000
        const val PREVIEW_SIDE = 1600

        fun open(context: Context, uri: Uri): Session {
            val src = ImageDecoder.createSource(context.contentResolver, uri)
            var original = 0L
            var bmp = ImageDecoder.decodeBitmap(src) { d, info, _ ->
                d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val w = info.size.width; val h = info.size.height
                original = w.toLong() * h
                val px = w.toDouble() * h
                if (px > MAX_PIXELS) {
                    val k = sqrt(MAX_PIXELS / px)
                    d.setTargetSize(max(1, (w * k).toInt()), max(1, (h * k).toInt()))
                }
            }
            if (bmp.config != Bitmap.Config.ARGB_8888) bmp = bmp.copy(Bitmap.Config.ARGB_8888, false)
            return Session(uri).also {
                it.bases += base(bmp, bmp.hasAlpha(), "original")
                it.originalPixels = original
            }
        }

        fun base(full: Bitmap, alpha: Boolean, kind: String, from: Pair<Int, Recipe>? = null): Base {
            val k = min(1f, PREVIEW_SIDE.toFloat() / max(full.width, full.height))
            val p = if (k < 1f) Bitmap.createScaledBitmap(full, max(1, (full.width * k).roundToInt()), max(1, (full.height * k).roundToInt()), true) else full
            return Base(full, p, alpha, kind, from)
        }
    }

    /** The original's pixel count: above MAX_PIXELS, edits are made and saved at 16 MP. */
    var originalPixels = 0L
    val capped get() = originalPixels > MAX_PIXELS

    var history = mutableListOf(Recipe())
    var at = 0
    val recipe: Recipe get() = history[at]
    val canUndo get() = at > 0
    val canRedo get() = at < history.size - 1
    val dirty get() = history[at] != Recipe()

    /** Make `r` the current recipe, as one undoable step. */
    fun commit(r: Recipe) {
        if (r == recipe) return
        while (history.size > at + 1) history.removeAt(history.size - 1)
        history += r
        at = history.size - 1
    }

    fun undo() { if (canUndo) at-- }
    fun redo() { if (canRedo) at++ }

    fun size(r: Recipe): Pair<Int, Int> { val b = bases[r.base].full; return outputSize(r, b.width, b.height) }

    private fun source(r: Recipe, preview: Boolean): Source {
        val b = bases[r.base]
        val under = if (r.mix < 1f && b.from != null) {
            if (preview) b.underPreview ?: underOf(b, true).also { b.underPreview = it } else underOf(b, false)
        } else null
        return Source(if (preview) b.preview else b.full, b.full.width, b.full.height, under)
    }

    /** The picture an Enhance result was made from, as it looked then (turned and cropped). */
    private fun underOf(b: Base, preview: Boolean): Bitmap {
        val (i, r) = b.from!!
        val src = Source(if (preview) bases[i].preview else bases[i].full, bases[i].full.width, bases[i].full.height)
        val (w, h) = outputSize(r, src.w, src.h)
        val k = if (preview) min(1f, PREVIEW_SIDE.toFloat() / max(w, h)) else 1f
        return renderGeometry(r, src, max(1, (w * k).roundToInt()), max(1, (h * k).roundToInt()))
    }

    private var cacheKey: Any? = null
    private var cache: Bitmap? = null

    /** What's on screen: `whole` shows the whole turned picture (for cropping), without markup.
     *  The last picture before markup is kept, so drawing doesn't redo the colour work. */
    @Synchronized
    fun preview(r: Recipe, whole: Boolean = false, side: Int = PREVIEW_SIDE, edits: Boolean = true): Bitmap {
        val key = listOf(r.copy(marks = emptyList(), crop = if (whole) Crop() else r.crop), whole, side, edits, bases.size)
        val developed = cache?.takeIf { key == cacheKey } ?: run {
            val b = bases[r.base].full
            val (fw, fh) = frameOf(r, b.width, b.height)
            val (ow, oh) = if (whole) fw to fh else outputSize(r, b.width, b.height)
            val k = min(1f, side.toFloat() / max(ow, oh))
            val w = max(1, (ow * k).roundToInt()); val h = max(1, (oh * k).roundToInt())
            val out = renderGeometry(r, source(r, true), w, h, full = whole)
            if (edits) develop(out, r, ow.toFloat() / w)
            cacheKey = key; cache = out
            out
        }
        if (!edits || whole || r.marks.isEmpty()) return developed
        val out = developed.copy(Bitmap.Config.ARGB_8888, true)
        drawMarks(out, r.marks)
        return out
    }

    /** The picture at full size, with or without colour edits and markup. */
    fun render(r: Recipe, edits: Boolean = true): Bitmap {
        val (w, h) = size(r)
        val out = renderGeometry(r, source(r, false), w, h)
        if (edits) {
            develop(out, r, 1f)
            drawMarks(out, r.marks)
        }
        return out
    }

    /** Run an AI tool on the picture as it is turned and cropped now; the result becomes the
     *  new picture. Adjustments and markup carry over; the geometry is now part of it. */
    fun apply(result: Bitmap, kind: String) {
        val r = recipe
        val alpha = kind == "cutout" || bases[r.base].alpha
        bases += base(result, alpha, kind, if (kind == "enhance") r.base to r.copy(adj = emptyMap(), filter = "none", marks = emptyList(), mix = 1f) else null)
        commit(r.copy(base = bases.size - 1, mix = 1f, rot = 0, flipX = false, flipY = false, angle = 0f, crop = Crop()))
    }

    val transparent: Boolean get() = bases[recipe.base].alpha

    class Saved(val name: String, val uri: Uri, val nextToOriginal: Boolean)

    /** Write the edited picture as a new file: next to the original when Android allows (in
     *  DCIM or Pictures), otherwise in Pictures/Tags edits. JPEG, or PNG when it has
     *  transparency. The original's EXIF comes along, turned upright. */
    fun save(context: Context, png: Boolean = transparent): Saved {
        var bmp = render(recipe)
        if (!png && bmp.hasAlpha()) {
            // JPEG has no transparency: put the cut-out on white.
            val w = Bitmap.createBitmap(bmp.width, bmp.height, Bitmap.Config.ARGB_8888)
            Canvas(w).apply { drawColor(Color.WHITE); drawBitmap(bmp, 0f, 0f, null) }
            bmp.recycle(); bmp = w
        }
        val cr = context.contentResolver
        var name = "Picture"; var folder = ""; var taken = 0L
        cr.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.Images.ImageColumns.DATE_TAKEN), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                name = c.getString(0) ?: name
                folder = c.getString(1) ?: ""
                taken = c.getLong(2)
            }
        }
        val stem = VideoExport.editedStem(name, "Picture")
        val ext = if (png) "png" else "jpg"
        val out = "$stem (edited).$ext"
        val beside = folder.startsWith("DCIM/") || folder.startsWith("Pictures/")
        val dir = if (beside) folder else "Pictures/Tags edits/"

        // Encode to a file first, so the EXIF can be written into it.
        val tmp = File(context.cacheDir, "edit.$ext")
        tmp.outputStream().use { bmp.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 95, it) }
        val w = bmp.width; val h = bmp.height
        bmp.recycle()
        runCatching { copyExif(context, tmp) }

        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, out)
            put(MediaStore.MediaColumns.MIME_TYPE, if (png) "image/png" else "image/jpeg")
            put(MediaStore.MediaColumns.RELATIVE_PATH, dir)
            put(MediaStore.MediaColumns.WIDTH, w)
            put(MediaStore.MediaColumns.HEIGHT, h)
            if (taken > 0) put(MediaStore.Images.ImageColumns.DATE_TAKEN, taken)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val collection = if (Build.VERSION.SDK_INT >= 29) MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY) else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val dst = cr.insert(collection, values) ?: error("Android didn't let Tags create the file.")
        try {
            cr.openOutputStream(dst)!!.use { o -> tmp.inputStream().use { it.copyTo(o) } }
            cr.update(dst, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            runCatching { cr.delete(dst, null, null) }
            throw e
        } finally {
            tmp.delete()
        }
        var final = out
        cr.query(dst, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) final = c.getString(0) ?: out }
        return Saved(final, dst, beside)
    }

    private fun copyExif(context: Context, file: File) {
        val original = runCatching { MediaStore.setRequireOriginal(uri) }.getOrDefault(uri)
        val src = (runCatching { context.contentResolver.openInputStream(original) }.getOrNull() ?: context.contentResolver.openInputStream(uri))
            ?.use { ExifInterface(it) } ?: return
        val dst = ExifInterface(file)
        for (tag in EXIF_TAGS) src.getAttribute(tag)?.let { dst.setAttribute(tag, it) }
        dst.setAttribute(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL.toString())
        dst.setAttribute(ExifInterface.TAG_SOFTWARE, "Tags")
        dst.saveAttributes()
    }
}

private val EXIF_TAGS = listOf(
    ExifInterface.TAG_DATETIME, ExifInterface.TAG_DATETIME_ORIGINAL, ExifInterface.TAG_DATETIME_DIGITIZED,
    ExifInterface.TAG_OFFSET_TIME, ExifInterface.TAG_OFFSET_TIME_ORIGINAL, ExifInterface.TAG_OFFSET_TIME_DIGITIZED,
    ExifInterface.TAG_SUBSEC_TIME, ExifInterface.TAG_SUBSEC_TIME_ORIGINAL, ExifInterface.TAG_SUBSEC_TIME_DIGITIZED,
    ExifInterface.TAG_GPS_LATITUDE, ExifInterface.TAG_GPS_LATITUDE_REF, ExifInterface.TAG_GPS_LONGITUDE, ExifInterface.TAG_GPS_LONGITUDE_REF,
    ExifInterface.TAG_GPS_ALTITUDE, ExifInterface.TAG_GPS_ALTITUDE_REF, ExifInterface.TAG_GPS_TIMESTAMP, ExifInterface.TAG_GPS_DATESTAMP,
    ExifInterface.TAG_MAKE, ExifInterface.TAG_MODEL, ExifInterface.TAG_LENS_MAKE, ExifInterface.TAG_LENS_MODEL,
    ExifInterface.TAG_F_NUMBER, ExifInterface.TAG_EXPOSURE_TIME, ExifInterface.TAG_PHOTOGRAPHIC_SENSITIVITY,
    ExifInterface.TAG_FOCAL_LENGTH, ExifInterface.TAG_FOCAL_LENGTH_IN_35MM_FILM, ExifInterface.TAG_FLASH, ExifInterface.TAG_WHITE_BALANCE,
    ExifInterface.TAG_ARTIST, ExifInterface.TAG_COPYRIGHT, ExifInterface.TAG_IMAGE_DESCRIPTION,
)
