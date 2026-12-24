package com.sauravtiwari.sauravscope.core

import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException
import java.util.PriorityQueue

class Found(val path: String, val name: String, val isDir: Boolean, val size: Long, val mtime: Int) {
    val category get() = Category.of(extensionOf(name))
}

/** Names of every file on the phone, for finding one without scanning first. Never leaves the phone. */
class Names(val time: Int) {
    private val names = ArrayList<String>()
    private var parent = IntArray(1024)
    private var size = LongArray(1024)
    private var mtime = IntArray(1024)
    private var flags = ByteArray(1024)
    val count get() = names.size

    private fun put(name: String, up: Int, bytes: Long, time: Int, flag: Int) {
        val i = names.size
        if (i == parent.size) {
            parent = parent.copyOf(i * 2); size = size.copyOf(i * 2); mtime = mtime.copyOf(i * 2); flags = flags.copyOf(i * 2)
        }
        names += name
        parent[i] = up; size[i] = bytes; mtime[i] = time; flags[i] = flag.toByte()
    }

    /** Adds everything a scan found. The first item keeps the full path of the scanned place. */
    fun add(t: Tree) {
        val at = IntArray(t.count)
        for (i in 0 until t.count) {
            val up = if (i == ROOT) -1 else at[t.parent[i]]
            if (i != ROOT && up < 0 || t.has(i, Flag.REMOVED)) { at[i] = -1; continue }
            val name = if (i == ROOT) t.path(ROOT) else t.name(i)
            val low = i != ROOT && (flags[up].toInt() and LOW != 0 || name.startsWith('.') || name == "Android" && parent[up] < 0)
            at[i] = names.size
            put(name, up, t.size[i], t.mtime[i], (if (t.isDir(i)) DIR else 0) or if (low) LOW else 0)
        }
    }

    private fun path(i: Int): String = if (parent[i] < 0) names[i] else path(parent[i]) + "/" + names[i]

    /** The best [limit] items for a query in the language of the search box. */
    fun find(query: String, limit: Int, now: Int): List<Found> {
        val f = Filter.parse(query)
        if (f.isEmpty) return emptyList()
        val top = PriorityQueue<LongArray>(compareBy({ it[0] }, { -it[1] }))
        for (i in names.indices) {
            val dir = flags[i].toInt() and DIR != 0
            if (parent[i] < 0 || dir && f.aboutFiles) continue
            val name = names[i]
            var bits = f.matchTerms(name)
            // Words may be spread over the name and the folders around it. A name with
            // none of them only counts if something else picks files.
            if (!f.excludes && !f.termsOk(bits) && bits == 0 && !f.aboutFiles) continue
            if (f.aboutFiles) {
                val ext = extensionOf(name)
                if (!f.matchesFile(ext, Category.of(ext), size[i], mtime[i], now)) continue
            }
            var up = parent[i]
            // The place itself is not something to search for.
            while (parent[up] >= 0 && (f.excludes || !f.termsOk(bits))) { bits = bits or f.matchTerms(names[up]); up = parent[up] }
            if (!f.termsOk(bits)) continue
            val rank = f.rank(name) - (if (flags[i].toInt() and LOW != 0) 40 else 0) + if (dir) 2 else 0
            // Among equals, short names and recent changes come first.
            val score = (rank.toLong() shl 40) - (minOf(name.length, 255).toLong() shl 32) + mtime[i]
            if (top.size < limit || score > top.peek()!![0]) {
                top += longArrayOf(score, i.toLong())
                if (top.size > limit) top.poll()
            }
        }
        return top.sortedWith(compareBy({ -it[0] }, { it[1] })).map { (_, n) ->
            val i = n.toInt()
            Found(path(i), names[i], flags[i].toInt() and DIR != 0, size[i], mtime[i])
        }
    }

    @Throws(IOException::class)
    fun save(file: File) {
        val temp = File(file.path + ".new")
        DataOutputStream(temp.outputStream().buffered(1 shl 16)).use { o ->
            o.writeInt(MAGIC); o.writeInt(time); o.writeInt(count)
            for (i in names.indices) { o.writeUTF(names[i].take(20_000)); o.writeInt(parent[i]); o.writeLong(size[i]); o.writeInt(mtime[i]); o.writeByte(flags[i].toInt()) }
        }
        if (!temp.renameTo(file)) { temp.delete(); throw IOException("The list could not be saved.") }
    }

    companion object {
        private const val MAGIC = 0x53766e31
        private const val DIR = 1
        /** Inside a folder that people seldom look in. */
        private const val LOW = 2

        fun load(file: File): Names? = try {
            DataInputStream(file.inputStream().buffered(1 shl 16)).use { d ->
                if (d.readInt() != MAGIC) return null
                val out = Names(d.readInt())
                repeat(d.readInt()) { i ->
                    val name = d.readUTF()
                    val up = d.readInt()
                    // A parent always comes first, so walking up always ends.
                    if (up >= i || up < -1) return null
                    out.put(name, up, d.readLong(), d.readInt(), d.readByte().toInt())
                }
                out
            }
        } catch (_: IOException) { null }
    }
}
