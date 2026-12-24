package com.sauravtiwari.sauravscope.core

private const val GB = 1L shl 30

/** How full a volume is: 0 for fine, 1 to 3 for nearly full, very full, and almost nothing left. */
fun fullness(total: Long, free: Long, slack: Double = 1.0): Int =
    listOf(0.10 to 10 * GB, 0.05 to 4 * GB, 0.02 to 3 * GB / 2).count { (share, most) -> free < minOf(total * share, most.toDouble()) * slack }

/**
 * Whether to warn, and the level to remember. Warns once per level, and again only
 * after space was clearly freed in between.
 */
fun nextLevel(told: Int, total: Long, free: Long): Pair<Boolean, Int> {
    val now = fullness(total, free)
    if (now > told) return true to now
    return false to minOf(told, fullness(total, free, 1.25))
}

/** The folder or file that grew most, in words, if it matters. */
fun growth(c: Changes, since: Int, now: Int): String? {
    val top = c.items.filter { it.now > it.before }.maxByOrNull { it.now - it.before } ?: return null
    val grew = top.now - top.before
    if (grew < 50L shl 20) return null
    val place = if (top.place.isEmpty()) top.name else "${top.place}/${top.name}"
    return "“$place” grew by ${formatBytes(grew)} in ${plural(maxOf(1, (now - since) / 86_400), "day", "days")}."
}

/** The earlier scan to compare with: about a week old, or else the oldest. [times] is newest first. */
fun reference(times: List<Int>, now: Int): Int? = times.firstOrNull { now - it >= 7 * 86_400 } ?: times.lastOrNull()
