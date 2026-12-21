package app.tags

import android.app.Activity
import android.app.Instrumentation
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import app.tags.ai.Ocr
import app.tags.data.Db
import app.tags.data.Scanner
import kotlinx.coroutines.runBlocking

/** Model parity on an empty, disposable emulator. No WorkManager jobs or scheduled rests.
 *  This is for correctness comparisons only. Never use it to estimate battery life. */
class FixtureRunner : Instrumentation() {
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        start()
    }

    override fun onStart() {
        val report = Bundle()
        try {
            check(Build.HARDWARE in setOf("ranchu", "goldfish")) { "Requires an emulator" }
            val app = TagsApp.get(targetContext)
            val db = app.db
            check(db.known().isEmpty()) { "Requires an empty test index" }
            val power = app.getSystemService(PowerManager::class.java)
            val stop: suspend () -> Boolean = { power.currentThermalStatus >= PowerManager.THERMAL_STATUS_LIGHT }
            runBlocking {
                val scan = checkNotNull(Scanner(app, db).scan(stop))
                check(scan.total in 1..200) { "Expected only the test fixtures" }
                val engine = app.engine
                try {
                    for (p in db.pendingAi(200)) {
                        check(!stop())
                        try {
                            check(engine.analyse(p, stop))
                            db.itemChanged(p.id)
                        } catch (e: Exception) {
                            engine.discardFaces()
                            db.fail(p.id, e.toString())
                            continue
                        }
                        if (!p.video) {
                            check(!stop())
                            try {
                                check(engine.read(p, stop))
                            } catch (e: Exception) {
                                db.fail(p.id, e.toString(), ocr = true)
                            }
                        }
                    }
                } finally {
                    engine.release()
                }
                report.putInt("items", scan.total)
                report.putInt("failed", db.items("ai=${Db.FAILED} OR ocr_v<0").size)
            }
            finish(Activity.RESULT_OK, report)
        } catch (e: Throwable) {
            report.putString("failure", e.stackTraceToString())
            finish(Activity.RESULT_CANCELED, report)
        }
    }
}
