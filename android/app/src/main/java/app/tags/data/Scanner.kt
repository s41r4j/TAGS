package app.tags.data

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.provider.MediaStore

/** Finds the phone's photos and videos through MediaStore: only names, sizes and dates, so
 *  it is quick. New and changed items are queued for analysis; gone ones are forgotten. */
class Scanner(private val context: Context, private val db: Db) {
    data class Result(val total: Int, val added: Int, val changed: Int, val removed: Int)

    fun scan(): Result {
        val known = db.known()
        val seen = HashSet<String>(known.size + 64)
        var added = 0
        var changed = 0
        val batch = ArrayList<ContentValues>(500)
        val changedIds = ArrayList<Long>()
        // If MediaStore can't be read (access withdrawn), forget nothing.
        var complete = true
        fun flush() {
            if (batch.isEmpty() && changedIds.isEmpty()) return
            db.tx { d ->
                for (id in changedIds) {
                    d.execSQL("DELETE FROM tags WHERE item=? AND source!='user'", arrayOf<Any?>(id))
                    d.execSQL("DELETE FROM faces WHERE item=?", arrayOf<Any?>(id))
                    d.execSQL("DELETE FROM frames WHERE item=?", arrayOf<Any?>(id))
                    d.execSQL("DELETE FROM hidden WHERE item=?", arrayOf<Any?>(id))
                    d.execSQL("DELETE FROM ocr WHERE item=?", arrayOf<Any?>(id))
                }
                for (v in batch) {
                    val id = v.getAsLong("id")
                    if (id != null) {
                        v.remove("id")
                        d.update("items", v, "id=?", arrayOf(id.toString()))
                        db.refresh(d, id)
                    } else {
                        val newId = d.insertWithOnConflict("items", null, v, android.database.sqlite.SQLiteDatabase.CONFLICT_IGNORE)
                        if (newId > 0) db.refresh(d, newId)
                    }
                }
            }
            batch.clear()
            changedIds.clear()
        }

        for (video in listOf(false, true)) {
            val collection: Uri = if (video) MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
            else MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
            val cols = mutableListOf(
                MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME,
                MediaStore.MediaColumns.BUCKET_DISPLAY_NAME, MediaStore.MediaColumns.MIME_TYPE,
                MediaStore.MediaColumns.SIZE, MediaStore.MediaColumns.WIDTH, MediaStore.MediaColumns.HEIGHT,
                MediaStore.MediaColumns.DATE_TAKEN, MediaStore.MediaColumns.DATE_MODIFIED,
                MediaStore.MediaColumns.DATE_ADDED, MediaStore.MediaColumns.ORIENTATION,
                MediaStore.MediaColumns.DURATION,
            )
            val cursor = try {
                context.contentResolver.query(collection, cols.toTypedArray(), null, null, null)
            } catch (e: SecurityException) {
                null
            }
            if (cursor == null) {
                complete = false
                continue
            }
            cursor.use { c ->
                val iId = c.getColumnIndexOrThrow(cols[0])
                while (c.moveToNext()) {
                    val mediaId = c.getLong(iId)
                    val uri = ContentUris.withAppendedId(collection, mediaId).toString()
                    seen += uri
                    val modified = c.getLong(8)
                    val size = c.getLong(4)
                    val k = known[uri]
                    if (k != null && k.modified == modified && k.size == size) continue
                    var w = c.getInt(5); var h = c.getInt(6)
                    val orientation = c.getInt(10)
                    if (orientation == 90 || orientation == 270) { val t = w; w = h; h = t }
                    val taken = c.getLong(7).takeIf { it > 0 } ?: (c.getLong(8).takeIf { it > 0 } ?: c.getLong(9)) * 1000
                    val v = ContentValues().apply {
                        put("uri", uri)
                        put("video", if (video) 1 else 0)
                        put("name", c.getString(1) ?: "")
                        put("folder", c.getString(2) ?: "")
                        put("mime", c.getString(3) ?: "")
                        put("size", size)
                        put("width", w)
                        put("height", h)
                        put("duration", if (video) c.getLong(11) else 0L)
                        put("taken", taken)
                        put("modified", modified)
                        put("ai", Db.PENDING)
                        put("ocr_v", 0)
                        put("error", "")
                    }
                    if (k != null) {
                        v.put("id", k.id)
                        changedIds += k.id
                        changed++
                    } else {
                        added++
                    }
                    batch += v
                    if (batch.size >= 400) flush()
                }
            }
        }
        flush()
        val gone = if (complete) known.filterKeys { it !in seen }.values.map { it.id } else emptyList()
        db.forget(gone)
        return Result(seen.size, added, changed, gone.size)
    }
}
