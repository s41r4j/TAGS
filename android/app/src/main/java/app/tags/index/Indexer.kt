package app.tags.index

import android.content.Context
import android.os.PowerManager
import android.util.Log
import app.tags.TagsApp
import app.tags.ai.Ocr
import app.tags.data.Scanner
import app.tags.hidden.Stego
import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.yield

/** Where indexing is: shown in the library's status card and the notification. */
data class Progress(
    val phase: Phase = Phase.Idle,
    /** Items in the library. */
    val total: Int = 0,
    /** Items still to tag, and pictures still to read. */
    val toTag: Int = 0,
    val toRead: Int = 0,
    /** Done in this run, for the pace. */
    val doneThisRun: Int = 0,
    val startedAt: Long = 0,
    val note: String = "",
    /** Items the hidden-content check hasn't read yet. */
    val toCheck: Int = 0,
) {
    enum class Phase { Idle, Scanning, Tagging, Reading, Checking, Paused, Waiting }
    val busy get() = phase == Phase.Scanning || phase == Phase.Tagging || phase == Phase.Reading || phase == Phase.Checking
}

/** The pipeline: find (MediaStore), then tag and read text, newest pictures first. Tagging
 *  and reading take turns in small batches, so recent photos become searchable by both soon. */
object Indexer {
    private const val TAG = "TagsIndexer"
    private val lock = Mutex()
    private val _progress = MutableStateFlow(Progress())
    val progress: StateFlow<Progress> = _progress.asStateFlow()
    /** Bumped when the library changes, so screens reload. */
    val changes = MutableStateFlow(0L)

    fun set(p: Progress) { _progress.value = p }

    private fun hot(context: Context): Boolean {
        val pm = context.getSystemService(PowerManager::class.java)
        return pm.currentThermalStatus >= PowerManager.THERMAL_STATUS_SEVERE
    }

    /** Run until everything is done or `stopped()` says to stop. Returns true when done. */
    suspend fun run(context: Context, stopped: () -> Boolean): Boolean = lock.withLock {
        val app = TagsApp.get(context)
        val db = app.db
        val engine = app.engine
        try {
            set(_progress.value.copy(phase = Progress.Phase.Scanning, note = ""))
            val r = Scanner(context, db).scan()
            if (r.added + r.changed + r.removed > 0) changes.value++
            if (!app.settings.videoPlacesRead && engine.placeVideos(stopped)) {
                app.settings.videoPlacesRead = true
                changes.value++
            }
            Log.i(TAG, "scan: ${r.total} items, +${r.added} ~${r.changed} -${r.removed}")
            val started = System.currentTimeMillis()
            var done = 0
            var lastChange = 0L
            fun update(phase: Progress.Phase) {
                set(Progress(phase, db.stats().total, db.countAi(), db.countOcr(Ocr.VERSION), done, started))
            }
            while (true) {
                if (stopped()) return@withLock false
                if (app.settings.paused) {
                    set(_progress.value.copy(phase = Progress.Phase.Paused))
                    return@withLock false
                }
                if (hot(context)) {
                    set(_progress.value.copy(phase = Progress.Phase.Waiting, note = "Phone is hot, resting"))
                    return@withLock false
                }
                val tag = db.pendingAi(12)
                val read = db.pendingOcr(Ocr.VERSION, 12)
                if (tag.isEmpty() && read.isEmpty()) break
                if (tag.isNotEmpty()) update(Progress.Phase.Tagging)
                for (p in tag) {
                    if (stopped()) return@withLock false
                    try {
                        engine.analyse(p)
                    } catch (e: Throwable) {
                        if (e is OutOfMemoryError) System.gc()
                        Log.w(TAG, "analyse ${p.uri}: $e")
                        db.fail(p.id, e.message ?: e.javaClass.simpleName)
                    }
                    done++
                    update(Progress.Phase.Tagging)
                    yield()
                }
                if (read.isNotEmpty()) update(Progress.Phase.Reading)
                for (p in read) {
                    if (stopped()) return@withLock false
                    try {
                        engine.read(p)
                    } catch (e: Throwable) {
                        Log.w(TAG, "read ${p.uri}: $e")
                        db.saveOcr(p.id, "", Ocr.VERSION)
                    }
                    update(Progress.Phase.Reading)
                    yield()
                }
                val now = System.currentTimeMillis()
                if (now - lastChange > 4000) { changes.value++; lastChange = now }
            }
            changes.value++
            // Then the hidden-content check, newest first, a few at a time.
            if (app.settings.checkHidden) {
                while (true) {
                    val batch = db.pendingHidden(Stego.VERSION, 8)
                    if (batch.isEmpty()) break
                    for (p in batch) {
                        if (stopped()) return@withLock false
                        if (app.settings.paused || hot(context)) return@withLock false
                        set(Progress(Progress.Phase.Checking, db.stats().total, 0, 0, done, started, toCheck = db.countHidden(Stego.VERSION)))
                        try {
                            val r = Stego.check(context, Uri.parse(p.uri))
                            db.saveHidden(p.id, r.likelihood, r.verdict, Stego.VERSION)
                        } catch (e: Throwable) {
                            // Stopped by WorkManager: not this file's fault, so it isn't noted.
                            if (e is kotlinx.coroutines.CancellationException) throw e
                            if (e is OutOfMemoryError) System.gc()
                            Log.w(TAG, "hidden ${p.uri}: $e")
                            // Noted as checked, so the pass doesn't stall on it; the viewer's
                            // check reads it again.
                            db.saveHidden(p.id, 0.0, "Couldn't be read", Stego.VERSION)
                        }
                        yield()
                    }
                }
                changes.value++
            }
            set(Progress(Progress.Phase.Idle, db.stats().total, 0, 0, done, started))
            true
        } finally {
            engine.release()
            if (_progress.value.busy) set(_progress.value.copy(phase = Progress.Phase.Idle))
        }
    }
}
