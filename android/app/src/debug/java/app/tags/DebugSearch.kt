package app.tags

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import app.tags.index.Indexer
import kotlin.concurrent.thread

/**
 * Debug builds only. `adb shell am broadcast -a app.tags.DEBUG_SEARCH --es q "dog" [--ez meaning true]`
 * logs (tag TagsCheck) the file names the app's search returns, in order:
 * `words "dog" -> a.jpg, b.jpg` or `meaning "dog" near=false -> a.jpg 0.143, ...`.
 */
class DebugSearch : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val q = intent.getStringExtra("q") ?: return
        val meaning = intent.getBooleanExtra("meaning", false)
        val pending = goAsync()
        thread {
            try {
                val app = TagsApp.get(context)
                val names = HashMap<Long, String>()
                app.db.r.rawQuery("SELECT id, name FROM items", null).use { c -> while (c.moveToNext()) names[c.getLong(0)] = c.getString(1) }
                if (meaning) {
                    val m = app.meaning
                    if (m == null) Log.i("TagsCheck", "meaning \"$q\" unavailable")
                    else {
                        val r = m.rank(q, Indexer.changes.value)
                        Log.i("TagsCheck", "meaning \"$q\" near=${r.near} -> " + r.hits.take(10).joinToString { "%s %.3f".format(names[it.id], it.score) })
                    }
                } else {
                    val r = app.db.search(q)
                    Log.i("TagsCheck", "words \"$q\" -> " + r.take(40).joinToString { names[it.id] ?: "?" } + " (${r.size})")
                }
            } catch (e: Throwable) {
                Log.e("TagsCheck", "search \"$q\" failed", e)
            } finally {
                pending.finish()
            }
        }
    }
}
