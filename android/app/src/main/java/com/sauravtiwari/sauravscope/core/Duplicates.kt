package com.sauravtiwari.sauravscope.core

import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

/** Smaller files are left out: they are many and free little. */
const val MIN_DUPLICATE = 100L * 1024

/** Files with the same contents, oldest first. */
class Group(val size: Long, val files: List<Int>)

/** Most reclaimable space first. */
class Duplicates(val groups: List<Group>, val unread: Int)

/**
 * Finds files with the same contents below [view]. Only files of equal size are
 * opened. A quick look at both ends rules most of them out; the rest are read
 * in full.
 */
class DuplicateSearch(private val tree: Tree, private val view: Int, private val min: Long = MIN_DUPLICATE) {
    @Volatile private var cancelled = false
    private val unread = AtomicInteger()
    private val read = AtomicLong()

    /** Bytes that must be read, or 0 while that is not known yet. */
    @Volatile var total = 0L
        private set
    val done get() = read.get()

    fun cancel() { cancelled = true }

    fun run(): Duplicates {
        val bySize = HashMap<Long, ArrayList<Int>>()
        tree.read {
            val stack = ArrayDeque(listOf(view))
            while (stack.isNotEmpty()) {
                val i = stack.removeLast()
                if (tree.has(i, Flag.REMOVED or Flag.LINK or Flag.HARDLINK or Flag.APP)) continue
                if (tree.isDir(i)) { if (tree.name(i).lowercase() !in managed) stack.addAll(tree.kids(i)) }
                else if (tree.size[i] >= maxOf(min, 1)) bySize.getOrPut(tree.size[i]) { ArrayList() } += i
            }
        }
        val candidates = bySize.filter { it.value.size > 1 }.flatMap { (s, v) -> v.map { it to s } }
        val left = regroup(candidates) { f, size, sha ->
            val buf = ByteArray(minOf(END, size).toInt())
            f.readFully(buf); sha.update(buf)
            f.seek(size - buf.size)
            f.readFully(buf); sha.update(buf)
        }.flatMap { (s, v) -> v.map { it to s } }
        total = maxOf(1, left.sumOf { it.second })
        val same = regroup(left) { f, size, sha ->
            val buf = ByteArray(1 shl 18)
            var n = 0L
            while (true) {
                if (cancelled) throw IOException("stopped")
                val r = f.read(buf)
                if (r < 0) break
                sha.update(buf, 0, r)
                n += r
                read.addAndGet(r.toLong())
            }
            if (n != size) throw IOException("changed")
        }
        return tree.read {
            Duplicates(
                same.map { (s, v) -> Group(s, v.sortedWith(compareBy({ tree.mtime[it] }, { it }))) }
                    .sortedWith(compareBy({ -it.size * (it.files.size - 1) }, { it.files[0] })),
                unread.get(),
            )
        }
    }

    /** Splits [files] by size and by what [feed] gives the digest, dropping files that are alone. */
    private fun regroup(files: List<Pair<Int, Long>>, feed: (RandomAccessFile, Long, MessageDigest) -> Unit): List<Pair<Long, List<Int>>> {
        val groups = ConcurrentHashMap<Pair<Long, String>, MutableList<Int>>()
        val next = AtomicInteger()
        List(minOf(4, files.size)) {
            thread(name = "duplicates-$it", isDaemon = true) {
                while (!cancelled) {
                    val (node, size) = files.getOrNull(next.getAndIncrement()) ?: break
                    val path = tree.read { tree.path(node) }
                    try {
                        // Opening anything but a plain file could wait forever.
                        if (!File(path).isFile) throw IOException("gone")
                        val sha = MessageDigest.getInstance("SHA-256")
                        RandomAccessFile(path, "r").use { f ->
                            if (f.length() != size) throw IOException("changed")
                            feed(f, size, sha)
                        }
                        val key = size to sha.digest().joinToString("") { b -> "%02x".format(b) }
                        groups.computeIfAbsent(key) { java.util.Collections.synchronizedList(ArrayList()) } += node
                    } catch (_: IOException) {
                        unread.incrementAndGet()
                    }
                }
            }
        }.forEach { it.join() }
        return groups.filter { it.value.size > 1 }.map { it.key.first to it.value }
    }

    private companion object {
        const val END = 16L * 1024
        /** Contents belong to a program, which needs its own copies. */
        val managed = setOf(".thumbnails", ".git", "node_modules")
    }
}
