package com.sauravtiwari.sauravscope

import com.sauravtiwari.sauravscope.core.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.attribute.BasicFileAttributes
import kotlin.math.abs

private const val MB = 1L shl 20
private const val NOW = 2_000_000_000
private const val DAY = 86_400

/** Plain Java stand-in for the Android lister. */
private object JvmLister : Lister {
    override fun list(path: String) = File(path).listFiles()?.map {
        val a = Files.readAttributes(it.toPath(), BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
        Listed(it.name, a.isDirectory, a.isSymbolicLink || a.isOther, a.size(), a.size(), (a.lastModifiedTime().toMillis() / 1000).toInt(), null)
    }
}

class CoreTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun file(path: String, len: Int) = File(tmp.root, path).apply { parentFile!!.mkdirs(); writeBytes(ByteArray(len)) }

    private fun scan(lister: Lister = JvmLister, skip: (String) -> Boolean = { false }): Scanner {
        val t = Tree("root", tmp.root.path)
        return Scanner(t, listOf(ROOT to tmp.root.path), lister, skip).start().also { it.await() }
    }

    private fun Tree.child(dir: Int, name: String) = kids(dir).first { name(it) == name }

    // ---- scan totals ----

    @Test fun totalsMatchAPlainWalk() {
        for (d in 0..9) for (f in 0..19) file("d$d/s${f % 3}/f$f.bin", d * 500 + f * 7)
        file("top.txt", 999)
        File(tmp.root, "empty").mkdir()
        val s = scan()
        val t = s.tree
        val all = tmp.root.walk().filter { it != tmp.root }.toList()
        assertEquals(all.filter { it.isFile }.sumOf { it.length() }, t.size[ROOT])
        assertEquals(all.count { it.isFile }, t.files[ROOT])
        assertEquals(all.count { it.isDirectory }, t.dirs[ROOT])
        for (i in 0 until t.count) if (t.isDir(i)) assertEquals(t.size[i], t.kids(i).sumOf { t.size[it] })
        assertTrue(s.finished && !s.cancelled)
    }

    @Test fun manyNodesSurviveArrayGrowth() {
        val lister = object : Lister {
            override fun list(path: String) = when (path.count { it == '/' }) {
                0 -> List(50) { Listed("d$it", true, false, 0, 0, 0, null) }
                else -> List(1000) { Listed("f$it.jpg", false, false, 3, 4, 0, null) }
            }
        }
        val t = Tree("r", "r")
        Scanner(t, listOf(ROOT to "r"), lister).start().await()
        assertEquals(50_000, t.files[ROOT])
        assertEquals(150_000L, t.size[ROOT])
        assertEquals(200_000L, t.alloc[ROOT])
    }

    @Test fun linksUnreadableAndHardLinks() {
        val lister = object : Lister {
            override fun list(path: String) = when (path) {
                "r" -> listOf(
                    Listed("loop", true, true, 9, 9, 0, null),
                    Listed("secret", true, false, 0, 0, 0, null),
                    Listed("a.bin", false, false, 100, 128, 0, "id1"),
                    Listed("b.bin", false, false, 100, 128, 0, "id1"),
                )
                "r/secret" -> null
                else -> error("followed $path")
            }
        }
        val t = Tree("r", "r")
        Scanner(t, listOf(ROOT to "r"), lister).start().await()
        assertEquals(100L, t.size[ROOT])
        assertEquals(2, t.files[ROOT])
        assertEquals(listOf("r/secret"), t.unreadable.map { t.path(it) })
    }

    @Test fun skippedFoldersAreLeftOut() {
        file("${Bin.NAME}/x/item", 5000)
        file("a.txt", 10)
        assertEquals(10L, scan(skip = { it.endsWith(Bin.NAME) }).tree.size[ROOT])
    }

    @Test fun cancelStops() {
        val slow = object : Lister {
            override fun list(path: String): List<Listed> { Thread.sleep(5); return List(4) { Listed("d$it", true, false, 0, 0, 0, null) } }
        }
        val s = Scanner(Tree("r", "r"), listOf(ROOT to "r"), slow).start()
        Thread.sleep(50)
        s.cancel()
        s.await()
        assertTrue(s.cancelled)
    }

