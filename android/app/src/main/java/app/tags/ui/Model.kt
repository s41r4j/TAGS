package app.tags.ui

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import app.tags.hidden.Stego
import androidx.lifecycle.viewModelScope
import app.tags.TagsApp
import app.tags.data.Item
import app.tags.data.Person
import app.tags.data.Stats
import app.tags.data.TagCount
import app.tags.index.Indexer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

data class Section(val title: String, val items: List<Item>)

/** A ready-made search shown before anything is typed. */
data class Shortcut(val title: String, val query: String, val count: Int, val cover: Item?)

data class Explore(
    val shortcuts: List<Shortcut> = emptyList(),
    val things: List<TagCount> = emptyList(),
    val places: List<TagCount> = emptyList(),
    val recent: List<String> = emptyList(),
)

class Model(app: Application) : AndroidViewModel(app) {
    private val tags = TagsApp.get(app)
    val db = tags.db
    val settings = tags.settings

    var library by mutableStateOf<List<Item>>(emptyList()); private set
    var sections by mutableStateOf<List<Section>>(emptyList()); private set
    var stats by mutableStateOf(Stats(0, 0, 0, 0, 0)); private set
    var people by mutableStateOf<List<Person>>(emptyList()); private set
    var explore by mutableStateOf(Explore()); private set
    var loaded by mutableStateOf(false); private set

    var query by mutableStateOf(""); private set
    var results by mutableStateOf<List<Item>?>(null); private set
    /** Search by meaning is in this APK. */
    val meaningOn: Boolean get() = tags.meaning != null
    /** null: every word, or by meaning when nothing has every word. true/false: chosen. */
    var meaningChoice by mutableStateOf<Boolean?>(null); private set
    /** The results are by meaning (best first), and only near matches. */
    var byMeaning by mutableStateOf(false); private set
    var nearOnly by mutableStateOf(false); private set
    /** No item has every word: these have some of them, most first. */
    var someWords by mutableStateOf(false); private set
    var searching by mutableStateOf(false); private set
    private var searchSeq = 0
    var suggestTags by mutableStateOf<List<TagCount>>(emptyList()); private set
    var suggestPeople by mutableStateOf<List<Person>>(emptyList()); private set
    private var searchJob: Job? = null

    init {
        reload()
        viewModelScope.launch {
            @OptIn(FlowPreview::class)
            Indexer.changes.debounce(600).collect { reload() }
        }
    }

    fun reload() {
        viewModelScope.launch {
            val all = withContext(Dispatchers.IO) { db.library() }
            library = all
            sections = withContext(Dispatchers.Default) { months(all) }
            stats = withContext(Dispatchers.IO) { db.stats() }
            people = withContext(Dispatchers.IO) { db.people() }
            explore = withContext(Dispatchers.IO) { explore() }
            loaded = true
            if (query.isNotBlank()) search(query, remember = false)
        }
    }

    private fun months(items: List<Item>): List<Section> {
        val cal = Calendar.getInstance()
        val nowYear = cal.get(Calendar.YEAR)
        val fmtYear = SimpleDateFormat("MMMM", Locale.getDefault())
        val fmtOld = SimpleDateFormat("MMMM yyyy", Locale.getDefault())
        val out = ArrayList<Section>()
        var key = -1
        var bucket = ArrayList<Item>()
        var title = ""
        for (it in items) {
            cal.timeInMillis = it.taken
            val k = cal.get(Calendar.YEAR) * 12 + cal.get(Calendar.MONTH)
            if (k != key) {
                if (bucket.isNotEmpty()) out += Section(title, bucket)
                bucket = ArrayList()
                key = k
                title = if (it.taken <= 0) "Undated" else if (cal.get(Calendar.YEAR) == nowYear) fmtYear.format(Date(it.taken)) else fmtOld.format(Date(it.taken))
            }
            bucket += it
        }
        if (bucket.isNotEmpty()) out += Section(title, bucket)
        return out
    }

