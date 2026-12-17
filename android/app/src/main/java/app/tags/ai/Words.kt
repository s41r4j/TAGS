package app.tags.ai

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * SigLIP 2's tokenizer (Gemma's): words to the numbers the text model reads. A port of what the
 * Hugging Face `tokenizers` library does with this tokenizer's settings, read from the compact
 * tokenizer.bin that scripts/android_assets.py writes, and checked against the library in the
 * unit tests (tokens.json):
 *
 * 1. The tokenizer's own markers ("<mask>", "<unused3>"...) are cut out of the text first and
 *    become their numbers directly (leftmost, longest).
 * 2. In the rest, every space becomes "▁"; the whole stretch is one word.
 * 3. Each character is a token if the vocabulary has it, otherwise its UTF-8 bytes are
 *    ("<0x0A>"), otherwise it is unknown (unknowns in a row become one).
 * 4. Neighbouring tokens are merged by the merge list, the earliest merge first (the leftmost
 *    when the same merge applies twice), until none applies.
 */
class Words(buf: ByteBuffer) {
    private val chars = HashMap<Int, Int>()          // code point -> token
    private val bytes = IntArray(256) { -1 }          // byte -> "<0xXX>" token
    private val rankOf: LongIntMap                    // (left, right) -> merge rank
    private val merged: IntArray                      // merge rank -> resulting token
    private val added: Map<Char, List<Pair<String, Int>>>
    val unk: Int
    val eos: Int
    val pad: Int
    val size: Int

    init {
        val b = buf.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        val magic = ByteArray(4).also { b.get(it) }
        require(String(magic, Charsets.US_ASCII) == "TKN1") { "Not a tokenizer file" }
        size = b.int
        val scratch = ByteArray(1024)
        for (id in 0 until size) {
            val n = b.short.toInt() and 0xffff
            val raw = if (n <= scratch.size) scratch else ByteArray(n)
            b.get(raw, 0, n)
            // Only single characters and byte tokens are looked up; merges give the rest.
            if (n <= 4) {
                val s = String(raw, 0, n, Charsets.UTF_8)
                if (s.codePointCount(0, s.length) == 1) chars[s.codePointAt(0)] = id
            }
            if (n == 6 && raw[0] == '<'.code.toByte() && raw[1] == '0'.code.toByte() && raw[2] == 'x'.code.toByte() && raw[5] == '>'.code.toByte()) {
                String(raw, 3, 2, Charsets.US_ASCII).toIntOrNull(16)?.let { bytes[it] = id }
            }
        }
        val m = b.int
        rankOf = LongIntMap(m)
        merged = IntArray(m)
        for (r in 0 until m) {
            val l = b.int; val rt = b.int; val res = b.int
            if (rankOf.get(key(l, rt)) < 0) rankOf.put(key(l, rt), r)
            merged[r] = res
        }
        val na = b.int
        val list = ArrayList<Pair<String, Int>>()
        repeat(na) {
            val id = b.int
            val n = b.short.toInt() and 0xffff
            val raw = ByteArray(n).also { b.get(it) }
            list += String(raw, Charsets.UTF_8) to id
        }
        // Longest first, so the first match at a position is the longest one.
        added = list.filter { it.first.isNotEmpty() }.sortedByDescending { it.first.length }.groupBy { it.first[0] }
        unk = b.int; eos = b.int; pad = b.int
    }

    private fun key(l: Int, r: Int): Long = (l.toLong() shl 32) or (r.toLong() and 0xffffffffL)

    /** The tokens of `text`, without the end marker. */
    fun encode(text: String): List<Int> {
        val out = ArrayList<Int>()
        var start = 0
        var i = 0
        while (i < text.length) {
            val hit = added[text[i]]?.firstOrNull { text.startsWith(it.first, i) }
            if (hit != null) {
                if (i > start) bpe(text.substring(start, i), out)
                out += hit.second
                i += hit.first.length
                start = i
            } else {
                i++
            }
        }
        if (start < text.length) bpe(text.substring(start), out)
        return out
    }

    private fun bpe(piece: String, out: MutableList<Int>) {
        val s = piece.replace(' ', '▁')
        val sym = ArrayList<Int>(s.length)
        var lastUnk = false
        var k = 0
        while (k < s.length) {
            val cp = s.codePointAt(k)
            k += Character.charCount(cp)
            val id = chars[cp]
            if (id != null) {
                sym += id; lastUnk = false; continue
            }
            val utf8 = String(Character.toChars(cp)).toByteArray(Charsets.UTF_8)
            val ids = utf8.map { bytes[it.toInt() and 0xff] }
            if (ids.all { it >= 0 }) {
                sym.addAll(ids); lastUnk = false
            } else if (!lastUnk) {
                sym += unk; lastUnk = true
            }
        }
        while (sym.size > 1) {
            var best = Int.MAX_VALUE
            var at = -1
            for (j in 0 until sym.size - 1) {
                val r = rankOf.get(key(sym[j], sym[j + 1]))
                if (r in 0 until best) { best = r; at = j }
            }
            if (at < 0) break
            sym[at] = merged[best]
            sym.removeAt(at + 1)
        }
        out.addAll(sym)
    }

    /** The model's input, as the desktop makes it (src/meaning.rs): the tokens padded to 64,
     *  the first 63 of those, then the end marker, which so sits after the padding. */
    fun ids(text: String, length: Int = 64): IntArray {
        val t = encode(text)
        return IntArray(length) { if (it == length - 1) eos else if (it < t.size) t[it] else pad }
    }
}

/** A Long → Int map in two arrays (half a million merges as boxed HashMap entries would take
 *  tens of megabytes). -1 means absent. */
class LongIntMap(expected: Int) {
    private val cap = Integer.highestOneBit(maxOf(16, expected * 2 - 1)) shl 1
    private val keys = LongArray(cap)
    private val vals = IntArray(cap) { -1 }
    private val mask = cap - 1

    private fun slot(k: Long): Int {
        var h = k * -0x61c8864680b583ebL
        h = h xor (h ushr 29)
        return h.toInt() and mask
    }

    fun put(k: Long, v: Int) {
        var i = slot(k)
        while (vals[i] >= 0 && keys[i] != k) i = (i + 1) and mask
        keys[i] = k; vals[i] = v
    }

    fun get(k: Long): Int {
        var i = slot(k)
        while (vals[i] >= 0) {
            if (keys[i] == k) return vals[i]
            i = (i + 1) and mask
        }
        return -1
    }
}
