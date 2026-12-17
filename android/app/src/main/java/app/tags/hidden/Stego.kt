package app.tags.hidden

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import org.json.JSONObject
import java.nio.ByteBuffer

/** The desktop's hidden-content detector (crates/tags-stego, built for the phone by
 *  scripts/android_native.sh): one file at a time, only read, never changed. */
object Stego {
    init { System.loadLibrary("tags_stego") }

    @JvmStatic private external fun inspect(fd: Int, ext: String, rgba: ByteArray?, width: Int, height: Int, alpha: Boolean): String
    @JvmStatic private external fun extract(fd: Int, finding: String, rgba: ByteArray?, width: Int, height: Int, alpha: Boolean, out: Int): String

    /** The detector's version (tags_stego::VERSION): results from an older one are checked again. */
    const val VERSION = 2

    /** Biggest picture whose pixels are checked: 64 MP takes 256 MB as RGBA. */
    private const val MAX_PIXELS = 64_000_000L

    data class Finding(
        val level: String, val method: String, val title: String, val detail: String,
        val payload: Double?, val unit: String, val falseAlarms: Double?, val extractable: Boolean, val json: String,
    )
    data class Report(
        val kind: String, val size: Long, val likelihood: Double, val verdict: String,
        val scanned: String, val limits: String, val findings: List<Finding>,
    )

    private class Px(val rgba: ByteArray, val w: Int, val h: Int, val alpha: Boolean)

    private fun original(uri: Uri): Uri = runCatching { MediaStore.setRequireOriginal(uri) }.getOrDefault(uri)

    private fun nameOf(ctx: Context, uri: Uri): Pair<String, String> {
        var name = ""; var mime = ""
        ctx.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.MIME_TYPE), null, null, null)?.use { c ->
            if (c.moveToFirst()) { name = c.getString(0) ?: ""; mime = c.getString(1) ?: "" }
        }
        val ext = name.substringAfterLast('.', "").lowercase().ifEmpty { MimeTypeMap.getSingleton().getExtensionFromMimeType(mime) ?: "" }
        return name to ext
    }

    /** Pixels as stored (no orientation turn, not premultiplied), as the desktop reads them. */
    private fun pixels(ctx: Context, uri: Uri): Px? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        ctx.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        if (bounds.outWidth <= 0 || bounds.outWidth.toLong() * bounds.outHeight > MAX_PIXELS) return null
        val opts = BitmapFactory.Options().apply {
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inPremultiplied = false
            inScaled = false
        }
        val bmp = ctx.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, opts) } ?: return null
        try {
            if (bmp.config != Bitmap.Config.ARGB_8888) return null
            val buf = ByteBuffer.allocate(bmp.byteCount)
            bmp.copyPixelsToBuffer(buf)
            return Px(buf.array(), bmp.width, bmp.height, bmp.hasAlpha())
        } finally {
            bmp.recycle()
        }
    }

    private fun parse(s: String): Report {
        val o = JSONObject(s)
        o.optString("error").takeIf { it.isNotEmpty() }?.let { error(it) }
        val fs = o.getJSONArray("findings")
        val list = (0 until fs.length()).map { i ->
            val f = fs.getJSONObject(i)
            Finding(
                level = f.optString("level"), method = f.optString("method"), title = f.optString("title"), detail = f.optString("detail"),
                payload = if (f.isNull("payload")) null else f.optDouble("payload"), unit = f.optString("unit"),
                falseAlarms = if (f.isNull("false_alarms")) null else f.optDouble("false_alarms"),
                extractable = f.has("recipe") && !f.isNull("recipe") || (!f.isNull("offset") && f.optLong("length") > 0),
                json = f.toString(),
            )
        }
        return Report(
            o.optString("kind"), o.optLong("size"), o.optDouble("likelihood"), o.optString("verdict"),
            o.optString("scanned"), o.optString("limits"), list,
        )
    }

    /** Check one item. Runs on the caller's thread: call it off the main one. */
    fun check(ctx: Context, uri: Uri): Report {
        val src = original(uri)
        val (_, ext) = nameOf(ctx, uri)
        val cr = ctx.contentResolver
        val first = cr.openFileDescriptor(src, "r")?.use { inspect(it.fd, ext, null, 0, 0, false) } ?: error("Couldn't open the file")
        if (JSONObject(first).optString("wants") != "pixels") return parse(first)
        val px = pixels(ctx, src) ?: return parse(first)
        val second = cr.openFileDescriptor(src, "r")?.use { inspect(it.fd, ext, px.rgba, px.w, px.h, px.alpha) } ?: error("Couldn't open the file")
        return parse(second)
    }

    /** Save what a finding points at as a new file in Download/Tags; returns its name. */
    fun save(ctx: Context, uri: Uri, f: Finding): String {
        val src = original(uri)
        val (name, _) = nameOf(ctx, uri)
        val needsPixels = JSONObject(f.json).optString("recipe").startsWith("px:")
        val px = if (needsPixels) pixels(ctx, src) ?: error("The picture's pixels couldn't be read") else null
        val cr = ctx.contentResolver
        val stem = name.substringBeforeLast('.').ifEmpty { "file" }
        // The name needs the extension, which only the extraction knows: write to a temporary
        // file first, then copy into Downloads under the right name.
        val tmp = java.io.File(ctx.cacheDir, "extract.bin")
        val r = cr.openFileDescriptor(src, "r")!!.use { inp ->
            android.os.ParcelFileDescriptor.open(tmp, android.os.ParcelFileDescriptor.MODE_CREATE or android.os.ParcelFileDescriptor.MODE_TRUNCATE or android.os.ParcelFileDescriptor.MODE_WRITE_ONLY).use { out ->
                JSONObject(extract(inp.fd, f.json, px?.rgba, px?.w ?: 0, px?.h ?: 0, px?.alpha ?: false, out.fd))
            }
        }
        try {
            r.optString("error").takeIf { it.isNotEmpty() }?.let { error(it) }
            val ext = r.optString("ext", "bin")
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, "$stem hidden ${r.optString("tag")}.$ext")
                put(MediaStore.MediaColumns.MIME_TYPE, MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream")
                put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/Tags/")
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val dst = cr.insert(MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values) ?: error("Android didn't let Tags create the file.")
            try {
                cr.openOutputStream(dst)!!.use { o -> tmp.inputStream().use { it.copyTo(o) } }
                cr.update(dst, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            } catch (e: Exception) {
                runCatching { cr.delete(dst, null, null) }
                throw e
            }
            var final = values.getAsString(MediaStore.MediaColumns.DISPLAY_NAME)
            cr.query(dst, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) final = c.getString(0) ?: final }
            return final
        } finally {
            tmp.delete()
        }
    }
}
