package com.sauravtiwari.sauravscope.core

/**
 * The search box language, e.g. `holiday *.mp4 >100mb older:1y -backup`.
 *
 * Every condition must hold, except that extensions and types widen each other.
 * Words also match folder names, in which case everything inside matches.
 */
class Filter private constructor(val query: String) {
    private class Term(val pattern: String, val exclude: Boolean) {
        val glob = '*' in pattern || '?' in pattern
    }

    private val terms = ArrayList<Term>()
    private val exts = HashSet<String>()
    private val notExts = HashSet<String>()
    private val cats = HashSet<Category>()
    private var min = 0L
    private var max = Long.MAX_VALUE
    private var older = 0L
    private var newer = Long.MAX_VALUE
    private var active = false

    /** Parts of the query that made no sense, to show the user. */
    val problems = ArrayList<String>()
    val isEmpty get() = !active
    val hasTerms get() = terms.isNotEmpty()
    val excludes get() = terms.any { it.exclude }
    /** Whether something other than words picks files. */
    val aboutFiles get() = exts.isNotEmpty() || notExts.isNotEmpty() || cats.isNotEmpty() || min > 0 || max < Long.MAX_VALUE ||
        older > 0 || newer < Long.MAX_VALUE

    init {
        for (t in tokens(query)) if (add(t.lowercase())) active = true else problems += t
    }

    /** Returns whether the token was understood. */
    private fun add(token: String): Boolean {
        val exclude = token.length > 1 && (token[0] == '-' || token[0] == '!')
        val t = if (exclude) token.substring(1) else token
        fun after(vararg p: String) = p.firstOrNull { t.startsWith(it) }?.let { t.substring(it.length) }
        after("older:", "age:>")?.let { older = parseAge(it) ?: return false; return true }
        after("newer:", "age:<")?.let { newer = parseAge(it) ?: return false; return true }
        after("size:>", ">")?.let { min = parseSize(it.trimStart('=')) ?: return false; return true }
        after("size:<", "<")?.let { max = parseSize(it.trimStart('=')) ?: return false; return true }
        if (t.startsWith("size:") || t.startsWith("age:")) return false
        after("type:")?.let { words ->
            val picked = words.split(',').map { Category.fromKeyword(it) ?: return false }.toSet()
            cats += if (exclude) Category.entries - picked else picked
            return true
        }
        val list = after("ext:") ?: after("*.", ".")?.takeIf { it.isNotEmpty() && it.none { c -> c in "*?." } }
        if (list != null) {
            (if (exclude) notExts else exts) += list.split(',').map { it.trimStart('*', '.') }.filter { it.isNotEmpty() }
            return true
        }
        if (terms.size == 32) return false
        terms += Term(t, exclude)
        return true
    }

    /** Bit i is set if word i matches this name. */
    fun matchTerms(name: String): Int {
        var bits = 0
        val lower = name.lowercase()
        terms.forEachIndexed { i, t ->
            if (if (t.glob) glob(t.pattern, lower) else t.pattern in lower) bits = bits or (1 shl i)
        }
        return bits
    }

    /** How well a name fits the words looked for. */
    fun rank(name: String): Int {
        val lower = name.lowercase()
        val stem = lower.substringBeforeLast('.').ifEmpty { lower }
        return terms.filter { !it.exclude && !it.glob }.sumOf { t ->
            val w = t.pattern
            when {
                w !in lower -> 0
                lower == w || stem == w -> 100
                lower.startsWith(w) -> 60
                Regex("(?<![\\p{L}\\p{N}])" + Regex.escape(w)).containsMatchIn(lower) -> 40
                else -> 10
            }
        }
    }

    fun termsOk(bits: Int): Boolean {
        for (i in terms.indices) if ((bits ushr i and 1 == 1) == terms[i].exclude) return false
        return true
    }

    /** Everything except the words. */
    fun matchesFile(ext: String, cat: Category, bytes: Long, mtime: Int, now: Int): Boolean {
        if ((exts.isNotEmpty() || cats.isNotEmpty()) && ext !in exts && cat !in cats) return false
        if (ext in notExts || bytes < min || bytes > max) return false
        if (older > 0 || newer < Long.MAX_VALUE) {
            if (mtime == 0) return false
            val age = maxOf(0, now - mtime).toLong()
            if (age < older || age > newer) return false
        }
        return true
    }

    companion object {
        val NONE = Filter("")
        fun parse(query: String) = Filter(query)

        /** Splits on spaces, keeping quoted parts together. */
        fun tokens(query: String): List<String> {
            val out = ArrayList<String>()
            val cur = StringBuilder()
            var quoted = false
            for (c in query) when {
                c == '"' -> quoted = !quoted
                c.isWhitespace() && !quoted -> { if (cur.isNotEmpty()) out += cur.toString(); cur.clear() }
                else -> cur.append(c)
            }
            if (cur.isNotEmpty()) out += cur.toString()
            return out
        }

        /** Replaces every token of one kind with [new], or removes it. */
        fun replace(query: String, new: String?, sameKind: (String) -> Boolean): String =
            (tokens(query).filterNot { sameKind(it.lowercase()) }
                .map { if (it.any(Char::isWhitespace)) "\"$it\"" else it } + listOfNotNull(new)).joinToString(" ")

        fun parseSize(s: String): Long? {
            val digits = s.takeWhile { it.isDigit() || it == '.' }
            val n = digits.toDoubleOrNull() ?: return null
            val power = when (s.substring(digits.length)) {
                "", "b" -> 0
                "k", "kb" -> 1
                "m", "mb" -> 2
                "g", "gb" -> 3
                "t", "tb" -> 4
                else -> return null
            }
            return (n * (1L shl 10 * power)).toLong()
        }

        /** Seconds. `m` is months: file ages in minutes are rarely useful. */
        fun parseAge(s: String): Long? {
            val digits = s.takeWhile(Char::isDigit)
            val n = digits.toLongOrNull()?.takeIf { it < 100_000 } ?: return null
            return n * when (s.substring(digits.length)) {
                "h" -> 3_600L
                "", "d" -> 86_400L
                "w" -> 7 * 86_400L
                "m", "mo" -> 30 * 86_400L
                "y" -> 365 * 86_400L
                else -> return null
            }
        }

        /** `*` and `?` match over the whole name; both sides lower case. */
        fun glob(p: String, s: String): Boolean {
            var i = 0; var j = 0; var star = -1; var mark = 0
            while (j < s.length) {
                if (i < p.length && p[i] == '*') { star = i++; mark = j }
                else if (i < p.length && (p[i] == '?' || p[i] == s[j])) { i++; j++ }
                else if (star >= 0) { i = star + 1; j = ++mark }
                else return false
            }
            while (i < p.length && p[i] == '*') i++
            return i == p.length
        }
    }
}
