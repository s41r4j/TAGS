package app.tags.data

/** What the search box understands (the desktop's db::fts_query and scene::synonyms): every
 *  word must match, each as a prefix ("wed" finds wedding); a plural also finds its singular
 *  ("beaches" finds beach) and some words find the tags they mean ("outside" finds outdoors). */
object Query {
    fun synonyms(word: String): List<String> = when (word) {
        "outside", "outdoor", "exterior", "outdoors" -> listOf("outdoors")
        "inside", "indoor", "interior", "indoors" -> listOf("indoors")
        "scenery", "scenic", "location", "locations" -> listOf("place")
        "thing", "things", "product", "products", "item", "items" -> listOf("object")
        "person", "persons", "human", "humans" -> listOf("people", "person")
        "portrait", "portraits" -> listOf("people", "portrait")
        "pets" -> listOf("pet")
        "night", "nighttime" -> listOf("night")
        "landscape", "landscapes" -> listOf("horizontal", "landscape")
        "selfies" -> listOf("selfie")
        "screenshots", "screen", "screens" -> listOf("screenshot")
        "photos", "pictures", "pics", "pic", "images" -> listOf("photo")
        "videos", "clips", "movies" -> listOf("video")
        "receipts", "bill", "bills" -> listOf("receipt")
        "docs", "documents" -> listOf("document")
        else -> emptyList()
    }

    /** Words that say little on their own, left out when looking for photos with some of the words. */
    val FILLER = setOf(
        "a", "an", "the", "of", "in", "on", "at", "by", "with", "and", "or", "to", "from", "for", "my", "our",
        "is", "are", "some", "photo", "photos", "picture", "pictures", "pic", "image", "me", "us",
    )

    /** Words split the way the search index splits them: letters and digits. */
    fun words(q: String): List<String> =
        q.lowercase().split(Regex("[^\\p{L}\\p{N}]+")).filter { it.isNotEmpty() }.take(20)

    /** An FTS4 MATCH expression, or "" when there is nothing to search for. `enhanced`: the
     *  SQLite build parses parentheses (enhanced query syntax); without it OR already binds
     *  tighter than the implied AND, so no parentheses are needed. */
    fun match(q: String, enhanced: Boolean): String = words(q).joinToString(" ") { w ->
        val alts = linkedSetOf(w)
        if (w.length > 4 && w.endsWith("es") && !w.endsWith("ses")) alts += w.dropLast(2)
        if (w.length > 3 && w.endsWith("s") && !w.endsWith("ss")) alts += w.dropLast(1)
        alts += synonyms(w)
        val terms = alts.flatMap { words(it) }.distinct().map { "$it*" }
        when {
            terms.size == 1 -> terms[0]
            enhanced -> terms.joinToString(" OR ", "(", ")")
            else -> terms.joinToString(" OR ")
        }
    }
}
