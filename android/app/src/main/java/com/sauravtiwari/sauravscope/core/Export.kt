package com.sauravtiwari.sauravscope.core

import java.io.Writer
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

/** What fits on one sheet, less the row of headings. */
const val MAX_ROWS = 1_048_575

private val date = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm").withZone(ZoneOffset.UTC)

/**
 * Writes everything inside [view] as a list any spreadsheet can open, largest
 * first. With [weights], only files that match the filter. Returns the row count.
 */
fun writeCsv(tree: Tree, view: Int, metric: Metric, weights: LongArray?, out: Writer): Int {
    val ids = tree.read {
        val list = ArrayList<Int>()
        val stack = ArrayDeque(tree.kids(view).toList())
        while (stack.isNotEmpty()) {
            val i = stack.removeLast()
            if (tree.has(i, Flag.REMOVED)) continue
            stack.addAll(tree.kids(i))
            if (weights == null || !tree.isDir(i) && weights.getOrElse(i) { 0 } > 0) list += i
        }
        list.sortedWith(compareBy({ -tree.bytes(it, metric) }, { it })).take(MAX_ROWS)
    }
    // The mark tells Excel that the text is UTF-8.
    out.write("\uFEFFName,Kind,File size (bytes),Space on disk (bytes),Files inside,Last changed (UTC),Folder\r\n")
    for (part in ids.chunked(2048)) {
        // Never hold the tree while waiting for storage.
        val text = tree.read {
            buildString {
                for (i in part) {
                    val kind = when {
                        tree.has(i, Flag.APP) -> "Installed app"
                        tree.has(i, Flag.LINK) -> "Link"
                        tree.isDir(i) -> "Folder"
                        else -> tree.category(i).label
                    }
                    append(field(tree.name(i))).append(',').append(kind).append(',')
                    append(tree.size[i]).append(',').append(tree.alloc[i]).append(',')
                    if (tree.isDir(i)) append(tree.files[i])
                    append(',')
                    if (tree.mtime[i] > 0) append(date.format(Instant.ofEpochSecond(tree.mtime[i].toLong())))
                    append(',').append(field(tree.path(tree.parent[i]))).append("\r\n")
                }
            }
        }
        out.write(text)
    }
    out.flush()
    return ids.size
}

/**
 * Quotes a value where needed. A name that a spreadsheet would run as a formula
 * gets a leading apostrophe, which makes it plain text.
 */
internal fun field(s: String): String {
    val formula = s.isNotEmpty() && s[0] in "=+-@\t\r"
    return if (formula || s.any { it in "\",\n\r" }) "\"" + (if (formula) "'" else "") + s.replace("\"", "\"\"") + "\"" else s
}
