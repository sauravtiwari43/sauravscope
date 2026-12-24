package com.sauravtiwari.sauravscope.core

import java.util.ArrayDeque
import java.util.concurrent.ConcurrentHashMap

/** What the scanner needs from the file system. */
interface Lister {
    /** Contents of a folder, or null if it cannot be read. Must not follow links. */
    fun list(path: String): List<Listed>?
}

class Listed(
    val name: String,
    val isDir: Boolean,
    val isLink: Boolean,
    val size: Long,
    val alloc: Long,
    val mtime: Int,
    /** Same for every name of one file; null when it has only one name. */
    val fileId: Any?,
)

/**
 * Reads folders on several threads into [tree]. Files are never opened.
 * [seeds] are the folders to walk, as tree id to path.
 */
class Scanner(
    val tree: Tree,
    private val seeds: List<Pair<Int, String>>,
    private val lister: Lister,
    /** Paths to leave out, such as the app's own bin. */
    private val skip: (String) -> Boolean = { false },
    private val threads: Int = Runtime.getRuntime().availableProcessors().coerceIn(2, 8),
) {
    private class Job(val id: Int, val path: String)

    private val gate = Object()
    private val queue = ArrayDeque<Job>()
    private var busy = 0
    private var alive = 0
    private val linked: MutableSet<Any> = ConcurrentHashMap.newKeySet()
    private var started = 0L

    @Volatile var finished = false
        private set
    @Volatile var cancelled = false
        private set
    @Volatile var tookMs = 0L
        private set
    @Volatile var current = ""
        private set

    fun start(): Scanner {
        started = System.nanoTime()
        seeds.forEach { queue += Job(it.first, it.second) }
        alive = threads
        repeat(threads) { Thread(::work, "scan-$it").apply { isDaemon = true }.start() }
        return this
    }

    fun cancel() = synchronized(gate) {
        cancelled = true
        gate.notifyAll()
    }

    fun await() = synchronized(gate) { while (!finished) gate.wait() }

    private fun next(): Job? = synchronized(gate) {
        while (true) {
            if (cancelled || queue.isEmpty() && busy == 0) {
                if (--alive == 0) {
                    tookMs = (System.nanoTime() - started) / 1_000_000
                    finished = true
                }
                gate.notifyAll()
                return null
            }
            queue.poll()?.let { busy++; return it }
            gate.wait()
        }
        @Suppress("UNREACHABLE_CODE") null
    }

    private fun work() {
        while (true) {
            val job = next() ?: return
            var found: List<Job> = emptyList()
            try {
                found = read(job)
            } finally {
                synchronized(gate) {
                    busy--
                    queue += found
                    gate.notifyAll()
                }
            }
        }
    }

    private fun read(job: Job): List<Job> {
        current = job.path
        val raw = try { lister.list(job.path) } catch (_: Exception) { null }
        if (raw == null) {
            tree.write { tree.markUnreadable(job.id) }
            return emptyList()
        }
        val prefix = job.path.trimEnd('/') + "/"
        val list = raw.filterNot { skip(prefix + it.name) }
        val entries = list.map { l ->
            val repeat = l.fileId != null && !l.isDir && !linked.add(l.fileId)
            val counts = !l.isLink && !repeat
            Entry(
                l.name,
                (if (l.isDir) Flag.DIR else 0) or (if (l.isLink) Flag.LINK else 0) or (if (repeat) Flag.HARDLINK else 0),
                if (counts) l.size else 0,
                if (counts) l.alloc else 0,
                l.mtime,
            )
        }
        val first = tree.write { tree.append(job.id, entries) }
        return list.mapIndexedNotNull { i, l -> if (l.isDir && !l.isLink) Job(first + i, prefix + l.name) else null }
    }
}
