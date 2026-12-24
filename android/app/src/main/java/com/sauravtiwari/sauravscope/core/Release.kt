package com.sauravtiwari.sauravscope.core

const val PROJECT = "https://github.com/sauravtiwari43/sauravscope"

/** A version on the project's page. [url] is null if it has no file for this phone yet. */
class Release(val version: String, val notes: String, val url: String?, val size: Long, val sha256: String)

private fun parts(v: String) = v.split('.').map { it.toIntOrNull() ?: return null }.takeIf { it.size == 3 }

fun isNewer(a: String, b: String): Boolean {
    val x = parts(a) ?: return false
    val y = parts(b) ?: return false
    for (i in 0..2) if (x[i] != y[i]) return x[i] > y[i]
    return false
}

/** One file of a release, as GitHub lists it. */
class Listing(val name: String, val url: String, val size: Long, val digest: String)

/** Only takes a file from the project's own page, with a checksum to hold it to. */
fun pickRelease(tag: String, notes: String, files: List<Listing>): Release? {
    val version = tag.removePrefix("v")
    if (parts(version) == null) return null
    val name = "SauravScope-$version.apk"
    val file = files.find {
        it.name == name && it.url == "$PROJECT/releases/download/v$version/$name" && it.size in 1..(200L shl 20) &&
            it.digest.matches(Regex("sha256:[0-9a-fA-F]{64}"))
    }
    return Release(version, notes.replace("\r\n", "\n"), file?.url, file?.size ?: 0, file?.digest?.substring(7)?.lowercase().orEmpty())
}
