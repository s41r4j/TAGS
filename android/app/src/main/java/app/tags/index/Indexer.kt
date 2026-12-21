package app.tags.index

import android.content.Context
import android.os.PowerManager
import android.util.Log
import app.tags.TagsApp
import app.tags.Access
import app.tags.access
import app.tags.ai.Ocr
import app.tags.data.Scanner
import app.tags.hidden.Stego
import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import android.os.Build
import android.os.SystemClock
import kotlinx.coroutines.delay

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

    private val pace = IndexPace()
    private val rescan = java.util.concurrent.atomic.AtomicBoolean()

    fun mediaChanged() { rescan.set(true) }
    @Volatile private var resetting = false

    suspend fun reset(app: TagsApp) {
        resetting = true
        try {
            lock.withLock {
                Scanner.gate.withLock { app.db.reset(); app.db.invalidateLibrary() }
                set(Progress())
                changes.value++
            }
        } finally {
            resetting = false
        }
    }

    /** False only when WorkManager should retry after cooling down. */
    suspend fun run(context: Context, stopped: () -> Boolean): Boolean = lock.withLock {
        val app = TagsApp.get(context)
        if (access(context) == Access.None) return@withLock true
        val db = app.db
        val engine = app.engine
        val pm = context.getSystemService(PowerManager::class.java)
        val guard = WorkGuard(context.filesDir)
        guard.culprit()?.let { (stage, id) ->
            Log.w(TAG, "$stage $id ended the app twice: skipped for now")
            when (stage) {
                "hidden" -> db.saveHidden(id, 0.0, "Couldn't be read", Stego.VERSION)
                else -> db.fail(id, "Stopped the app", ocr = stage == "read")
            }
        }
        var cooling = false
        var workStart: Long? = null
        suspend fun stopBeforeNext(): Boolean {
            if (resetting || stopped()) return true
            if (app.settings.paused) {
                set(_progress.value.copy(phase = Progress.Phase.Paused))
                return true
            }
            workStart?.let { delay(pace.restMs(SystemClock.elapsedRealtime() - it)) }
            if (resetting || stopped() || app.settings.paused) return true
            val now = SystemClock.elapsedRealtime()
            cooling = pace.cooling(now, pm.currentThermalStatus >= PowerManager.THERMAL_STATUS_LIGHT) {
                if (Build.VERSION.SDK_INT >= 30) pm.getThermalHeadroom(10) else Float.NaN
            }
            if (cooling) {
                set(_progress.value.copy(phase = Progress.Phase.Waiting, note = "Letting your phone cool down"))
                changes.value++
                return true
            }
            workStart = now
            return false
        }
        try {
            if (stopBeforeNext()) return@withLock !cooling
            set(_progress.value.copy(phase = Progress.Phase.Scanning, note = ""))
            rescan.set(false)
            val r = Scanner(context, db).scan(::stopBeforeNext) ?: run {
                changes.value++
                return@withLock !cooling
            }
            db.retryDue()
            if (r.added + r.changed + r.removed > 0) changes.value++
            if (!app.settings.videoPlacesRead) {
                if (!engine.placeVideos(::stopBeforeNext)) return@withLock !cooling
                app.settings.videoPlacesRead = true
                changes.value++
            }
            Log.i(TAG, "scan: ${r.total} items, +${r.added} ~${r.changed} -${r.removed}")
            val started = System.currentTimeMillis()
            var done = 0
            var lastChange = 0L
            var total = db.stats().total
            suspend fun refreshMedia(): Boolean {
                if (!rescan.getAndSet(false)) return true
                if (stopBeforeNext()) return false
                set(_progress.value.copy(phase = Progress.Phase.Scanning))
                val scan = Scanner(context, db).scan(::stopBeforeNext) ?: return false
                total = scan.total
                changes.value++
                return true
            }
            var nextUpdate = 0L
            fun update(phase: Progress.Phase) {
                val now = SystemClock.elapsedRealtime()
                if (now < nextUpdate && progress.value.phase == phase) return
                nextUpdate = now + 2000
                if (phase == Progress.Phase.Checking) {
                    set(Progress(phase, total, 0, 0, done, started, toCheck = db.countHidden(Stego.VERSION)))
                } else {
                    set(Progress(phase, total, db.countAi(), db.countOcr(Ocr.VERSION), done, started))
                }
            }
            suspend fun readOne(p: app.tags.data.Db.Pending): Boolean {
                guard.begin("read", p.id)
                try {
                    return engine.read(p, ::stopBeforeNext)
                } catch (e: Throwable) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                    Log.w(TAG, "read ${p.uri}: $e")
                    db.fail(p.id, e.message ?: e.javaClass.simpleName, ocr = true)
                    return true
                } finally {
                    guard.end()
                }
            }
            while (true) {
                if (!refreshMedia()) return@withLock !cooling
                val tag = db.pendingAi(12)
                val read = db.pendingOcr(Ocr.VERSION, 12)
                if (tag.isEmpty() && read.isEmpty()) break
                if (tag.isNotEmpty()) update(Progress.Phase.Tagging)
                for (p in tag) {
                    if (stopBeforeNext()) return@withLock !cooling
                    guard.begin("tag", p.id)
                    try {
                        if (!engine.analyse(p, ::stopBeforeNext)) return@withLock !cooling
                        db.itemChanged(p.id)
                    } catch (e: Throwable) {
                        if (e is kotlinx.coroutines.CancellationException) throw e
                        if (e is OutOfMemoryError) System.gc()
                        engine.discardFaces()
                        Log.w(TAG, "analyse ${p.uri}: $e")
                        db.fail(p.id, e.message ?: e.javaClass.simpleName)
                    } finally {
                        guard.end()
                    }
                    // Finish OCR while this photo's preview and any face detail are reusable.
                    if (!p.video && engine.hasPreview(p.id) && db.needsOcr(p.id, Ocr.VERSION)) {
                        if (stopBeforeNext()) return@withLock !cooling
                        if (!readOne(p)) return@withLock !cooling
                    }
                    done++
                    update(Progress.Phase.Tagging)
                }
                if (read.isNotEmpty()) update(Progress.Phase.Reading)
                for (p in read) {
                    if (!db.needsOcr(p.id, Ocr.VERSION)) continue
                    if (stopBeforeNext()) return@withLock !cooling
                    if (!readOne(p)) return@withLock !cooling
                    update(Progress.Phase.Reading)
                }
                val now = System.currentTimeMillis()
                if (now - lastChange > 4000) { changes.value++; lastChange = now }
            }
            changes.value++
            // Then the hidden-content check, newest first, a few at a time.
            if (app.settings.checkHidden) {
                while (app.settings.checkHidden) {
                    if (rescan.get()) {
                        IndexWorker.start(context, afterCurrent = true)
                        break
                    }
                    val batch = db.pendingHidden(Stego.VERSION, 8)
                    if (batch.isEmpty()) break
                    for (p in batch) {
                        if (stopBeforeNext()) return@withLock !cooling
                        if (!app.settings.checkHidden) break
                        update(Progress.Phase.Checking)
                        guard.begin("hidden", p.id)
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
                        } finally {
                            guard.end()
                        }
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
