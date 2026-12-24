package com.sauravtiwari.sauravscope

import com.sauravtiwari.sauravscope.core.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.nio.file.Files

private const val NOW = 2_000_000_000
private const val DAY = 86_400
private const val GB = 1L shl 30

class ExtrasTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun tree(): Tree {
        val t = Tree("Phone", "/s")
        fun dir(n: String) = Entry(n, Flag.DIR)
        fun file(n: String, b: Long, days: Int) = Entry(n, 0, b, b, NOW - days * DAY)
        val a = t.append(ROOT, listOf(dir("DCIM"), dir("Download"), dir("Music"), dir("Android"), file("loose.txt", 5, 1)))
        val h = t.append(a, listOf(dir("Holiday photos"), file("report.jpg", 900, 40)))
        t.append(h, listOf(file("beach.jpg", 5000, 400)))
        t.append(a + 1, listOf(file("report.pdf", 700, 2), file("my report.docx", 10, 200), file("Sportreporter.txt", 10, 1200)))
        t.append(a + 2, listOf(file("song.mp3", 90, 3)))
        t.append(a + 3, listOf(file("report.dat", 1, 3)))
        return t
    }

    @Test fun coloursByFolderAndAge() {
        val t = tree()
        val mains = mainFolders(t, ROOT)
        assertEquals(listOf("DCIM", "Download", "Music", "Android"), mains.map(t::name))
        val f = analyse(t, Filter.NONE, ROOT, Metric.ON_DISK, NOW, By.FOLDER)
        assertEquals(listOf(0, 1, 2, SLOTS, 3), f.groups.map { it.first })
        assertEquals(5900L, f.groups[0].second.bytes)
        val age = analyse(t, Filter.NONE, ROOT, Metric.ON_DISK, NOW, By.AGE)
        assertEquals(listOf(0, 1, 2, 3, 4), age.groups.map { it.first })
        for (i in 1 until t.count) if (!t.isDir(i)) {
            // Each age group holds exactly what its filter finds.
            val slot = ageSlot(t.mtime[i], NOW)
            AGE_GROUPS.forEachIndexed { g, (_, q) -> assertEquals("${t.name(i)} $q", g == slot, Filter.parse(q).matchesFile("", Category.OTHER, 1, t.mtime[i], NOW)) }
        }
        assertEquals(Category.IMAGE.ordinal, mainSlot(t, By.TYPE, mains[0], Metric.ON_DISK, NOW))
        assertEquals(0, paintSlot(t, By.FOLDER, ROOT, mains, 7, NOW))
    }

    @Test fun moreAndFewerSubfolders() {
        val t = tree()
        val area = Box(0f, 0f, 1000f, 1500f)
        val deep = (0 until DETAILS).map { d -> layout(t, ROOT, area, Metric.ON_DISK, null, LayoutStyle(1f, d)) }
        assertTrue(deep[0].all { it.depth == 0 })
        assertEquals(1, deep[1].maxOf { it.depth })
        assertTrue(deep[4].any { t.name(it.node) == "beach.jpg" })
        for (i in 1 until DETAILS) assertTrue("$i", deep[i].size >= deep[i - 1].size)
    }

    @Test fun findsNamesBestFirst() {
        val n = Names(5).also { it.add(tree()) }
        fun names(q: String) = n.find(q, 10, NOW).map { it.name }
        assertEquals(listOf("report.pdf", "report.jpg", "report.dat", "my report.docx", "Sportreporter.txt"), names("report"))
        assertEquals(listOf("beach.jpg"), names("beach holiday"))
        assertEquals(listOf("beach.jpg"), names("holiday .jpg"))
        assertEquals(listOf("beach.jpg"), names("type:image >1kb"))
        assertEquals(listOf("Holiday photos"), names("holiday"))
        assertEquals(listOf("report.jpg"), names("report -download -android"))
        assertTrue(names("").isEmpty() && names("nowhere").isEmpty())
        assertEquals("/s/DCIM/Holiday photos/beach.jpg", n.find("beach", 1, NOW)[0].path)
        val file = File(tmp.root, "names")
        n.save(file)
        val again = Names.load(file)!!
        assertEquals(n.count, again.count)
        assertEquals("/s/Download/report.pdf", again.find("report", 1, NOW)[0].path)
        file.writeBytes(file.readBytes().copyOf(60))
        assertNull(Names.load(file))
    }

    @Test fun warnsOncePerLevel() {
        var told = 0
        fun warned(gb: Double): Boolean = nextLevel(told, 128 * GB, (gb * GB).toLong()).also { told = it.second }.first
        assertFalse(warned(40.0))
        assertTrue(warned(9.0))
        assertFalse(warned(8.5) || warned(10.5) || warned(9.0))
        assertTrue(warned(3.5) && warned(1.0))
        assertFalse(warned(1.2) || warned(60.0))
        assertTrue(warned(9.0))
        assertEquals(80, reference(listOf(90 * DAY, 88 * DAY, 80 * DAY, 10 * DAY), 90 * DAY)!! / DAY)
        assertNull(reference(emptyList(), 5))
    }

    @Test fun permanentDeleteNeverFollowsLinks() {
        val volume = tmp.newFolder("volume")
        val kept = tmp.newFile("kept.txt")
        val dir = File(volume, "Old/inside").apply { mkdirs() }
        File(dir, "a.txt").writeText("x")
        try { Files.createSymbolicLink(File(dir, "link").toPath(), kept.toPath()) } catch (_: IOException) { /* Windows may refuse links. */ }
        val bin = Bin(volume)
        bin.eraseNow(File(volume, "Old"))
        assertTrue(!File(volume, "Old").exists() && kept.exists())
        File(volume, "DCIM").mkdir()
        for (bad in listOf(File(volume, "Old"), File(volume, "DCIM"), volume, kept, File(volume, "DCIM/../../kept.txt")))
            assertThrows(bad.path, IOException::class.java) { bin.eraseNow(bad) }
        assertTrue(kept.exists() && File(volume, "DCIM").exists())
    }

    @Test fun onlyTrustsTheProjectsOwnFiles() {
        assertTrue(isNewer("0.10.0", "0.9.9") && !isNewer("0.3.0", "0.3.0") && !isNewer("1.0", "0.1.0") && !isNewer("x", "0.1.0"))
        val good = Listing("SauravScope-1.2.3.apk", "$PROJECT/releases/download/v1.2.3/SauravScope-1.2.3.apk", 9, "sha256:" + "Ab".repeat(32))
        fun pick(f: Listing) = pickRelease("v1.2.3", "", listOf(f))!!.url
        assertEquals(good.url, pick(good))
        assertNull(pick(Listing(good.name, "https://example.com/SauravScope-1.2.3.apk", 9, good.digest)))
        assertNull(pick(Listing(good.name, good.url, 9, "")))
        assertNull(pick(Listing(good.name, good.url, 1L shl 40, good.digest)))
        assertNull(pickRelease("../evil", "", listOf(good)))
    }
}
