package com.sauravtiwari.sauravscope.core

import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

const val ROOT = 0

enum class Metric { ON_DISK, LOGICAL }

object Flag {
    const val DIR = 1
    /** Shown, never followed, counts as zero. */
    const val LINK = 2
    /** Another name for a file that was already counted. */
    const val HARDLINK = 4
    const val UNREADABLE = 8
    const val REMOVED = 16
    /** An installed app; its path is a package name. */
    const val APP = 32
    /** Made by SauravScope to group things; not a real folder. */
    const val VIRTUAL = 64
}

class Entry(
    val name: String,
    val flags: Int,
    val size: Long = 0,
    val alloc: Long = 0,
    val mtime: Int = 0,
    /** Real path or package name, when it differs from parent path + name. */
    val key: String? = null,
)

/**
 * Append-only file tree in flat arrays. Children of a folder are contiguous and
 * a child's id is always greater than its parent's, so one linear pass can carry
 * facts down or totals up.
 *
 * Callers hold [lock]: many readers, one writer.
 */
class Tree(rootName: String, rootPath: String, rootFlags: Int = Flag.DIR) {
    val lock = ReentrantReadWriteLock()
    var count = 0
        private set
    @Volatile var version = 1L
        private set

    var size = LongArray(1024); private set
    var alloc = LongArray(1024); private set
    var parent = IntArray(1024); private set
    var first = IntArray(1024); private set
    var children = IntArray(1024); private set
    var files = IntArray(1024); private set
    var dirs = IntArray(1024); private set
    var mtime = IntArray(1024); private set
    var flags = IntArray(1024); private set
    var ext = IntArray(1024); private set
    private var names = arrayOfNulls<String>(1024)
    private val keys = HashMap<Int, String>()

    private val extIds = hashMapOf("" to 0)
    val extNames = arrayListOf("")
    val extCats = arrayListOf(Category.OTHER)
    val unreadable = ArrayList<Int>()

    init {
        add(Entry(rootName, rootFlags, key = rootPath), 0)
    }

    inline fun <T> read(body: () -> T): T = lock.read(body)
    inline fun <T> write(body: () -> T): T = lock.write(body)

    private fun add(e: Entry, up: Int) {
        val i = count
        if (i == size.size) {
            val n = i * 2
            size = size.copyOf(n); alloc = alloc.copyOf(n); parent = parent.copyOf(n); first = first.copyOf(n)
            children = children.copyOf(n); files = files.copyOf(n); dirs = dirs.copyOf(n); mtime = mtime.copyOf(n)
            flags = flags.copyOf(n); ext = ext.copyOf(n); names = names.copyOf(n)
        }
        val isDir = e.flags and Flag.DIR != 0
        size[i] = if (isDir) 0 else e.size
        alloc[i] = if (isDir) 0 else e.alloc
        parent[i] = up
        files[i] = if (isDir) 0 else 1
        mtime[i] = e.mtime
        flags[i] = e.flags
        names[i] = e.name
        if (e.key != null) keys[i] = e.key
        if (e.flags and Flag.APP != 0) ext[i] = extId("installed app", Category.APP)
        else if (!isDir) extensionOf(e.name).let { ext[i] = extId(it, Category.of(it)) }
        count++
    }

    private fun extId(name: String, cat: Category) = extIds.getOrPut(name) {
        extNames += name
        extCats += cat
        extNames.size - 1
    }

    fun name(i: Int) = names[i]!!
    fun has(i: Int, f: Int) = flags[i] and f != 0
    fun isDir(i: Int) = has(i, Flag.DIR)
    fun kids(i: Int) = first[i] until first[i] + children[i]
    fun bytes(i: Int, m: Metric) = if (m == Metric.ON_DISK) alloc[i] else size[i]
    fun category(i: Int) = extCats[ext[i]]

    /** Attaches a listing and adds its totals to every ancestor. Returns the first child's id. */
    fun append(dir: Int, list: List<Entry>): Int {
        val start = count
        var s = 0L; var a = 0L; var f = 0; var d = 0
        for (e in list) {
            add(e, dir)
            if (e.flags and Flag.DIR != 0) d++ else { f++; s += e.size; a += e.alloc }
        }
        first[dir] = start
        children[dir] = list.size
        upwards(dir) { size[it] += s; alloc[it] += a; files[it] += f; dirs[it] += d }
        version++
        return start
    }

    private inline fun upwards(from: Int, body: (Int) -> Unit) {
        var i = from
        while (true) {
            body(i)
            if (i == ROOT) return
            i = parent[i]
        }
    }

    fun markUnreadable(i: Int) {
        flags[i] = flags[i] or Flag.UNREADABLE
        unreadable += i
        version++
    }

    /** Takes a deleted item out of the totals. */
    fun remove(i: Int) {
        if (i == ROOT || isRemoved(i)) return
        flags[i] = flags[i] or Flag.REMOVED
        val d = dirs[i] + if (isDir(i)) 1 else 0
        upwards(parent[i]) { size[it] -= size[i]; alloc[it] -= alloc[i]; files[it] -= files[i]; dirs[it] -= d }
        version++
    }

    /** Undoes [remove]. */
    fun putBack(i: Int) {
        if (!has(i, Flag.REMOVED)) return
        flags[i] = flags[i] and Flag.REMOVED.inv()
        val d = dirs[i] + if (isDir(i)) 1 else 0
        upwards(parent[i]) { size[it] += size[i]; alloc[it] += alloc[i]; files[it] += files[i]; dirs[it] += d }
        version++
    }

    fun isRemoved(i: Int): Boolean {
        upwards(i) { if (has(it, Flag.REMOVED)) return true }
        return false
    }

    fun path(i: Int): String {
        keys[i]?.let { return it }
        return path(parent[i]).trimEnd('/') + "/" + name(i)
    }

    /** Ids from the root down to [i], both included. */
    fun chain(i: Int): List<Int> {
        val out = ArrayList<Int>()
        upwards(i) { out += it }
        return out.asReversed()
    }

    fun isWithin(i: Int, ancestor: Int): Boolean {
        var at = i
        while (at > ancestor) at = parent[at]
        return at == ancestor
    }

    /** Follows names from the root as far as they still exist. */
    fun find(path: List<String>): Int {
        var at = ROOT
        for (n in path) at = kids(at).firstOrNull { name(it) == n && !has(it, Flag.REMOVED) } ?: return at
        return at
    }
}
