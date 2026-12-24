package com.sauravtiwari.sauravscope

import com.sauravtiwari.sauravscope.core.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.StringWriter
import kotlin.random.Random

private const val MB = 1L shl 20
private const val NOW = 2_000_000_000
private const val DAY = 86_400

class ToolsTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun file(path: String, data: ByteArray) = File(tmp.root, path).apply { parentFile!!.mkdirs(); writeBytes(data) }
    private fun f(name: String, size: Long, days: Int = 1) = Entry(name, 0, size, size, NOW - days * DAY)
    private fun d(name: String, days: Int = 1) = Entry(name, Flag.DIR, mtime = NOW - days * DAY)
    private fun Tree.names(ids: List<Int>) = ids.map { name(it) }.sorted()

    /** The files under the test folder as a tree. */
    private fun tree(): Tree {
        val t = Tree("root", tmp.root.path)
        fun walk(node: Int, dir: File) {
            val list = dir.listFiles()!!.sortedBy { it.name }
            val first = t.append(node, list.map { Entry(it.name, if (it.isDirectory) Flag.DIR else 0, it.length(), it.length(), (it.lastModified() / 1000).toInt()) })
            list.forEachIndexed { i, f -> if (f.isDirectory) walk(first + i, f) }
        }
        walk(ROOT, tmp.root)
        return t
    }

    @Test fun onlyIdenticalFilesAreDuplicates() {
        val a = Random(1).nextBytes(300 * 1024)
        file("a.bin", a); file("sub/b.bin", a); file("sub/deep/c.bin", a)
        // Same size and same ends, different in the middle only.
        file("middle.bin", a.copyOf().also { it[a.size / 2] = (it[a.size / 2] + 1).toByte() })
        file("other.bin", Random(2).nextBytes(a.size))
        file("small1", ByteArray(10)); file("small2", ByteArray(10))
        file(".thumbnails/a.bin", a)
        val big = Random(3).nextBytes(2 * MB.toInt())
        file("big1.bin", big); file("big2.bin", big)
        val t = tree()
        val search = DuplicateSearch(t, ROOT)
        val found = search.run()
        assertEquals(listOf(listOf("big1.bin", "big2.bin"), listOf("a.bin", "b.bin", "c.bin")), found.groups.map { t.names(it.files) })
        assertEquals(0, found.unread)
        assertEquals(search.total, search.done)

        assertEquals(listOf("b.bin", "c.bin"), t.names(DuplicateSearch(t, t.find(listOf("sub"))).run().groups.single().files))
        // A file that changed since the scan is never called a duplicate.
        file("big2.bin", ByteArray(5))
        DuplicateSearch(t, ROOT).run().let { assertEquals(1, it.groups.size); assertEquals(1, it.unread) }
        assertTrue(DuplicateSearch(t, ROOT).apply { cancel() }.run().groups.isEmpty())
    }

    @Test fun suggestionsFollowTheirRules() {
        val t = Tree("Storage", "/s")
        val top = t.append(ROOT, listOf(d("Download"), d("Movies"), d("DCIM")))
        val dl = t.append(top, listOf(
            f("app.apk", MB, 8), f("new.apk", MB, 6), f("old.pdf", MB, 200), f("new.pdf", MB, 100),
            f("x.crdownload", MB, 31), d("used", 300), d("unused", 300), f("empty", 0, 300),
        ))
        t.append(dl + 5, listOf(f("a", MB, 300), f("b", MB, 2)))
        t.append(dl + 6, listOf(f("big.mkv", 200 * MB, 500)))
        val mv = t.append(top + 1, listOf(f("film.mkv", 200 * MB, 400), f("recent.mkv", 200 * MB, 300), f("old.apk", MB, 400)))
        val dc = t.append(top + 2, listOf(d(".thumbnails")))
        t.append(dc, listOf(f("1.jpg", MB)))
        fun got(ok: (Int) -> Boolean) = suggest(t, ROOT, "/s/Download", Metric.ON_DISK, NOW, ok).associate { it.reason to t.names(it.items) }
        assertEquals(
            mapOf(
                Reason.TEMPORARY to listOf(".thumbnails", "x.crdownload"), Reason.INSTALLER to listOf("app.apk", "old.apk"),
                Reason.OLD_DOWNLOAD to listOf("old.pdf", "unused"), Reason.FORGOTTEN to listOf("film.mkv"),
            ), got { true },
        )
        assertNull(got { it != mv }[Reason.FORGOTTEN])
    }

    @Test fun changesPointToWhereTheyHappened() {
        fun build(film: Long, later: Boolean) = Tree("root", "/r").also { t ->
            val top = t.append(ROOT, listOf(d("Media"), d("Files"), f("same", 5 * MB)))
            val v = t.append(top, listOf(d("Videos"), f("tiny", if (later) 900 else 100)))
            t.append(v, listOf(f("film.mkv", film)))
            t.append(top + 1, listOfNotNull(f("a", (if (later) 50 else 30) * MB), f("gone", 12 * MB).takeIf { !later }))
        }
        val h = History(File(tmp.root, "history"))
        h.save("/r", build(100 * MB, false), 1000)
        val past = h.load("/r", 1000)!!
        val t = build(400 * MB, true)
        fun show(c: Changes) = c.items.map { "${it.place}|${it.name} ${it.delta / MB}" }
        val c = compare(t, ROOT, past, Metric.ON_DISK)!!
        assertEquals(listOf("Media/Videos|film.mkv 300", "|Files 8"), show(c))
        assertEquals(t.alloc[ROOT] - c.before, c.now - c.before)
        val files = compare(t, t.find(listOf("Files")), past, Metric.ON_DISK)!!
        assertEquals(listOf("|a 20", "|gone -12"), show(files))
        assertNull(files.items[1].node)
        h.save("/r", t, 2000)
        assertTrue(compare(t, ROOT, h.load("/r", 2000)!!, Metric.LOGICAL)!!.items.isEmpty())
        t.append(t.find(listOf("same")), emptyList())
        assertNull(compare(Tree("root", "/r").also { n -> n.append(ROOT, listOf(d("New"))) }, 1, past, Metric.ON_DISK))
    }

    @Test fun historyIsThinnedAndDamageIsRefused() {
        val dir = File(tmp.root, "history")
        val h = History(dir)
        val t = Tree("root", "/r").also { it.append(ROOT, listOf(f("a", 2 * MB))) }
        for (i in 0 until 40) h.save("/r", t, 1000 + i * 100)
        h.save("/other", t, 5)
        h.times("/r").let { assertEquals(12, it.size); assertEquals(4900, it.first()); assertEquals(1000, it.last()) }
        val good = dir.listFiles()!!.first { it.name.endsWith("-1000.scan") }.readBytes()
        assertNotNull(History.parse(good))
        for (n in good.indices) assertNull("$n", History.parse(good.copyOf(n)))
        assertNull(History.parse(good + 1))
        h.clear()
        assertTrue(h.times("/r").isEmpty() && h.times("/other").isEmpty())
    }

    @Test fun spreadsheet() {
        val t = Tree("root", "/r")
        val top = t.append(ROOT, listOf(d("Fotos, été"), f("=1+1.txt", 7, 0), f("gone", 99)))
        t.append(top, listOf(f("a.jpg", 500, 0)))
        t.remove(top + 2)
        val out = StringWriter()
        assertEquals(3, writeCsv(t, ROOT, Metric.ON_DISK, null, out))
        val lines = out.toString().removePrefix("\uFEFF").trim().split("\r\n")
        assertEquals("\"Fotos, été\",Folder,500,500,1,2033-05-17 03:33,/r", lines[1])
        assertEquals("a.jpg,Images,500,500,,2033-05-18 03:33,\"/r/Fotos, été\"", lines[2])
        assertTrue(lines[3].startsWith("\"'=1+1.txt\","))
        val weights = analyse(t, Filter.parse(".jpg"), ROOT, Metric.ON_DISK, NOW).weights
        assertEquals(1, writeCsv(t, ROOT, Metric.ON_DISK, weights, StringWriter()))
    }
}