    @Test fun removingUpdatesTotalsOnce() {
        file("a/b/one", 1000); file("a/b/two", 2000); file("a/three", 4000)
        val t = scan().tree
        val a = t.child(ROOT, "a")
        val b = t.child(a, "b")
        t.remove(b); t.remove(b); t.remove(t.child(b, "one"))
        assertEquals(4000L, t.size[ROOT])
        assertEquals(1, t.files[ROOT])
        assertEquals(1, t.dirs[ROOT])
        t.putBack(b); t.putBack(b)
        assertEquals(7000L, t.size[ROOT])
        assertEquals(3, t.files[ROOT])
        assertEquals(2, t.dirs[ROOT])
    }

    // ---- filters ----

    private fun sample(): Tree {
        val t = Tree("Data", "/s")
        val f = t.append(ROOT, listOf(Entry("Movies", Flag.DIR), Entry("Work", Flag.DIR), Entry("a.jpg", 0, 40 * MB, 40 * MB, NOW - DAY / 2)))
        t.append(f, listOf(
            Entry("Trip.MP4", 0, 700 * MB, 700 * MB, NOW - 400 * DAY),
            Entry("clip.mkv", 0, 100 * MB, 100 * MB, NOW - 2 * DAY),
            Entry("notes.txt", 0, MB, MB, NOW - 2 * DAY),
        ))
        t.append(f + 1, listOf(Entry("old.zip", 0, 300 * MB, 300 * MB, NOW - 800 * DAY)))
        return t
    }

    private fun matches(q: String): List<String> {
        val t = sample()
        return analyse(t, Filter.parse(q), ROOT, Metric.LOGICAL, NOW).largest.map { t.name(it) }
    }

    @Test fun filters() {
        assertEquals(listOf("Trip.MP4"), matches("*.mp4"))
        assertEquals(listOf("Trip.MP4"), matches("tr?p*"))
        assertEquals(listOf("Trip.MP4", "clip.mkv"), matches("type:video"))
        assertEquals(listOf("Trip.MP4", "clip.mkv", "a.jpg"), matches("type:video .jpg"))
        assertEquals(listOf("Trip.MP4", "old.zip"), matches(">100.5mb"))
        assertEquals(listOf("old.zip", "clip.mkv"), matches("size:>50mb <400mb"))
        assertEquals(listOf("Trip.MP4", "old.zip"), matches("older:1y"))
        assertEquals(listOf("a.jpg"), matches("newer:1d"))
        assertEquals(listOf("clip.mkv"), matches("movies clip"))
        assertEquals(listOf("old.zip", "a.jpg"), matches("-movies"))
        assertEquals(emptyList<String>(), matches("data"))
    }

    @Test fun badTokensAreReported() {
        val f = Filter.parse(">huge older:soon type:nope")
        assertEquals(3, f.problems.size)
        assertTrue(f.isEmpty)
        assertEquals("\"my trip\" >1gb", Filter.replace("\"my trip\" >10mb", ">1gb") { it.startsWith(">") })
    }

    @Test fun analysisFollowsViewAndFilter() {
        val t = sample()
        val a = analyse(t, Filter.parse("type:video"), ROOT, Metric.ON_DISK, NOW)
        assertEquals(800 * MB, a.weights!![ROOT])
        val work = analyse(t, Filter.NONE, t.child(ROOT, "Work"), Metric.ON_DISK, NOW)
        assertNull(work.weights)
        assertEquals(300 * MB, work.total.bytes)
        t.remove(t.child(ROOT, "Movies"))
        assertEquals(340 * MB, analyse(t, Filter.NONE, ROOT, Metric.ON_DISK, NOW).total.bytes)
    }

    // ---- layout ----

    private val area = Box(5f, 7f, 1005f, 1807f)
    private fun Box.inside(o: Box) = l >= o.l - .1f && t >= o.t - .1f && r <= o.r + .1f && b <= o.b + .1f

