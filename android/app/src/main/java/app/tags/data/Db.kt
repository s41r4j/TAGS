package app.tags.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/** A picture or video in the library. */
data class Item(
    val id: Long,
    val uri: String,
    val video: Boolean,
    val taken: Long,
    val duration: Long = 0,
    val width: Int = 0,
    val height: Int = 0,
)

data class Detail(
    val item: Item,
    val name: String,
    val folder: String,
    val mime: String,
    val size: Long,
    val tags: List<Tag>,
    val text: String,
    val faces: List<FaceRow>,
    val place: String,
    val analysed: Boolean,
    val error: String,
)

data class Tag(val name: String, val source: String, val confidence: Float)
data class FaceRow(val id: Long, val person: Long, val name: String, val box: FloatArray)
data class Person(val id: Long, val name: String, val count: Int, val cover: Item?, val box: FloatArray?)
data class Face(val id: Long, val item: Item, val box: FloatArray)
data class TagCount(val name: String, val count: Int, val cover: Item?)
data class Stats(val total: Int, val analysed: Int, val toRead: Int, val read: Int, val people: Int)

/** The library index: one SQLite file in the app's private storage. */
class Db(context: Context) : SQLiteOpenHelper(context, "tags.db", null, 6) {

    init {
        setWriteAheadLoggingEnabled(true)
    }

    /** Changes whenever people are renamed, merged or split, so cached face groups reload. */
    @Volatile
    var peopleStamp = 0L
        private set

    fun peopleChanged() {
        peopleStamp++
    }

    override fun onConfigure(db: SQLiteDatabase) {
        db.execSQL("PRAGMA foreign_keys=OFF")
    }

