package com.sauravtiwari.sauravscope.core

import java.util.PriorityQueue

class Sum(var bytes: Long = 0, var files: Int = 0)

class Analysis(
    /** Matching bytes per node; null when no filter is active. */
    val weights: LongArray?,
    val total: Sum,
    val categories: List<Pair<Category, Sum>>,
    val largest: List<Int>,
    /** Totals per colour group, largest first. */
    val groups: List<Pair<Int, Sum>>,
    /** The folders behind the groups when colours mean main folders. */
    val mains: List<Int>,
)

/**
 * One pass that applies the filter and gathers totals for [view]. Lets go of
 * the lock often, so neither the scan nor the interface waits for it.
 */
fun analyse(tree: Tree, filter: Filter, view: Int, metric: Metric, now: Int, by: By = By.TYPE, top: Int = 200): Analysis {
    val step = 8192
    val n = tree.read { tree.count }
    val bits = IntArray(if (filter.hasTerms) n else 0)
    val inView = BooleanArray(n)
    val gone = BooleanArray(n)
    val weights = if (filter.isEmpty) null else LongArray(n)
    val total = Sum()
    val mains = if (by == By.FOLDER) tree.read { mainFolders(tree, view) } else emptyList()
    val slots = ByteArray(if (by == By.FOLDER) n else 0)
    val groups = Array(SLOTS + 1) { Sum() }
    val cats = Array(Category.entries.size) { Sum() }
    val heap = PriorityQueue<LongArray>(compareBy { it[0] })

    for (start in 0 until n step step) tree.read {
        for (i in start until minOf(n, start + step)) {
            val p = tree.parent[i]
            inView[i] = i == view || i != ROOT && inView[p]
            gone[i] = tree.has(i, Flag.REMOVED) || i != ROOT && gone[p]
            if (by == By.FOLDER) slots[i] = mains.indexOf(i).let { if (it >= 0) it else if (i == ROOT) SLOTS else slots[p].toInt() }.toByte()
            // The scanned place's own name is not something to search for.
            if (filter.hasTerms && i != ROOT) bits[i] = bits[p] or filter.matchTerms(tree.name(i))
            if (gone[i] || tree.isDir(i)) continue
            val b = tree.bytes(i, metric)
            if (weights != null) {
                if (filter.hasTerms && !filter.termsOk(bits[i])) continue
                if (!filter.matchesFile(tree.extNames[tree.ext[i]], tree.category(i), b, tree.mtime[i], now)) continue
                weights[i] = b
            }
            if (!inView[i]) continue
            val slot = when (by) { By.TYPE -> tree.category(i).ordinal; By.FOLDER -> slots[i].toInt(); By.AGE -> ageSlot(tree.mtime[i], now) }
            for (s in arrayOf(total, cats[tree.category(i).ordinal], groups[slot])) { s.bytes += b; s.files++ }
            if (b > 0 && (heap.size < top || b > heap.peek()!![0])) {
                heap += longArrayOf(b, i.toLong())
                if (heap.size > top) heap.poll()
            }
        }
    }
    if (weights != null) {
        var end = n
        while (end > 1) {
            val begin = maxOf(1, end - step)
            tree.read { for (i in end - 1 downTo begin) weights[tree.parent[i]] += weights[i] }
            end = begin
        }
    }
    return Analysis(
        weights,
        total,
        Category.entries.map { it to cats[it.ordinal] }.filter { it.second.bytes > 0 }.sortedByDescending { it.second.bytes },
        heap.sortedWith(compareBy({ -it[0] }, { it[1] })).map { it[1].toInt() },
        groups.withIndex().filter { it.value.bytes > 0 }.map { it.index to it.value }.let { g -> if (by == By.AGE) g else g.sortedByDescending { it.second.bytes } },
        mains,
    )
}
