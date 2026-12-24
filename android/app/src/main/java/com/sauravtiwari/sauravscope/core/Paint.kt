package com.sauravtiwari.sauravscope.core

/** What a block's colour stands for. */
enum class By(val label: String) { TYPE("Type"), FOLDER("Main folder"), AGE("Age") }

/** Folders with a colour of their own; this slot itself is everything else. */
const val SLOTS = 8

/** Label, and the filter that shows just this group. */
val AGE_GROUPS = listOf(
    "This month" to "newer:30d",
    "1 to 6 months" to "older:30d newer:6m",
    "6 to 12 months" to "older:6m newer:1y",
    "1 to 3 years" to "older:1y newer:3y",
    "Over 3 years" to "older:3y",
)

/** Files with no date count as new, so they never look like something to clean up. */
fun ageSlot(mtime: Int, now: Int): Int = if (mtime == 0) 0 else when (maxOf(0, now - mtime) / 86_400) {
    in 0 until 30 -> 0
    in 30 until 180 -> 1
    in 180 until 365 -> 2
    in 365 until 1095 -> 3
    else -> 4
}

/** The largest folders in [view]. The order ignores any filter, so colours stay put while searching. */
fun mainFolders(t: Tree, view: Int): List<Int> {
    fun folders(i: Int) = t.kids(i).filter { t.isDir(it) && !t.has(it, Flag.REMOVED) && t.size[it] > 0 }
    var found = folders(view)
    // One or two folders would leave the map with one or two colours: look a level deeper.
    if (found.size <= 2) found = found.flatMap { f -> folders(f).ifEmpty { listOf(f) } }
    return found.sortedWith(compareBy({ -t.size[it] }, { it })).take(SLOTS)
}

/** The colour group of any item inside [view]. */
fun paintSlot(t: Tree, by: By, view: Int, mains: List<Int>, node: Int, now: Int): Int = when (by) {
    By.TYPE -> t.category(node).ordinal
    By.AGE -> ageSlot(t.mtime[node], now)
    By.FOLDER -> {
        var at = node
        var slot = mains.indexOf(at)
        while (slot < 0 && at > view) { at = t.parent[at]; slot = mains.indexOf(at) }
        if (slot < 0) SLOTS else slot
    }
}

/** The group that takes up most of a folder. */
fun mainSlot(t: Tree, by: By, dir: Int, metric: Metric, now: Int): Int {
    val sums = LongArray(Category.entries.size)
    val todo = ArrayDeque(listOf(dir))
    while (todo.isNotEmpty()) for (k in t.kids(todo.removeLast())) when {
        t.has(k, Flag.REMOVED) -> {}
        t.isDir(k) -> todo += k
        else -> sums[if (by == By.AGE) ageSlot(t.mtime[k], now) else t.category(k).ordinal] += t.bytes(k, metric)
    }
    return sums.indices.maxBy { sums[it] }
}