    @Test fun squarifyFillsTheAreaInProportion() {
        val w = DoubleArray(60) { (60.0 - it) * (60 - it) }
        val boxes = squarify(w, area)
        val whole = area.w.toDouble() * area.h
        boxes.forEachIndexed { i, b ->
            assertTrue(b.inside(area))
            assertTrue(abs(b.w.toDouble() * b.h - w[i] / w.sum() * whole) < whole * 1e-4)
            for (o in boxes.drop(i + 1))
                assertTrue(minOf(b.r, o.r) - maxOf(b.l, o.l) < .1f || minOf(b.b, o.b) - maxOf(b.t, o.t) < .1f)
        }
        assertTrue(squarify(doubleArrayOf(), area).isEmpty())
        assertTrue(squarify(doubleArrayOf(1e15, 1.0), area).all { it.inside(area) })
    }

    @Test fun nestedLayoutStaysInsideParentsAndMergesTinyItems() {
        val t = sample()
        val tiles = layout(t, ROOT, area, Metric.ON_DISK, null, LayoutStyle(2f))
        for (x in tiles) assertTrue(x.box.inside(if (x.parent < 0) area else tiles[x.parent].box))
        assertEquals(Kind.FOLDER, tiles.first { t.name(it.node) == "Movies" }.kind)

        val big = Tree("r", "r")
        big.append(ROOT, listOf(Entry("big", 0, 1_000_000, 1_000_000)) + List(5000) { Entry("$it", 0, 20, 20) })
        val merged = layout(big, ROOT, area, Metric.ON_DISK, null, LayoutStyle(2f))
        assertEquals(listOf(Kind.FILE, Kind.REST), merged.map { it.kind })
        assertEquals(5000, merged[1].items)
        assertEquals(big.alloc[ROOT], merged.sumOf { it.bytes })
    }

    // ---- bin ----

    @Test fun binMovesAndRestores() {
        val bin = Bin(tmp.root)
        val f = file("docs/report.final.pdf", 1234)
        bin.put(f)
        assertFalse(f.exists())
        file("docs/report.final.pdf", 5)
        val back = bin.restore(bin.items().single())
        assertEquals("report.final (1).pdf", back.name)
        assertEquals(1234L, back.length())
        assertEquals(5L, f.length())
        assertTrue(bin.items().isEmpty())
    }

    @Test fun binTakesFoldersAndErasesOnlyItsOwn() {
        val bin = Bin(tmp.root)
        file("album/1.jpg", 10); file("album/2.jpg", 20); val keep = file("keep.jpg", 30)
        bin.put(File(tmp.root, "album"))
        val item = bin.items().single()
        assertEquals(2, item.stored.listFiles()!!.size)
        assertTrue(bin.erase(listOf(item)))
        assertTrue(bin.items().isEmpty() && keep.exists())
    }

    @Test fun binRefusesPlacesOutsideItsVolume() {
        val bin = Bin(tmp.newFolder("vol"))
        val other = file("elsewhere.txt", 1)
        assertThrows(java.io.IOException::class.java) { bin.put(other) }
        assertThrows(java.io.IOException::class.java) { bin.put(File(tmp.root, "vol/missing")) }
        assertTrue(other.exists() && bin.items().isEmpty())
    }

    @Test fun foldersAndroidNeedsAreProtected() {
        for (p in listOf("", "DCIM", "download", "Android", "Android/media", "a/../..", "${Bin.NAME}/x"))
            assertTrue(p, Bin.isProtected(p))
        for (p in listOf("DCIM/Camera", "Android/media/com.app", "My stuff", "notes.txt")) assertFalse(p, Bin.isProtected(p))
        val bin = Bin(tmp.root)
        val f = file("DCIM/a.jpg", 9)
        assertThrows(java.io.IOException::class.java) { bin.put(f.parentFile!!) }
        assertTrue(f.exists())
    }

    @Test fun formats() {
        assertEquals("1.50 GB", formatBytes(3 * 512 * MB))
        assertEquals("1.00 MB", formatBytes(MB - 1))
        assertEquals("<0.1%", formatPercent(1, 100_000))
        assertEquals("2 days ago", formatAge(NOW - 2 * DAY - 5, NOW))
    }
}
