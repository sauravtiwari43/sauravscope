package com.sauravtiwari.sauravscope.core

import java.util.Locale

fun formatBytes(n: Long): String {
    if (n < 1024) return "$n B"
    val units = arrayOf("KB", "MB", "GB", "TB")
    var v = n / 1024.0
    var u = 0
    while (v >= 1023.5 && u < units.size - 1) { v /= 1024; u++ }
    val digits = if (v < 9.995) 2 else if (v < 99.95) 1 else 0
    return String.format(Locale.US, "%.${digits}f %s", v, units[u])
}

fun formatCount(n: Int): String = String.format(Locale.US, "%,d", n)

fun plural(n: Int, one: String, many: String) = "${formatCount(n)} ${if (n == 1) one else many}"

fun formatPercent(part: Long, whole: Long): String {
    if (whole <= 0 || part <= 0) return "0%"
    val p = part * 100.0 / whole
    return if (p < 0.1) "<0.1%" else String.format(Locale.US, if (p < 9.95) "%.1f%%" else "%.0f%%", p)
}

fun formatAge(mtime: Int, now: Int): String {
    if (mtime == 0) return "Unknown"
    val d = maxOf(0, now - mtime)
    return when {
        d < 60 -> "Just now"
        d < 3600 -> plural(d / 60, "minute ago", "minutes ago")
        d < 86_400 -> plural(d / 3600, "hour ago", "hours ago")
        d < 2_592_000 -> plural(d / 86_400, "day ago", "days ago")
        d < 31_536_000 -> plural(d / 2_592_000, "month ago", "months ago")
        else -> plural(d / 31_536_000, "year ago", "years ago")
    }
}
