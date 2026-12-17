package app.tags.ai

import ai.onnxruntime.OrtSession
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.MediaStore
import androidx.exifinterface.media.ExifInterface
import app.tags.data.Db
import org.json.JSONObject
import kotlin.math.max

/** Runs the on-device models over one item and stores what they find. Models load on first
 *  use and are released by `release()` when the indexer goes idle. */
class Engine(private val context: Context, private val db: Db) {
    companion object {
        /** Bump to analyse everything again. */
        const val VERSION = 1
        /** Longest side of the working copy the models and colours see. */
        const val WORK_SIDE = 1024
        /** Longest side decoded: a 12 MP phone photo (4032 × 3024) is read whole, like on a
         *  computer; larger pictures are reduced to this. */
        const val FULL_SIDE = 4096
        /** Smaller than this on either side, a picture gets colour tags only. */
        const val MIN_SIDE = 32
        const val FACE_THRESHOLD = 0.38f
        const val SAME_PICTURE = 0.45f
        const val STRONG = 0.55f
    }

    val vocab: Vocab by lazy { Vocab.load(context) }
    private val scene: Scene by lazy { Scene.load(context, vocab) }
    private val places: Places by lazy { Places.load(context) }
    private var vision: OrtSession? = null
    private var faces: FacePipeline? = null
    private var detector: OrtSession? = null
    private var recognizer: OrtSession? = null
    private var ocr: Ocr? = null
    private var ocrSessions: List<OrtSession> = emptyList()
    private var faceIndex: FaceIndex? = null

    @Synchronized
    fun release() {
        Ort.close(vision); vision = null
        Ort.close(detector); Ort.close(recognizer); detector = null; recognizer = null; faces = null
        ocrSessions.forEach { Ort.close(it) }; ocrSessions = emptyList(); ocr = null
        faceIndex = null
    }

    private fun visionSession(): OrtSession = vision ?: Ort.session(context, "models/vision.ort").also { vision = it }

    private fun facePipeline(): FacePipeline = faces ?: run {
        val d = Ort.session(context, "models/yunet.ort")
        val r = Ort.session(context, "models/sface.ort")
        detector = d; recognizer = r
        FacePipeline(d, r).also { faces = it }
    }

    fun reader(): Ocr = ocr ?: run {
        val dict = JSONObject(context.assets.open("ocr_dict.json").use { it.readBytes().decodeToString() }).getJSONArray("chars")
        val chars = List(dict.length()) { dict.getString(it) }
        val d = Ort.session(context, "models/ocr_det.ort")
        val r = Ort.session(context, "models/ocr_rec.ort")
        ocrSessions = listOf(d, r)
        Ocr(d, r, chars).also { ocr = it }
    }

    // ------------------------------------------------------------------ decoding

