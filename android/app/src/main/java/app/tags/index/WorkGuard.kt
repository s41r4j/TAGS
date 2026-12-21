package app.tags.index

import java.io.File

/** Remembers which item is being worked on, in a small file, so one that takes the whole app
 *  down (a crash in native code, or too much memory) can't do so again and again: work starts
 *  with the newest item, so it would come first after every restart. */
internal class WorkGuard(dir: File) {
    private val working = File(dir, "index-working")
    private val suspect = File(dir, "index-suspect")

    fun begin(stage: String, id: Long) { runCatching { working.writeText("$stage $id") } }
    fun end() { working.delete() }

    /** The (stage, item) the app died on twice in a row, or null. Once is forgiven: Android
     *  also ends apps for reasons that have nothing to do with the item. */
    fun culprit(): Pair<String, Long>? {
        val last = runCatching { working.readText() }.getOrNull() ?: return null
        working.delete()
        val again = runCatching { suspect.readText() }.getOrNull() == last
        runCatching { suspect.writeText(last) }
        if (!again) return null
        val id = last.substringAfter(' ').toLongOrNull() ?: return null
        return last.substringBefore(' ') to id
    }
}