    override fun onCreate(db: SQLiteDatabase) {
        for (s in SCHEMA.split(";").map { it.trim() }.filter { it.isNotEmpty() }) db.execSQL(s)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 5) db.execSQL(OCR_QUEUE)
        if (oldVersion < 2) for (s in FRAMES.split(";").map { it.trim() }.filter { it.isNotEmpty() }) db.execSQL(s)
        if (oldVersion < 3) db.execSQL(HIDDEN)
        if (oldVersion < 4) {
            db.execSQL(VISIBLE)
            db.execSQL("ALTER TABLE items ADD COLUMN retry_at INTEGER NOT NULL DEFAULT 0")
            // Older resets could leave verdicts attached to reused IDs.
            db.execSQL("DELETE FROM hidden")
            // Earlier OCR treated errors as successful empty reads. Recheck those once.
            db.execSQL("UPDATE items SET ocr_v=0 WHERE id IN (SELECT item FROM ocr WHERE text='')")
        }
        // Filled in by the next scan; until then nothing is known to be on a mounted volume.
        if (oldVersion < 6) db.execSQL("ALTER TABLE items ADD COLUMN volume TEXT NOT NULL DEFAULT ''")
    }

    val r: SQLiteDatabase get() = readableDatabase
    val w: SQLiteDatabase get() = writableDatabase

    inline fun <T> tx(block: (SQLiteDatabase) -> T): T {
        val d = w
        d.beginTransactionNonExclusive()
        try {
            val v = block(d)
            d.setTransactionSuccessful()
            return v
        } finally {
            d.endTransaction()
        }
    }

    companion object {
        const val PENDING = 0
        const val DONE = 1
        const val FAILED = 2
        private const val OCR_QUEUE = "CREATE INDEX IF NOT EXISTS items_ocr ON items(ocr_v,taken DESC,id DESC) WHERE video=0 AND ai!=0"

        /** Each analysed video frame's own picture vector (the item's is their average), so
         *  search by meaning finds the moment that shows what was asked for. `t` in seconds. */
        private const val FRAMES = """
CREATE TABLE IF NOT EXISTS frames(item INTEGER NOT NULL, t REAL NOT NULL, emb BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS frames_item ON frames(item)
"""

        /** The hidden-content check's result for each item, by the detector's version (`v`). */
        private const val HIDDEN = "CREATE TABLE IF NOT EXISTS hidden(item INTEGER PRIMARY KEY, likelihood REAL NOT NULL, verdict TEXT NOT NULL, v INTEGER NOT NULL)"

        // The legacy seen column defaults to zero. Only -1 means outside the current grant.
        private const val VISIBLE = "CREATE VIEW visible_items AS SELECT * FROM items WHERE seen=0"

        private val SCHEMA = """
CREATE TABLE items(
  id INTEGER PRIMARY KEY,
  uri TEXT NOT NULL UNIQUE,
  video INTEGER NOT NULL,
  name TEXT NOT NULL DEFAULT '',
  folder TEXT NOT NULL DEFAULT '',
  mime TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL DEFAULT 0,
  width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0,
  duration INTEGER NOT NULL DEFAULT 0,
  taken INTEGER NOT NULL DEFAULT 0,
  modified INTEGER NOT NULL DEFAULT 0,
  seen INTEGER NOT NULL DEFAULT 0,
  retry_at INTEGER NOT NULL DEFAULT 0,
  volume TEXT NOT NULL DEFAULT '',
  lat REAL, lon REAL,
  ai INTEGER NOT NULL DEFAULT 0,
  ai_v INTEGER NOT NULL DEFAULT 0,
  ocr_v INTEGER NOT NULL DEFAULT 0,
  embedding BLOB,
  colors TEXT NOT NULL DEFAULT '',
  error TEXT NOT NULL DEFAULT ''
);
CREATE INDEX items_taken ON items(taken DESC, id DESC);
CREATE INDEX items_ai ON items(ai, taken);
$OCR_QUEUE;
CREATE TABLE tags(item INTEGER NOT NULL, name TEXT NOT NULL, source TEXT NOT NULL, conf REAL NOT NULL DEFAULT 1, PRIMARY KEY(item, name, source));
CREATE INDEX tags_name ON tags(name, item);
CREATE TABLE rejected(item INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY(item, name));
CREATE TABLE ocr(item INTEGER PRIMARY KEY, text TEXT NOT NULL DEFAULT '');
CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT NOT NULL DEFAULT '');
CREATE TABLE faces(id INTEGER PRIMARY KEY, item INTEGER NOT NULL, person INTEGER, x REAL, y REAL, w REAL, h REAL, emb BLOB NOT NULL, score REAL NOT NULL DEFAULT 0);
CREATE INDEX faces_item ON faces(item);
CREATE INDEX faces_person ON faces(person);
CREATE TABLE not_same(a INTEGER NOT NULL, b INTEGER NOT NULL, PRIMARY KEY(a, b));
CREATE TABLE searches(q TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE VIRTUAL TABLE fts USING fts4(content, tokenize=unicode61, prefix="2,3");
$VISIBLE;
$FRAMES;
$HIDDEN
"""
        private val MONTHS = arrayOf(
            "january", "february", "march", "april", "may", "june", "july", "august", "september",
            "october", "november", "december",
        )
    }

    // ---------------------------------------------------------------- library

    private fun item(c: android.database.Cursor, o: Int = 0) = Item(
        c.getLong(o), c.getString(o + 1), c.getInt(o + 2) == 1, c.getLong(o + 3), c.getLong(o + 4),
        c.getInt(o + 5), c.getInt(o + 6),
    )

    private val ITEM_COLS = "i.id, i.uri, i.video, i.taken, i.duration, i.width, i.height"

    fun items(where: String = "1", args: Array<String> = emptyArray(), limit: Int = -1): List<Item> {
        val out = ArrayList<Item>()
        r.rawQuery(
            "SELECT $ITEM_COLS FROM visible_items i WHERE $where ORDER BY i.taken DESC, i.id DESC" + (if (limit > 0) " LIMIT $limit" else ""),
            args,
        ).use { c -> while (c.moveToNext()) out += item(c) }
        return out
    }

    private val revisions = ArrayDeque<Long>()
    private var revision = 0L

    @Synchronized fun itemChanged(id: Long) {
        revision++
        revisions.addLast(id)
        if (revisions.size > 1024) revisions.removeFirst()
    }

    @Synchronized fun invalidateLibrary() {
        revision++
        revisions.clear()
        peopleChanged()
    }

    @Synchronized fun since(stamp: Long): Pair<Long, List<Long>?> {
        val count = revision - stamp
        return revision to if (stamp < 0 || count !in 0L..revisions.size.toLong()) null
            else revisions.takeLast(count.toInt()).distinct()
    }

    fun needsOcr(id: Long, version: Int): Boolean =
        r.rawQuery("SELECT 1 FROM visible_items WHERE id=$id AND ocr_v>=0 AND ocr_v<$version", null).use { it.moveToFirst() }

    fun shortcut(tag: String, limit: Int): Pair<Int, List<Item>> {
        val where = if (tag == "video") "i.video=1" else "i.id IN (SELECT item FROM tags WHERE name=?)"
        val args = if (tag == "video") emptyArray() else arrayOf(tag)
        val count = r.rawQuery("SELECT count(*) FROM visible_items i WHERE $where", args).use { it.moveToFirst(); it.getInt(0) }
        return count to if (count == 0) emptyList() else items(where, args, limit)
    }

    fun library(): List<Item> = items()

    /** When and where the item at this URI was taken, as the library knows it (ms, lat, lon). */
    fun whenWhere(uri: String): Triple<Long?, Double?, Double?> =
        r.rawQuery("SELECT taken, lat, lon FROM visible_items WHERE uri=?", arrayOf(uri)).use { c ->
            if (!c.moveToFirst()) Triple(null, null, null)
            else Triple(if (c.isNull(0)) null else c.getLong(0), if (c.isNull(1)) null else c.getDouble(1), if (c.isNull(2)) null else c.getDouble(2))
        }

    fun stats(): Stats {
        r.rawQuery(
            """SELECT count(*), sum(ai!=0), sum(video=0 AND ai!=0), sum(video=0 AND ocr_v>0),
               (SELECT count(*) FROM people p WHERE EXISTS(SELECT 1 FROM faces f WHERE f.person=p.id AND f.item IN (SELECT id FROM visible_items))) FROM visible_items""",
            null,
        ).use { c ->
            c.moveToFirst()
            return Stats(c.getInt(0), c.getInt(1), c.getInt(2), c.getInt(3), c.getInt(4))
        }
    }

    fun detail(id: Long): Detail? {
        r.rawQuery(
            "SELECT $ITEM_COLS, i.name, i.folder, i.mime, i.size, i.ai, i.error FROM visible_items i WHERE i.id=?",
            arrayOf(id.toString()),
        ).use { c ->
            if (!c.moveToFirst()) return null
            val it = item(c)
            val tags = ArrayList<Tag>()
            r.rawQuery(
                "SELECT name, source, max(conf) FROM tags WHERE item=? GROUP BY name ORDER BY CASE source WHEN 'user' THEN 0 WHEN 'ai' THEN 1 WHEN 'detail' THEN 2 WHEN 'scene' THEN 3 WHEN 'place' THEN 4 ELSE 5 END, max(conf) DESC",
                arrayOf(id.toString()),
            ).use { t -> while (t.moveToNext()) tags += Tag(t.getString(0), t.getString(1), t.getFloat(2)) }
            val text = r.rawQuery("SELECT text FROM ocr WHERE item=?", arrayOf(id.toString())).use { t -> if (t.moveToFirst()) t.getString(0) else "" }
            val faces = ArrayList<FaceRow>()
            r.rawQuery(
                "SELECT f.id, COALESCE(f.person,0), COALESCE(p.name,''), f.x, f.y, f.w, f.h FROM faces f LEFT JOIN people p ON p.id=f.person WHERE f.item=? ORDER BY f.x",
                arrayOf(id.toString()),
            ).use { t ->
                while (t.moveToNext()) faces += FaceRow(t.getLong(0), t.getLong(1), t.getString(2), floatArrayOf(t.getFloat(3), t.getFloat(4), t.getFloat(5), t.getFloat(6)))
            }
            val place = tags.filter { it.source == "place" }.joinToString(", ") { it.name }
            return Detail(it, c.getString(7), c.getString(8), c.getString(9), c.getLong(10), tags.filter { it.source != "place" && it.source != "color" }, text, faces, place, c.getInt(11) != PENDING, c.getString(12))
        }
    }

    fun colorsOf(id: Long): List<String> {
        val out = ArrayList<String>()
        r.rawQuery("SELECT name FROM tags WHERE item=? AND source='color' ORDER BY conf DESC", arrayOf(id.toString())).use { c ->
            while (c.moveToNext()) out += c.getString(0)
        }
        return out
    }

    // ---------------------------------------------------------------- scanning

    data class Known(val id: Long, val modified: Long, val size: Long, val visible: Boolean, val volume: String)

    fun known(): HashMap<String, Known> {
        val m = HashMap<String, Known>()
        r.rawQuery("SELECT uri, id, modified, size, seen, volume FROM items", null).use { c ->
            while (c.moveToNext()) m[c.getString(0)] = Known(c.getLong(1), c.getLong(2), c.getLong(3), c.getInt(4) == 0, c.getString(5))
        }
        return m
    }

    /** Records which storage volume each item is on, for items indexed before that was kept. */
    fun setVolume(ids: List<Long>, volume: String) {
        tx { d ->
            for (chunk in ids.chunked(500)) {
                d.execSQL("UPDATE items SET volume=? WHERE id IN (${chunk.joinToString(",")})", arrayOf(volume))
            }
        }
    }

    fun setVisible(ids: List<Long>, visible: Boolean) {
        if (ids.isEmpty()) return
        tx { d ->
            for (chunk in ids.chunked(500)) {
                d.execSQL("UPDATE items SET seen=? WHERE id IN (${chunk.joinToString(",")})", arrayOf(if (visible) 0 else -1))
            }
        }
    }

    fun forget(ids: Collection<Long>) {
        if (ids.isEmpty()) return
        tx { d ->
            for (chunk in ids.chunked(500)) {
                val list = chunk.joinToString(",")
                d.execSQL("DELETE FROM tags WHERE item IN ($list)")
                d.execSQL("DELETE FROM rejected WHERE item IN ($list)")
                d.execSQL("DELETE FROM ocr WHERE item IN ($list)")
                d.execSQL("DELETE FROM faces WHERE item IN ($list)")
                d.execSQL("DELETE FROM frames WHERE item IN ($list)")
                d.execSQL("DELETE FROM hidden WHERE item IN ($list)")
                d.execSQL("DELETE FROM fts WHERE docid IN ($list)")
                d.execSQL("DELETE FROM items WHERE id IN ($list)")
            }
            d.execSQL("DELETE FROM people WHERE name='' AND NOT EXISTS(SELECT 1 FROM faces f WHERE f.person=people.id)")
        }
    }

    // ---------------------------------------------------------------- analysis

    class Pending(val id: Long, val uri: String, val video: Boolean, val duration: Long, val width: Int, val height: Int, val taken: Long, val mime: String)

    fun pendingAi(limit: Int): List<Pending> = pending("ai=0", limit)
    fun pendingOcr(version: Int, limit: Int): List<Pending> {
        val state = if (version == 1) "ocr_v=0" else "ocr_v>=0 AND ocr_v<$version"
        return pending("video=0 AND ai!=0 AND $state", limit)
    }

    private fun pending(where: String, limit: Int): List<Pending> {
        val out = ArrayList<Pending>()
        r.rawQuery("SELECT id, uri, video, duration, width, height, taken, mime FROM visible_items WHERE $where ORDER BY taken DESC, id DESC LIMIT $limit", null).use { c ->
            while (c.moveToNext()) out += Pending(c.getLong(0), c.getString(1), c.getInt(2) == 1, c.getLong(3), c.getInt(4), c.getInt(5), c.getLong(6), c.getString(7))
        }
        return out
    }

    fun countAi(): Int = r.rawQuery("SELECT count(*) FROM visible_items WHERE ai=0", null).use { it.moveToFirst(); it.getInt(0) }
    /** Items the hidden-content check (detector version `v`) hasn't read yet, newest first. */
    fun pendingHidden(v: Int, limit: Int): List<Pending> = pending("id NOT IN (SELECT item FROM hidden WHERE v=$v)", limit)
    fun countHidden(v: Int): Int = r.rawQuery("SELECT count(*) FROM visible_items WHERE id NOT IN (SELECT item FROM hidden WHERE v=$v)", null).use { it.moveToFirst(); it.getInt(0) }

    fun saveHidden(id: Long, likelihood: Double, verdict: String, v: Int) {
        w.execSQL("INSERT OR REPLACE INTO hidden(item, likelihood, verdict, v) VALUES (?, ?, ?, ?)", arrayOf<Any?>(id, likelihood, verdict.take(200), v))
    }

    /** Checked and flagged (likelihood at least 0.5), of the items still in the library. */
    fun hiddenCounts(v: Int): Pair<Int, Int> =
        r.rawQuery("SELECT count(*), COALESCE(sum(likelihood >= 0.5), 0) FROM hidden WHERE v=$v AND item IN (SELECT id FROM visible_items)", null)
            .use { it.moveToFirst(); it.getInt(0) to it.getInt(1) }

    /** What `hidden:yes` finds: the items the check flagged, newest first. */
    fun flagged(v: Int): List<Item> = items("i.id IN (SELECT item FROM hidden WHERE v=$v AND likelihood >= 0.5)")

    fun countOcr(version: Int): Int = r.rawQuery("SELECT count(*) FROM visible_items WHERE video=0 AND ai!=0 AND ocr_v>=0 AND ocr_v<$version", null).use { it.moveToFirst(); it.getInt(0) }

    // Keep failures out of the current batch. The periodic scan retries them even
    // when the media file itself has not changed.
    fun retryDue() {
        w.execSQL(
            "UPDATE items SET ai=CASE WHEN ai=$FAILED THEN $PENDING ELSE ai END, " +
                "ocr_v=max(ocr_v,0), retry_at=0 WHERE (ai=$FAILED OR ocr_v<0) AND retry_at<=?",
            arrayOf(System.currentTimeMillis()),
        )
    }

    fun fail(id: Long, error: String, ocr: Boolean = false) {
        val state = if (ocr) "ocr_v=-1" else "ai=$FAILED"
        val retryAt = System.currentTimeMillis() + 30 * 60_000L
        w.execSQL("UPDATE items SET $state, error=?, retry_at=? WHERE id=?", arrayOf<Any?>(error.take(300), retryAt, id))
    }

    fun tag(d: SQLiteDatabase, item: Long, name: String, source: String, conf: Float) {
        val n = name.trim()
        if (n.isEmpty() || n.length > 200) return
        d.execSQL(
            "INSERT OR REPLACE INTO tags(item,name,source,conf) SELECT ?,?,?,? WHERE NOT EXISTS(SELECT 1 FROM rejected WHERE item=? AND name=?)",
            arrayOf<Any?>(item, n, source, conf, item, n),
        )
    }

    fun tagsOf(d: SQLiteDatabase, item: Long, sources: String): List<String> {
        val out = ArrayList<String>()
        d.rawQuery("SELECT name FROM tags WHERE item=? AND source IN ($sources)", arrayOf(item.toString())).use { c ->
            while (c.moveToNext()) out += c.getString(0)
        }
        return out
    }

    fun saveOcr(id: Long, text: String, version: Int) {
        tx { d ->
            d.execSQL("INSERT OR REPLACE INTO ocr(item, text) VALUES (?, ?)", arrayOf<Any?>(id, text))
            d.execSQL("UPDATE items SET ocr_v=?, error=CASE WHEN ai=1 THEN '' ELSE error END WHERE id=?", arrayOf<Any?>(version, id))
            refresh(d, id)
        }
    }

    /** Rebuild one item's search text: what it is, where it is, when, its tags, the people in
     *  it, the place and the words read in it. */
    fun refresh(d: SQLiteDatabase, id: Long) {
        val sb = StringBuilder()
        d.rawQuery("SELECT video, name, folder, taken, mime FROM items WHERE id=?", arrayOf(id.toString())).use { c ->
            if (!c.moveToFirst()) return
            sb.append(if (c.getInt(0) == 1) "video" else "photo picture image").append(' ')
            sb.append(c.getString(1)).append(' ').append(c.getString(2)).append(' ')
            val t = c.getLong(3)
            if (t > 0) {
                val f = SimpleDateFormat("yyyy-MM-dd", Locale.US).apply { timeZone = TimeZone.getDefault() }
                val day = f.format(Date(t))
                val month = MONTHS[day.substring(5, 7).toInt() - 1]
                sb.append(day).append(' ').append(day.substring(0, 4)).append(' ').append(month).append(' ')
            }
            val mime = c.getString(4)
            if (mime.isNotEmpty()) sb.append(mime.substringAfter('/')).append(' ')
        }
        d.rawQuery("SELECT DISTINCT name FROM tags WHERE item=?", arrayOf(id.toString())).use { c ->
            while (c.moveToNext()) sb.append(c.getString(0)).append(' ')
        }
        d.rawQuery("SELECT DISTINCT p.name FROM faces f JOIN people p ON p.id=f.person WHERE f.item=? AND p.name!=''", arrayOf(id.toString())).use { c ->
            while (c.moveToNext()) sb.append(c.getString(0)).append(' ')
        }
        d.rawQuery("SELECT text FROM ocr WHERE item=?", arrayOf(id.toString())).use { c ->
            if (c.moveToFirst()) sb.append(c.getString(0))
        }
        d.execSQL("DELETE FROM fts WHERE docid=?", arrayOf<Any?>(id))
        d.execSQL("INSERT INTO fts(docid, content) VALUES (?, ?)", arrayOf<Any?>(id, sb.toString()))
    }

    // ---------------------------------------------------------------- search

    /** Whether this SQLite parses FTS queries with parentheses ("enhanced query syntax"):
     *  there "z a OR b" means (z AND a) OR b and finds "a b"; in the standard syntax it means
     *  z AND (a OR b) and finds nothing. */
    val enhancedFts: Boolean by lazy {
        runCatching {
            val d = SQLiteDatabase.create(null)
            try {
                d.execSQL("CREATE VIRTUAL TABLE t USING fts4(c)")
                d.execSQL("INSERT INTO t(c) VALUES ('a b')")
                d.rawQuery("SELECT count(*) FROM t WHERE t MATCH 'z a OR b'", null).use { it.moveToFirst(); it.getInt(0) == 1 }
            } finally { d.close() }
        }.getOrDefault(false)
    }

    fun search(query: String, limit: Int = 5000): List<Item> {
        val m = Query.match(query, enhancedFts)
        return if (m.isEmpty()) emptyList() else searchMatch(m, limit)
    }

    /** When no item has every word: the items with the most of them, most first (then newest).
     *  Filler words ("a", "the", "with") don't count. Empty for a query of one real word. */
    fun searchSomeWords(query: String, limit: Int = 500): List<Item> {
        val words = Query.words(query).filter { it !in Query.FILLER }.distinct()
        if (words.size < 2) return emptyList()
        val hits = HashMap<Long, Int>()
        val order = ArrayList<Item>()
        for (w in words) {
            for (it in search(w, limit)) {
                val n = hits[it.id]
                if (n == null) order += it
                hits[it.id] = (n ?: 0) + 1
            }
        }
        return order.sortedWith(compareByDescending<Item> { hits[it.id] }.thenByDescending { it.taken }).take(limit)
    }

    private fun searchMatch(match: String, limit: Int): List<Item> = items(
        "i.id IN (SELECT docid FROM fts WHERE fts MATCH ?)", arrayOf(match), limit,
    )

    /** Items in the order of `ids` (ids no longer in the library are left out). */
    fun itemsById(ids: List<Long>): List<Item> {
        if (ids.isEmpty()) return emptyList()
        val found = HashMap<Long, Item>()
        for (chunk in ids.chunked(500)) {
            r.rawQuery("SELECT $ITEM_COLS FROM visible_items i WHERE i.id IN (${chunk.joinToString(",")})", null)
                .use { c -> while (c.moveToNext()) item(c).let { found[it.id] = it } }
        }
        return ids.mapNotNull { found[it] }
    }

    /** Every analysed item's picture vector, and each analysed video frame's, for search by
     *  meaning. */
    fun vectors(ids: List<Long>? = null): Pair<List<Pair<Long, ByteArray>>, List<Pair<Long, ByteArray>>> {
        val filter = if (ids == null) "" else " AND id IN (${ids.joinToString(",")})"
        val items = ArrayList<Pair<Long, ByteArray>>()
        r.rawQuery("SELECT id, embedding FROM visible_items WHERE ai=$DONE AND length(embedding)>0$filter", null)
            .use { c -> while (c.moveToNext()) items += c.getLong(0) to c.getBlob(1) }
        val frames = ArrayList<Pair<Long, ByteArray>>()
        r.rawQuery("SELECT item, emb FROM frames WHERE item IN (SELECT id FROM visible_items$filter)", null).use { c -> while (c.moveToNext()) frames += c.getLong(0) to c.getBlob(1) }
        return items to frames
    }

    fun withTag(name: String): List<Item> = items("i.id IN (SELECT item FROM tags WHERE name=?)", arrayOf(name))
    fun ofPerson(id: Long): List<Item> = items("i.id IN (SELECT item FROM faces WHERE person=?)", arrayOf(id.toString()))
    fun videos(): List<Item> = items("i.video=1")

    /** Tags that start with (or contain a word starting with) the text typed, most used first. */
    fun suggestTags(prefix: String, limit: Int = 8): List<TagCount> {
        val p = prefix.trim().lowercase()
        if (p.isEmpty()) return emptyList()
        val out = ArrayList<TagCount>()
        r.rawQuery(
            """SELECT t.name, count(DISTINCT t.item) n, max(t.item) FROM tags t
               WHERE t.item IN (SELECT id FROM visible_items) AND (lower(t.name) LIKE ? OR lower(t.name) LIKE ?) AND t.source!='color'
               GROUP BY t.name ORDER BY lower(t.name)=? DESC, n DESC LIMIT $limit""",
            arrayOf("$p%", "% $p%", p),
        ).use { c -> while (c.moveToNext()) out += TagCount(c.getString(0), c.getInt(1), null) }
        return out
    }

    fun topTags(sources: String, limit: Int, exclude: Set<String> = emptySet()): List<TagCount> {
        val out = ArrayList<TagCount>()
        r.rawQuery(
            """SELECT t.name, count(DISTINCT t.item) n FROM tags t WHERE t.item IN (SELECT id FROM visible_items) AND t.source IN ($sources)
               GROUP BY t.name ORDER BY n DESC LIMIT ${limit + exclude.size}""",
            null,
        ).use { c -> while (c.moveToNext()) if (c.getString(0) !in exclude) out += TagCount(c.getString(0), c.getInt(1), null) }
        return out.take(limit).map { it.copy(cover = withTag(it.name).firstOrNull()) }
    }

    fun recentSearches(): List<String> {
        val out = ArrayList<String>()
        r.rawQuery("SELECT q FROM searches ORDER BY at DESC LIMIT 6", null).use { c -> while (c.moveToNext()) out += c.getString(0) }
        return out
    }

    fun rememberSearch(q: String) {
        val t = q.trim()
        if (t.isEmpty()) return
        w.execSQL("INSERT OR REPLACE INTO searches(q, at) VALUES (?, ?)", arrayOf<Any?>(t, System.currentTimeMillis()))
        w.execSQL("DELETE FROM searches WHERE q NOT IN (SELECT q FROM searches ORDER BY at DESC LIMIT 12)")
    }

    fun forgetSearch(q: String) {
        w.execSQL("DELETE FROM searches WHERE q=?", arrayOf<Any?>(q))
    }

    // ---------------------------------------------------------------- people

    fun people(named: Boolean? = null): List<Person> {
        val out = ArrayList<Person>()
        val filter = when (named) { true -> "AND p.name!=''"; false -> "AND p.name=''"; null -> "" }
        r.rawQuery(
            """SELECT p.id, p.name, count(DISTINCT f.item) n,
                      (SELECT f2.id FROM faces f2 WHERE f2.person=p.id AND f2.item IN (SELECT id FROM visible_items) ORDER BY f2.score*min(f2.w,f2.h) DESC LIMIT 1)
               FROM people p JOIN faces f ON f.person=p.id WHERE f.item IN (SELECT id FROM visible_items) $filter
               GROUP BY p.id ORDER BY p.name!='' DESC, n DESC, p.id""",
            null,
        ).use { c ->
            while (c.moveToNext()) out += Person(c.getLong(0), c.getString(1), c.getInt(2), null, null).let { p -> withCover(p, c.getLong(3)) }
        }
        return out
    }

    private fun withCover(p: Person, faceId: Long): Person {
        r.rawQuery(
            "SELECT $ITEM_COLS, f.x, f.y, f.w, f.h FROM faces f JOIN visible_items i ON i.id=f.item WHERE f.id=?",
            arrayOf(faceId.toString()),
        ).use { c ->
            if (!c.moveToFirst()) return p
            return p.copy(cover = item(c), box = floatArrayOf(c.getFloat(7), c.getFloat(8), c.getFloat(9), c.getFloat(10)))
        }
    }

    fun person(id: Long): Person? = people().firstOrNull { it.id == id }

    /** Every face grouped as this person, clearest first. */
    fun facesOf(person: Long): List<Face> {
        val out = ArrayList<Face>()
        r.rawQuery(
            "SELECT $ITEM_COLS, f.x, f.y, f.w, f.h, f.id FROM faces f JOIN visible_items i ON i.id=f.item WHERE f.person=? ORDER BY f.score*min(f.w,f.h) DESC",
            arrayOf(person.toString()),
        ).use { c ->
            while (c.moveToNext()) out += Face(c.getLong(11), item(c), floatArrayOf(c.getFloat(7), c.getFloat(8), c.getFloat(9), c.getFloat(10)))
        }
        return out
    }

    fun suggestPeople(prefix: String): List<Person> {
        val p = prefix.trim().lowercase()
        if (p.isEmpty()) return emptyList()
        return people(named = true).filter { pp -> pp.name.lowercase().split(' ').any { it.startsWith(p) } || pp.name.lowercase().startsWith(p) }.take(5)
    }

    fun renamePerson(id: Long, name: String) {
        peopleChanged()
        tx { d ->
            d.execSQL("UPDATE people SET name=? WHERE id=?", arrayOf<Any?>(name.trim(), id))
            itemsOfPerson(d, id).forEach { refresh(d, it) }
        }
    }

    private fun itemsOfPerson(d: SQLiteDatabase, id: Long): List<Long> {
        val out = ArrayList<Long>()
        d.rawQuery("SELECT DISTINCT item FROM faces WHERE person=?", arrayOf(id.toString())).use { c -> while (c.moveToNext()) out += c.getLong(0) }
        return out
    }

    /** Fold `from` into `into` (the same person). */
    fun mergePeople(into: Long, from: Long) {
        if (into == from) return
        peopleChanged()
        tx { d ->
            val name = d.rawQuery("SELECT name FROM people WHERE id=?", arrayOf(into.toString())).use { if (it.moveToFirst()) it.getString(0) else "" }
            if (name.isEmpty()) {
                d.execSQL("UPDATE people SET name=(SELECT name FROM people WHERE id=?) WHERE id=?", arrayOf<Any?>(from, into))
            }
            val affected = itemsOfPerson(d, from)
            d.execSQL("UPDATE faces SET person=? WHERE person=?", arrayOf<Any?>(into, from))
            d.execSQL("DELETE FROM people WHERE id=?", arrayOf<Any?>(from))
            affected.forEach { refresh(d, it) }
        }
    }

    /** "Not this person": the face gets a person of its own. */
    fun splitFace(faceId: Long) {
        peopleChanged()
        tx { d ->
            val old = d.rawQuery("SELECT person, item FROM faces WHERE id=?", arrayOf(faceId.toString())).use { if (it.moveToFirst()) it.getLong(0) to it.getLong(1) else null } ?: return@tx
            d.execSQL("INSERT INTO people(name) VALUES ('')")
            val id = d.rawQuery("SELECT last_insert_rowid()", null).use { it.moveToFirst(); it.getLong(0) }
            d.execSQL("UPDATE faces SET person=? WHERE id=?", arrayOf<Any?>(id, faceId))
            d.execSQL("INSERT OR IGNORE INTO not_same(a,b) VALUES (?,?)", arrayOf<Any?>(minOf(id, old.first), maxOf(id, old.first)))
            refresh(d, old.second)
        }
    }

    // ---------------------------------------------------------------- your edits

    fun removeTag(item: Long, name: String) {
        tx { d ->
            d.execSQL("INSERT OR IGNORE INTO rejected(item, name) VALUES (?, ?)", arrayOf<Any?>(item, name))
            d.execSQL("DELETE FROM tags WHERE item=? AND name=?", arrayOf<Any?>(item, name))
            refresh(d, item)
        }
    }

    fun addTag(item: Long, name: String) {
        val n = name.trim()
        if (n.isEmpty()) return
        tx { d ->
            d.execSQL("DELETE FROM rejected WHERE item=? AND name=?", arrayOf<Any?>(item, n))
            tag(d, item, n, "user", 1f)
            refresh(d, item)
        }
    }

    fun reset() {
        peopleChanged()
        tx { d ->
            for (t in listOf("tags", "rejected", "ocr", "faces", "frames", "people", "not_same", "fts", "hidden", "searches", "items")) d.execSQL("DELETE FROM $t")
        }
    }

    fun put(d: SQLiteDatabase, table: String, v: ContentValues): Long =
        d.insertWithOnConflict(table, null, v, SQLiteDatabase.CONFLICT_REPLACE)
}