    fun decode(uri: Uri, side: Int): Bitmap {
        val src = ImageDecoder.createSource(context.contentResolver, uri)
        return ImageDecoder.decodeBitmap(src) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.isMutableRequired = false
            val w = info.size.width; val h = info.size.height
            val m = max(w, h)
            if (m > side) {
                val s = side.toDouble() / m
                decoder.setTargetSize(max(1, (w * s).toInt()), max(1, (h * s).toInt()))
            }
        }.let { if (it.config != Bitmap.Config.ARGB_8888) it.copy(Bitmap.Config.ARGB_8888, false) else it }
    }

    /** A few frames of a video and their moments in seconds. */
    private fun frames(uri: Uri, durationMs: Long): List<Pair<Double, Bitmap>> {
        val m = MediaMetadataRetriever()
        try {
            m.setDataSource(context, uri)
            val d = durationMs.takeIf { it > 0 } ?: (m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L)
            val at = if (d > 3000) listOf(0.15, 0.5, 0.85) else listOf(0.5)
            return at.mapNotNull { f ->
                runCatching {
                    m.getScaledFrameAtTime((d * f * 1000).toLong(), MediaMetadataRetriever.OPTION_CLOSEST_SYNC, FULL_SIDE, FULL_SIDE)
                }.getOrNull()?.let { if (it.config != Bitmap.Config.ARGB_8888) it.copy(Bitmap.Config.ARGB_8888, false) else it }
                    ?.let { d * f / 1000.0 to it }
            }
        } finally {
            m.release()
        }
    }

    /** Where and when, from the file itself. `taken` (ms) is the capture time: MediaStore
     *  leaves it empty for photos whose EXIF has no time zone, which is most of them. */
    private class Exif(val lat: Double?, val lon: Double?, val hour: Int?, val taken: Long? = null)

    private fun plausible(t: Long?): Long? =
        t?.takeIf { it > 31_536_000_000L && it < System.currentTimeMillis() + 86_400_000L * 2 }

    /** EXIF "2019:07:14 10:30:00", in its own time zone ("+05:30") if given, else the phone's. */
    private fun exifTime(dt: String?, offset: String?): Long? {
        if (dt == null || !Regex("\\d{4}:\\d{2}:\\d{2} \\d{2}:\\d{2}:\\d{2}.*").matches(dt.trim())) return null
        val f = java.text.SimpleDateFormat("yyyy:MM:dd HH:mm:ss", java.util.Locale.US)
        f.timeZone = offset?.trim()?.takeIf { Regex("[+-]\\d{2}:\\d{2}").matches(it) }?.let { java.util.TimeZone.getTimeZone("GMT$it") }
            ?: java.util.TimeZone.getDefault()
        f.isLenient = false
        return plausible(runCatching { f.parse(dt.trim().take(19))?.time }.getOrNull())
    }

    private fun exif(uri: Uri, video: Boolean): Exif {
        // Android hides where a photo or video was taken unless the original is asked for.
        val canLocate = context.checkSelfPermission(android.Manifest.permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED
        val u = if (canLocate) runCatching { MediaStore.setRequireOriginal(uri) }.getOrDefault(uri) else uri
        if (video) {
            return runCatching {
                val m = MediaMetadataRetriever()
                try {
                    m.setDataSource(context, u)
                    val loc = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_LOCATION)
                    val g = loc?.let { Regex("([+-]\\d+\\.?\\d*)([+-]\\d+\\.?\\d*)").find(it) }
                    // "20190714T103000.000Z" (UTC)
                    val taken = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DATE)?.let { d ->
                        val f = java.text.SimpleDateFormat("yyyyMMdd'T'HHmmss", java.util.Locale.US)
                        f.timeZone = java.util.TimeZone.getTimeZone("UTC")
                        runCatching { f.parse(d.take(15))?.time }.getOrNull()
                    }
                    Exif(g?.groupValues?.get(1)?.toDoubleOrNull(), g?.groupValues?.get(2)?.toDoubleOrNull(), null, plausible(taken))
                } finally { m.release() }
            }.getOrDefault(Exif(null, null, null))
        }
        return runCatching {
            context.contentResolver.openInputStream(u)!!.use { s ->
                val e = ExifInterface(s)
                val ll = e.latLong
                val original = e.getAttribute(ExifInterface.TAG_DATETIME_ORIGINAL)
                val dt = original ?: e.getAttribute(ExifInterface.TAG_DATETIME_DIGITIZED) ?: e.getAttribute(ExifInterface.TAG_DATETIME)
                val offset = if (original != null) e.getAttribute(ExifInterface.TAG_OFFSET_TIME_ORIGINAL) ?: e.getAttribute(ExifInterface.TAG_OFFSET_TIME)
                    else e.getAttribute(ExifInterface.TAG_OFFSET_TIME)
                val hour = dt?.let { Regex("\\d{4}:\\d{2}:\\d{2} (\\d{2}):").find(it)?.groupValues?.get(1)?.toIntOrNull() }
                Exif(ll?.get(0), ll?.get(1), hour?.takeIf { it in 0..23 }, exifTime(dt, offset))
            }
        }.getOrDefault(Exif(null, null, null))
    }

    // ------------------------------------------------------------------ analysis

    private class Frame(val embedding: FloatArray, val labels: List<Pair<String, Float>>, val faces: List<FoundFace>, val faceCount: Int)

    private fun frame(full: Pixels): Pair<Frame, List<Pair<String, Float>>> {
        val work = Resample.workingCopy(full, WORK_SIDE)
        val input = Img.nchw(Resample.resize(work, 224, 224), bgr = false, norm = true)
        val v = Ort.tensor(input, 1, 3, 224, 224).use { t ->
            visionSession().run(mapOf("pixel_values" to t)).use { r -> Tagging.unit(Ort.floats(r.get(0))) }
        }
        val scores = vocab.labels.indices.map { i -> Score(vocab.labels[i], Tagging.dot(v, vocab.vectors[i]), vocab.means[i]) }
        val (found, count) = facePipeline().find(full, work)
        val colors = Colors.names(Resample.resize(work, 96, 96))
        val evidence = Evidence(faces = count, colorful = Colors.vivid(colors) >= 3)
        return Frame(v, Tagging.select(scores, evidence, vocab), found, count) to colors
    }

    /** Analyse one item and store tags, faces, colours, scene and place. */
    fun analyse(p: Db.Pending) {
        val uri = Uri.parse(p.uri)
        val pictures: List<Pair<Double, Bitmap>> = if (p.video) frames(uri, p.duration) else listOf(0.0 to decode(uri, FULL_SIDE))
        if (pictures.isEmpty()) throw IllegalStateException("No frames could be read")
        val first = pictures[0].second
        if (minOf(first.width, first.height) < MIN_SIDE) {
            // An icon or a few pixels: the models would describe noise ("red umbrella" for a red
            // square). Colours only, and no vector, so search by meaning leaves it out.
            val colors = Colors.names(Resample.resize(Pixels.of(first), 96, 96))
            pictures.forEach { it.second.recycle() }
            db.tx { d ->
                d.execSQL("DELETE FROM tags WHERE item=? AND source IN ('ai','scene','detail','color','place')", arrayOf<Any?>(p.id))
                d.execSQL("DELETE FROM faces WHERE item=?", arrayOf<Any?>(p.id))
                d.execSQL("DELETE FROM frames WHERE item=?", arrayOf<Any?>(p.id))
                for ((name, share) in colors) db.tag(d, p.id, name, "color", share)
                d.execSQL(
                    "UPDATE items SET ai=?, ai_v=?, embedding=NULL, colors=?, error='' WHERE id=?",
                    arrayOf<Any?>(Db.DONE, VERSION, colors.joinToString(",") { it.first }, p.id),
                )
                db.refresh(d, p.id)
            }
            return
        }
        val results = ArrayList<Frame>()
        var colors: List<Pair<String, Float>> = emptyList()
        for ((i, moment) in pictures.withIndex()) {
            val pic = moment.second
            val px = Pixels.of(pic)
            pic.recycle()
            val (f, c) = frame(px)
            if (i == 0) colors = c
            results += f
        }
        val ex = exif(uri, p.video)
        val avg = FloatArray(results[0].embedding.size)
        for (r in results) for (k in avg.indices) avg[k] += r.embedding[k]
        val packed = Tagging.compact(avg)
        val index = faceIndex ?: FaceIndex(ArrayList(), ArrayList(), ArrayList(), ArrayList()).also { faceIndex = it }
        index.refreshNames(db)

        db.tx { d ->
            val id = p.id
            d.execSQL("DELETE FROM tags WHERE item=? AND source IN ('ai','scene','detail','color','place')", arrayOf<Any?>(id))
            d.execSQL("DELETE FROM faces WHERE item=?", arrayOf<Any?>(id))
            d.execSQL("DELETE FROM frames WHERE item=?", arrayOf<Any?>(id))
            if (p.video && results.size > 1) {
                for ((k, r) in results.withIndex()) {
                    d.execSQL("INSERT INTO frames(item, t, emb) VALUES (?,?,?)", arrayOf<Any?>(id, pictures[k].first, Tagging.compact(r.embedding)))
                }
            }
            index.forgetItem(id)
            for ((name, share) in colors) db.tag(d, id, name, "color", share)
            var anyFaces = false
            for (r in results) {
                for ((l, s) in r.labels) db.tag(d, id, l, "ai", s)
                anyFaces = anyFaces || r.faceCount > 0
                for (f in r.faces) index.add(d, id, f)
            }
            if (anyFaces) db.tag(d, id, "people", "ai", 1f)
            val tags = db.tagsOf(d, id, "'ai','user'")
            val persons = d.rawQuery("SELECT count(DISTINCT person) FROM faces WHERE item=?", arrayOf(id.toString())).use { it.moveToFirst(); it.getInt(0) }
            val w = if (p.width > 0) p.width else 0
            val h = if (p.height > 0) p.height else 0
            val facts = scene.decide(packed, w, h, persons, tags, ex.hour)
            val graphic = if (facts.photo == false && "screenshot" !in tags) "graphic" else null
            for (t in listOfNotNull(facts.io, facts.subject, facts.shape, facts.people, facts.time, graphic)) db.tag(d, id, t, "scene", 1f)
            val people = persons > 0 || "person" in tags || "people" in tags
            if (facts.photo != false && people) {
                for ((name, conf) in scene.details(Tagging.unitOf(packed), tags)) {
                    if (name !in tags) db.tag(d, id, name, "detail", conf)
                    for (parent in vocab.parentsOf(name)) if (parent !in tags) db.tag(d, id, parent, "detail", conf)
                }
            }
            if (ex.lat != null && ex.lon != null) {
                places.nearest(ex.lat, ex.lon)?.let { pl ->
                    for (n in listOf(pl.name, pl.region, pl.country)) if (n.isNotEmpty()) db.tag(d, id, n, "place", 1f)
                }
            }
            d.execSQL(
                "UPDATE items SET ai=?, ai_v=?, embedding=?, colors=?, lat=?, lon=?, taken=COALESCE(?, taken), error='' WHERE id=?",
                arrayOf<Any?>(Db.DONE, VERSION, packed, colors.joinToString(",") { it.first }, ex.lat, ex.lon, ex.taken, id),
            )
            db.refresh(d, id)
        }
    }

    /** Where and when for videos already analysed without them (before 0.0.5 Android hid a
     *  video's place from Tags). True when every video was looked at. */
    fun placeVideos(stopped: () -> Boolean): Boolean {
        val todo = db.r.rawQuery("SELECT id, uri FROM items WHERE video=1 AND ai=${Db.DONE} AND lat IS NULL", null).use { c ->
            buildList { while (c.moveToNext()) add(c.getLong(0) to c.getString(1)) }
        }
        for ((id, uri) in todo) {
            if (stopped()) return false
            val ex = exif(Uri.parse(uri), true)
            if (ex.lat == null || ex.lon == null) continue
            db.tx { d ->
                places.nearest(ex.lat, ex.lon)?.let { pl ->
                    for (n in listOf(pl.name, pl.region, pl.country)) if (n.isNotEmpty()) db.tag(d, id, n, "place", 1f)
                }
                d.execSQL("UPDATE items SET lat=?, lon=?, taken=COALESCE(?, taken) WHERE id=?", arrayOf<Any?>(ex.lat, ex.lon, ex.taken, id))
                db.refresh(d, id)
            }
        }
        return true
    }

    /** Read the words in one picture and store them. */
    fun read(p: Db.Pending) {
        val lines = runCatching {
            val bmp = decode(Uri.parse(p.uri), FULL_SIDE)
            val px = Pixels.of(bmp)
            bmp.recycle()
            reader().read(px)
        }.getOrDefault(emptyList())
        db.saveOcr(p.id, lines.joinToString("\n"), Ocr.VERSION)
    }

    /** Every stored face, for grouping new ones by who they look like (the desktop's
     *  db::face_cluster): a face joins the person with the most similar face, if similar
     *  enough; else it starts a new person. Named people win ties. */
    private class FaceIndex(
        val ids: ArrayList<Long>, val persons: ArrayList<Long>, val items: ArrayList<Long>, val embs: ArrayList<ByteArray>,
    ) {
        var named: Set<Long> = emptySet()
        var stamp = -1L

        companion object {
            fun load(db: Db): FaceIndex {
                val a = ArrayList<Long>(); val b = ArrayList<Long>(); val c = ArrayList<Long>(); val e = ArrayList<ByteArray>()
                db.r.rawQuery("SELECT id, person, item, emb FROM faces WHERE person IS NOT NULL", null).use { cur ->
                    while (cur.moveToNext()) { a += cur.getLong(0); b += cur.getLong(1); c += cur.getLong(2); e += cur.getBlob(3) }
                }
                return FaceIndex(a, b, c, e)
            }
        }

        fun refreshNames(db: Db) {
            if (stamp == db.peopleStamp) return
            // People were renamed, merged or split: reload who each face belongs to.
            val fresh = load(db)
            ids.clear(); ids.addAll(fresh.ids); persons.clear(); persons.addAll(fresh.persons)
            items.clear(); items.addAll(fresh.items); embs.clear(); embs.addAll(fresh.embs)
            val n = HashSet<Long>()
            db.r.rawQuery("SELECT id FROM people WHERE name!=''", null).use { c -> while (c.moveToNext()) n += c.getLong(0) }
            named = n
            stamp = db.peopleStamp
        }

        fun forgetItem(item: Long) {
            var i = 0
            while (i < items.size) {
                if (items[i] == item) { ids.removeAt(i); persons.removeAt(i); items.removeAt(i); embs.removeAt(i) } else i++
            }
        }

        fun add(d: android.database.sqlite.SQLiteDatabase, item: Long, f: FoundFace) {
            val emb = Tagging.compact(f.embedding)
            // person -> (closest face elsewhere, closest face in this picture)
            val other = HashMap<Long, Float>(); val same = HashMap<Long, Float>()
            for (i in embs.indices) {
                val sim = Tagging.cosine(embs[i], emb)
                val map = if (items[i] == item) same else other
                val p = persons[i]
                if (sim > (map[p] ?: -1f)) map[p] = sim
            }
            var pick = -1L; var bestNamed = false; var bestSim = -2f
            for (p in other.keys + same.keys) {
                val o = other[p] ?: -1f; val s = same[p] ?: -1f
                val inPicture = s > -1f
                val sim = max(o, s)
                if (!(sim >= FACE_THRESHOLD && (!inPicture || s >= SAME_PICTURE || o >= STRONG))) continue
                val isNamed = p in named
                if (pick < 0 || (isNamed && !bestNamed) || (isNamed == bestNamed && sim > bestSim)) {
                    pick = p; bestNamed = isNamed; bestSim = sim
                }
            }
            if (pick < 0) {
                d.execSQL("INSERT INTO people(name) VALUES ('')")
                pick = d.rawQuery("SELECT last_insert_rowid()", null).use { it.moveToFirst(); it.getLong(0) }
            }
            val b = f.box
            d.execSQL(
                "INSERT INTO faces(item, person, x, y, w, h, emb, score) VALUES (?,?,?,?,?,?,?,?)",
                arrayOf<Any?>(item, pick, b[0], b[1], b[2], b[3], emb, f.score),
            )
            val fid = d.rawQuery("SELECT last_insert_rowid()", null).use { it.moveToFirst(); it.getLong(0) }
            ids += fid; persons += pick; items += item; embs += emb
        }
    }
}
