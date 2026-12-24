package com.sauravtiwari.sauravscope.core

enum class Reason(val title: String, val why: String) {
    TEMPORARY("Temporary files", "Left by apps, unchanged for a month"),
    INSTALLER("Installers", "App files that are over a week old"),
    OLD_DOWNLOAD("Old downloads", "Unchanged for 6 months"),
    FORGOTTEN("Large and old", "Over 100 MB, unchanged for a year"),
}

/** Items that can probably go, largest first. */
class Suggestion(val reason: Reason, val items: List<Int>)

private const val DAY = 86_400
private const val MAX_ITEMS = 500
private val partial = setOf("tmp", "crdownload", "part", "partial")
private val installers = setOf("apk", "apks", "xapk", "apkm")

/**
 * Only suggests: nothing is chosen or removed without the user. [files] is the
 * node of the storage folder [root]; [allowed] says what may go to the bin.
 */
fun suggest(tree: Tree, files: Int, downloads: String, metric: Metric, now: Int, allowed: (Int) -> Boolean): List<Suggestion> = tree.read {
    fun newest(i: Int): Int = tree.kids(i).fold(tree.mtime[i]) { a, k -> maxOf(a, newest(k)) }
    fun old(i: Int, days: Int) = newest(i).let { it > 0 && now - it > days * DAY }

    val found = HashMap<Reason, ArrayList<Int>>()
    val stack = ArrayDeque(tree.kids(files).toList())
    while (stack.isNotEmpty()) {
        val i = stack.removeLast()
        if (tree.has(i, Flag.REMOVED or Flag.LINK or Flag.APP or Flag.VIRTUAL)) continue
        val dir = tree.isDir(i)
        val ext = if (dir) "" else tree.extNames[tree.ext[i]]
        val reason = when {
            dir && tree.name(i) == ".thumbnails" -> Reason.TEMPORARY
            ext in partial && old(i, 30) -> Reason.TEMPORARY
            ext in installers && old(i, 7) -> Reason.INSTALLER
            tree.path(tree.parent[i]) == downloads && old(i, 183) -> Reason.OLD_DOWNLOAD
            !dir && tree.bytes(i, metric) >= 100L shl 20 && old(i, 365) -> Reason.FORGOTTEN
            else -> null
        }
        if (reason != null && tree.bytes(i, metric) > 0 && allowed(i)) found.getOrPut(reason) { ArrayList() } += i
        // A suggested folder already includes everything in it.
        else if (dir) stack.addAll(tree.kids(i))
    }
    Reason.entries.mapNotNull { r ->
        found[r]?.let { v -> Suggestion(r, v.sortedByDescending { tree.bytes(it, metric) }.take(MAX_ITEMS)) }
    }
}
