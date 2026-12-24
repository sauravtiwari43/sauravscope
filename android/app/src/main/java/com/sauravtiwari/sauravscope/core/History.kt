package com.sauravtiwari.sauravscope.core

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException
import kotlin.math.abs

private const val SMALL = 1L shl 20

/** An item in an earlier scan. */
class Past(val name: String, val dir: Boolean, val size: Long, val alloc: Long) {
    val kids = LinkedHashMap<String, Past>()
    fun bytes(m: Metric) = if (m == Metric.ON_DISK) alloc else size
}

class Change(
    /** The item now, or null if it is gone. */
    val node: Int?,
    val name: String,
    /** Where it is, below the compared folder. */
    val place: String,
    val before: Long,
    val now: Long,
    val isNew: Boolean,
) {
    val delta get() = now - before
}

class Changes(val before: Long, val now: Long, val items: List<Change>)

/**
 * Sizes from earlier scans, one file each in [dir]. A record holds every folder
 * and every file of 1 MB or more. It stays in the app's private storage.
 */
class History(private val dir: File) {
    // FNV-1a: must give the same answer in every version of the app.
    private fun key(place: String) = place.lowercase().toByteArray()
        .fold(-0x340d631b7bdddcdbL) { h, b -> (h xor (b.toLong() and 0xff)) * 0x100000001b3L }.toULong().toString(16)

    private fun file(place: String, time: Int) = File(dir, "${key(place)}-$time.scan")

    /** Times of the records for [place], newest first. */
    fun times(place: String): List<Int> {
        val start = key(place) + "-"
        return dir.list().orEmpty().filter { it.startsWith(start) && it.endsWith(".scan") }
            .mapNotNull { it.removePrefix(start).removeSuffix(".scan").toIntOrNull() }.sortedDescending()
    }

    fun clear() { dir.listFiles().orEmpty().filter { it.extension == "scan" }.forEach { it.delete() } }

    /** Saves a scan and thins out old records. */
    fun save(place: String, tree: Tree, time: Int) {
        val bytes = ByteArrayOutputStream()
        val out = DataOutputStream(bytes)
        out.writeInt(MAGIC)
        fun put(i: Int) {
            val isDir = tree.isDir(i)
            if (tree.has(i, Flag.REMOVED or Flag.LINK) || !isDir && maxOf(tree.size[i], tree.alloc[i]) < SMALL) return
            out.writeByte(if (isDir) 2 else 1)
            out.writeUTF(tree.name(i))
            out.writeLong(tree.size[i])
            out.writeLong(tree.alloc[i])
            if (isDir) { for (k in tree.kids(i)) put(k); out.writeByte(0) }
        }
        tree.read { put(ROOT) }
        dir.mkdirs()
        // Written under another name first, so a crash never leaves half a record.
        val temp = File(dir, "new")
        temp.writeBytes(bytes.toByteArray())
        if (!temp.renameTo(file(place, time))) throw IOException("The scan could not be saved.")

        val times = times(place).toMutableList()
        while (times.size > KEEP) {
            // Drop the record whose neighbours are closest together, so the rest
            // still reach far back. The newest and the oldest always stay.
            val i = (1 until times.lastIndex).minBy { times[it - 1] - times[it + 1] }
            file(place, times.removeAt(i)).delete()
        }
    }

    /** Null if the record is missing or damaged. */
    fun load(place: String, time: Int): Past? = try { parse(file(place, time).readBytes()) } catch (_: IOException) { null }

    companion object {
        private const val MAGIC = 0x53534331
        private const val KEEP = 12

        internal fun parse(data: ByteArray): Past? = try {
            val d = DataInputStream(ByteArrayInputStream(data))
            fun item(kind: Int): Past {
                val p = Past(d.readUTF(), kind == 2, d.readLong(), d.readLong())
                if (p.dir) while (true) {
                    val k = d.readByte().toInt()
                    if (k == 0) break
                    if (k != 1 && k != 2) throw IOException("damaged")
                    item(k).let { p.kids[it.name] = it }
                }
                return p
            }
            if (d.readInt() != MAGIC || d.readByte().toInt() != 2) null else item(2).takeIf { d.read() < 0 }
        } catch (_: IOException) {
            null
        }
    }
}

/**
 * What changed inside [view], or null if the folder did not exist back then.
 * Each item in it is followed down to the place that explains most of its change.
 */
fun compare(t: Tree, view: Int, past: Past, m: Metric): Changes? = t.read {
    var at = past
    for (n in t.chain(view).drop(1)) at = at.kids[t.name(n)]?.takeIf { it.dir } ?: return@read null

    fun step(node: Int, old: Past, place: String): List<Pair<Change, Past?>> {
        val gone = LinkedHashMap(old.kids)
        val out = ArrayList<Pair<Change, Past?>>()
        for (k in t.kids(node)) {
            if (t.has(k, Flag.REMOVED or Flag.LINK)) continue
            val o = gone.remove(t.name(k))
            // A small file has no record, so it cannot be called new.
            if (o == null && !t.isDir(k) && maxOf(t.size[k], t.alloc[k]) < SMALL) continue
            val before = o?.bytes(m) ?: 0
            if (before != t.bytes(k, m)) out += Change(k, t.name(k), place, before, t.bytes(k, m), o == null) to o
        }
        for (g in gone.values) if (g.bytes(m) > 0) out += Change(null, g.name, place, g.bytes(m), 0, false) to g
        return out
    }

    val items = step(view, at, "").map { first ->
        var c = first
        while (true) {
            val (change, old) = c
            val node = change.node
            if (node == null || old == null || !old.dir || !t.isDir(node)) break
            val best = step(node, old, if (change.place.isEmpty()) change.name else "${change.place}/${change.name}")
                .maxByOrNull { abs(it.first.delta) } ?: break
            // The rest of the change must be small, and in the same direction.
            if (best.first.delta > 0 != change.delta > 0 || abs(best.first.delta - change.delta) > abs(change.delta) / 5) break
            c = best
        }
        c.first
    }
    // Changes too small to matter only hide the others.
    Changes(at.bytes(m), t.bytes(view, m), items.filter { abs(it.delta) >= SMALL }.sortedByDescending { abs(it.delta) })
}