    private fun explore(): Explore {
        val candidates = listOf(
            "Screenshots" to "screenshot", "Documents" to "document", "Receipts" to "receipt",
            "Selfies" to "selfie", "People" to "people", "Food" to "food", "Pets" to "pet",
            "Nature" to "nature", "Sky" to "sky", "Night" to "night time", "Vehicles" to "vehicle",
            "Celebrations" to "celebration", "Art" to "artwork", "Text" to "text",
        )
        val found = candidates.map { (title, tag) -> Triple(title, tag, db.withTag(tag)) }.toMutableList()
        val videos = db.videos()
        found += Triple("Videos", "video", videos)
        val groups = found.filter { it.third.isNotEmpty() }
        // A different cover on each card where there is one (a receipt is also a document):
        // the smallest groups choose first, as they have the fewest to choose from.
        val used = HashSet<Long>()
        val covers = HashMap<String, Item>()
        for ((title, _, items) in groups.sortedBy { it.third.size }) {
            covers[title] = (items.firstOrNull { it.id !in used } ?: items.first()).also { used += it.id }
        }
        val shortcuts = groups.map { (title, tag, items) -> Shortcut(title, tag, items.size, covers.getValue(title)) }
        val skip = setOf("people", "person", "screenshot", "document", "food", "pet", "selfie", "text")
        return Explore(
            shortcuts = shortcuts,
            things = db.topTags("'ai','detail'", 24, skip),
            places = db.topTags("'place'", 12),
            recent = db.recentSearches(),
        )
    }

    /** Search as you type: suggestions at once, results after a short pause. */
    fun type(q: String) {
        if (q.trim() != query.trim()) meaningChoice = null
        query = q
        searchJob?.cancel()
        if (q.isBlank()) {
            results = null; suggestTags = emptyList(); suggestPeople = emptyList()
            return
        }
        searchJob = viewModelScope.launch {
            val last = q.trim().split(Regex("\\s+")).last()
            suggestTags = withContext(Dispatchers.IO) { db.suggestTags(q.trim()).ifEmpty { db.suggestTags(last) } }
            suggestPeople = withContext(Dispatchers.IO) { db.suggestPeople(last) }
            delay(160)
            search(q, remember = false)
        }
    }

    fun search(q: String, remember: Boolean = true) {
        query = q
        val seq = ++searchSeq
        val choice = meaningChoice
        viewModelScope.launch {
            if (q.trim().equals("hidden:yes", ignoreCase = true)) {
                // What the hidden-content check flagged.
                val flagged = withContext(Dispatchers.IO) { db.flagged(Stego.VERSION) }
                if (seq != searchSeq) return@launch
                results = flagged; byMeaning = false; nearOnly = false; someWords = false
                return@launch
            }
            val words = withContext(Dispatchers.IO) {
                if (remember) db.rememberSearch(q)
                db.search(q)
            }
            val meaning = tags.meaning
            val wantMeaning = meaning != null && (choice == true || (choice == null && words.isEmpty()))
            if (!wantMeaning) {
                val some = if (words.isEmpty()) withContext(Dispatchers.IO) { db.searchSomeWords(q) } else emptyList()
                if (seq != searchSeq) return@launch
                results = words.ifEmpty { some }; byMeaning = false; nearOnly = false; someWords = some.isNotEmpty()
            } else {
                searching = true
                val r = runCatching {
                    withContext(Dispatchers.Default) {
                        val ranked = meaning!!.rank(q, Indexer.changes.value)
                        ranked to db.itemsById(ranked.hits.map { it.id })
                    }
                }
                if (seq != searchSeq) return@launch
                searching = false
                someWords = false
                r.onSuccess { (ranked, items) -> results = items; byMeaning = true; nearOnly = ranked.near }
                    .onFailure { android.util.Log.w("TagsSearch", "By meaning", it); results = words; byMeaning = false; nearOnly = false }
            }
            if (remember) explore = explore.copy(recent = withContext(Dispatchers.IO) { db.recentSearches() })
        }
    }

    /** Every word (false) or by meaning (true) for the current search. */
    fun chooseMeaning(on: Boolean) {
        meaningChoice = on
        search(query, remember = false)
    }

    fun forgetSearch(q: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { db.forgetSearch(q) }
            explore = explore.copy(recent = withContext(Dispatchers.IO) { db.recentSearches() })
        }
    }

    fun clearSearch() = type("")

    suspend fun withTag(name: String): List<Item> = withContext(Dispatchers.IO) { db.withTag(name) }
    suspend fun ofPerson(id: Long): List<Item> = withContext(Dispatchers.IO) { db.ofPerson(id) }
    suspend fun facesOf(id: Long): List<app.tags.data.Face> = withContext(Dispatchers.IO) { db.facesOf(id) }

    /** "Not this person": the face becomes someone of its own. */
    fun splitFace(faceId: Long) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { db.splitFace(faceId) }
            Indexer.changes.value++
        }
    }
    suspend fun videos(): List<Item> = withContext(Dispatchers.IO) { db.videos() }

    fun renamePerson(id: Long, name: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { db.renamePerson(id, name) }
            Indexer.changes.value++
        }
    }

    fun mergePeople(into: Long, from: Long) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { db.mergePeople(into, from) }
            Indexer.changes.value++
        }
    }

    fun edited() {
        Indexer.changes.value++
    }
}
