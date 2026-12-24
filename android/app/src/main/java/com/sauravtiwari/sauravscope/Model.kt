package com.sauravtiwari.sauravscope

import android.app.Application
import android.media.MediaScannerConnection
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.sauravtiwari.sauravscope.core.*
import com.sauravtiwari.sauravscope.ui.Choice
import com.sauravtiwari.sauravscope.ui.Face
import com.sauravtiwari.sauravscope.ui.Frame
import com.sauravtiwari.sauravscope.ui.FrameStyle
import com.sauravtiwari.sauravscope.ui.Skin
import com.sauravtiwari.sauravscope.ui.makeFrame
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread

enum class Theme { SYSTEM, LIGHT, DARK }
enum class Tab { MAP, LARGEST, TYPES, TOOLS }
enum class Tool(val title: String) { DUPLICATES("Duplicate files"), CLEANUP("Clean-up ideas"), CHANGES("What changed") }

/** Something to scan: a whole volume or one folder on it. */
class Place(val name: String, val dir: File, val volume: Volume) {
    val whole get() = dir == volume.dir
}

/** One scan and what is known about it. */
class Session(val place: Place, val tree: Tree, val scanner: Scanner, val filesNode: Int, val appsNode: Int?) {
    val appSizes = java.util.concurrent.ConcurrentHashMap<String, AppSize>()
    @Volatile var done = false
    /** When this scan went into the history. */
    var saved: Int? = null
    /** With and without apps are different maps, so their histories are separate. */
    val historyKey get() = place.dir.path + if (appsNode != null) "+apps" else ""
}

/** Prepares a scan. Whole phones include installed apps, if Android lets us see them. */
fun openSession(app: android.content.Context, place: Place): Session {
    val withApps = place.whole && place.volume.primary && Storage.hasUsageAccess(app)
    val path = place.dir.path
    val tree = if (withApps) Tree(place.name, "", Flag.DIR or Flag.VIRTUAL) else Tree(place.name, path)
    var files = ROOT
    if (withApps) files = tree.append(ROOT, listOf(Entry("Files", Flag.DIR, key = path), Entry("Apps", Flag.DIR or Flag.VIRTUAL, key = "")))
    val bin = place.volume.dir.path + "/" + Bin.NAME
    return Session(place, tree, Scanner(tree, listOf(files to path), AndroidLister, { it == bin }), files, if (withApps) files + 1 else null)
}

/** Runs the scan to its end. Not on the main thread. */
fun Session.finish(app: android.content.Context) {
    scanner.start().await()
    if (appsNode == null || scanner.cancelled) return
    // What Android counts as app data but the scan has already listed as files.
    val shared = HashMap<String, Long>()
    tree.read {
        val android = tree.kids(filesNode).firstOrNull { tree.name(it) == "Android" } ?: return@read
        for (group in tree.kids(android)) for (k in tree.kids(group)) shared.merge(tree.name(k), tree.alloc[k], Long::plus)
    }
    val entries = Storage.apps(app, appSizes) { shared[it] ?: 0L }
    tree.write { tree.append(appsNode, entries) }
}

/** Where a check for updates stands. */
sealed interface Updating {
    data object Checking : Updating
    data object Newest : Updating
    class Ready(val release: Release) : Updating
    class Loading(val release: Release, val done: Float) : Updating
    data object Installing : Updating
    class Failed(val why: String) : Updating
}

class BinRow(val bin: Bin, val item: Bin.Item, val bytes: Long)

class Notice(val text: String, val undo: (() -> Unit)? = null)

class Model(app: Application) : AndroidViewModel(app) {
    private val prefs = app.getSharedPreferences("settings", 0)

    var fileAccess by mutableStateOf(false); private set
    var usageAccess by mutableStateOf(false); private set
    var volumes by mutableStateOf(emptyList<Volume>()); private set
    var binRows by mutableStateOf(emptyList<BinRow>()); private set

    var session by mutableStateOf<Session?>(null); private set
    var scanning by mutableStateOf(false); private set
    var view by mutableIntStateOf(ROOT); private set
    var selected by mutableStateOf<Int?>(null)
    var query by mutableStateOf(""); private set
    var filter by mutableStateOf(Filter.NONE); private set
    var tab by mutableStateOf(Tab.MAP)
    var notice by mutableStateOf<Notice?>(null)

    var frame by mutableStateOf<Frame?>(null); private set
    var analysis by mutableStateOf<Analysis?>(null); private set

    var theme by mutableStateOf(Theme.entries.getOrElse(prefs.getInt("theme", 0)) { Theme.SYSTEM }); private set
    var metric by mutableStateOf(Metric.entries.getOrElse(prefs.getInt("metric", 0)) { Metric.ON_DISK }); private set

    var look by mutableStateOf(
        Choice(
            Skin.entries.find { it.name == prefs.getString("skin", null) } ?: Skin.CLASSIC,
            prefs.getInt("tint", 0), prefs.getFloat("clear", 0.5f), prefs.getBoolean("distinct", false),
        ),
    ); private set
    var face by mutableStateOf(Face.entries.find { it.name == prefs.getString("face", null) } ?: Face.SYSTEM); private set
    var type by mutableStateOf(face.load(app.assets)); private set
    var by by mutableStateOf(By.entries.getOrElse(prefs.getInt("by", 0)) { By.TYPE }); private set
    var detail by mutableIntStateOf(prefs.getInt("detail", DETAIL).coerceIn(0, DETAILS - 1)); private set
    var showPictures by mutableStateOf(prefs.getBoolean("pictures", false)); private set
    val pictures = Pictures(viewModelScope)
    var watching by mutableStateOf(prefs.getBoolean("watch", false)); private set

    var finding by mutableStateOf(false)
    /** Grows when the app is opened for something, so whatever covers it can go away. */
    var called by mutableIntStateOf(0)
    var names by mutableStateOf<Names?>(null); private set
    var listing by mutableStateOf(false); private set
    /** Paths moved away since the list of names was made. */
    var gone by mutableStateOf(emptySet<String>()); private set

    var updating by mutableStateOf<Updating?>(null); private set
    private var update: Job? = null

    var tool by mutableStateOf<Tool?>(null); private set
    var ticked by mutableStateOf(emptySet<Int>())
    var moving by mutableStateOf(false); private set
    /** Grows when items leave or return, so lists know to refresh. */
    var changedAt by mutableIntStateOf(0); private set
    var search by mutableStateOf<DuplicateSearch?>(null); private set
    var searched by mutableStateOf(""); private set
    var duplicates by mutableStateOf<Duplicates?>(null); private set
    var ideas by mutableStateOf<List<Suggestion>?>(null); private set
    var pastTimes by mutableStateOf(emptyList<Int>()); private set
    var pastTime by mutableStateOf<Int?>(null); private set
    var changes by mutableStateOf<Changes?>(null); private set
    var pastMissing by mutableStateOf(false); private set
    var remember by mutableStateOf(prefs.getBoolean("history", true)); private set
    private val history = History(File(app.filesDir, "history"))

    private var area = Box(0f, 0f, 0f, 0f)
    private var density = 1f
    private val wake = Channel<Unit>(Channel.CONFLATED)
    private var ticker: Job? = null

    init {
        viewModelScope.launch { for (x in wake) recompute() }
    }

    /** Access can change whenever the user leaves for Settings. */
    fun onResume() {
        val app = getApplication<Application>()
        fileAccess = Storage.hasFileAccess(app)
        usageAccess = Storage.hasUsageAccess(app)
        volumes = Storage.volumes(app)
        loadBin()
    }

    fun useTheme(t: Theme) { theme = t; prefs.edit().putInt("theme", t.ordinal).apply() }
    fun useMetric(m: Metric) { metric = m; prefs.edit().putInt("metric", m.ordinal).apply(); wake.trySend(Unit) }

    fun useLook(l: Choice) {
        look = l
        prefs.edit().putString("skin", l.skin.name).putInt("tint", l.tint).putFloat("clear", l.clear).putBoolean("distinct", l.distinct).apply()
    }
    fun useFace(f: Face) { face = f; type = f.load(getApplication<Application>().assets); prefs.edit().putString("face", f.name).apply(); wake.trySend(Unit) }
    fun useBy(b: By) { by = b; prefs.edit().putInt("by", b.ordinal).apply(); wake.trySend(Unit) }
    fun useDetail(d: Int) { detail = d.coerceIn(0, DETAILS - 1); prefs.edit().putInt("detail", detail).apply(); wake.trySend(Unit) }
    fun usePictures(on: Boolean) { showPictures = on; if (!on) pictures.clear(); prefs.edit().putBoolean("pictures", on).apply(); wake.trySend(Unit) }
    fun useWatch(on: Boolean) { watching = on; prefs.edit().putBoolean("watch", on).apply(); WatchJob.set(getApplication(), on) }

    fun setArea(w: Float, h: Float, dp: Float) {
        if (area.w == w && area.h == h && density == dp) return
        area = Box(0f, 0f, w, h)
        density = dp
        wake.trySend(Unit)
    }

    fun search(q: String) {
        query = q
        filter = Filter.parse(q)
        wake.trySend(Unit)
    }

    // ---- scanning ----

    /** [keep] lists folder names to return to once they have been found again. */
    fun scan(place: Place, keep: List<String> = emptyList(), then: (() -> Unit)? = null) {
        close(keep.isNotEmpty())
        val app = getApplication<Application>()
        val s = openSession(app, place)
        val tree = s.tree
        session = s
        scanning = true
        thread(name = "scan-finish", isDaemon = true) {
            s.finish(app)
            s.done = true
        }
        ticker = viewModelScope.launch {
            var seen = -1L
            while (true) {
                val done = s.done
                val v = tree.version
                if (keep.isNotEmpty() && view == ROOT) view = tree.read { tree.find(keep) }
                if (v != seen || done) { seen = v; recompute() }
                if (done) break
                delay(350)
            }
            scanning = false
            saveScan(s)
            then?.invoke()
        }
    }

    fun rescan() {
        val s = session ?: return
        val names = s.tree.read { s.tree.chain(view).drop(1).map(s.tree::name) }
        val v = volumes.find { it.dir == s.place.volume.dir } ?: s.place.volume
        scan(Place(s.place.name, s.place.dir, v), names)
    }

    fun stopScan() { session?.scanner?.cancel() }

    /** Leaves the map. */
    fun close(keepFilter: Boolean = false) {
        ticker?.cancel()
        session?.scanner?.cancel()
        session = null
        scanning = false
        frame = null
        analysis = null
        pictures.clear()
        view = ROOT
        selected = null
        closeTool()
        duplicates = null
        ideas = null
        if (!keepFilter) { query = ""; filter = Filter.NONE; tab = Tab.MAP }
    }

    private suspend fun recompute() {
        val s = session ?: return
        val v = view; val f = filter; val m = metric; val a = area; val d = density
        val now = now()
        val b = by; val step = detail; val face = type; val pics = showPictures
        val (an, fr) = withContext(Dispatchers.Default) {
            val an = analyse(s.tree, f, v, m, now, b)
            an to if (a.w > 0) makeFrame(s.tree, v, a, an.weights, d, FrameStyle(m, b, an.mains, step, face, pics, now)) else null
        }
        // A newer request is already waiting if anything changed meanwhile.
        if (s !== session || v != view) return
        analysis = an
        if (fr != null) frame = fr
    }

    // ---- moving around ----

    fun go(node: Int) {
        val t = session?.tree ?: return
        if (!t.read { t.isDir(node) }) return
        view = node
        selected = null
        wake.trySend(Unit)
    }

    /** Up one folder. Returns false at the top. */
    fun up(): Boolean {
        val t = session?.tree ?: return false
        if (view == ROOT) return false
        go(t.read { t.parent[view] })
        return true
    }

    // ---- tools ----

    fun useHistory(on: Boolean) {
        remember = on
        prefs.edit().putBoolean("history", on).apply()
        session?.let { if (!scanning) saveScan(it) }
    }

    fun forgetScans() {
        history.clear()
        pastTimes = emptyList()
        changes = null
        notice = Notice("Earlier scans forgotten")
        // The scan on screen is then remembered afresh.
        session?.let { it.saved = null; if (!scanning) saveScan(it) }
    }

    private fun saveScan(s: Session) {
        if (!remember || s.scanner.cancelled || s.saved != null) return
        val now = now()
        s.saved = now
        // Losing a record is not worth interrupting anyone.
        viewModelScope.launch(Dispatchers.IO) { try { history.save(s.historyKey, s.tree, now) } catch (_: IOException) { } }
    }

    fun openTool(t: Tool) {
        val s = session ?: return
        tool = t
        ticked = emptySet()
        when (t) {
            Tool.DUPLICATES -> if (duplicates == null) findDuplicates()
            Tool.CLEANUP -> viewModelScope.launch {
                val m = metric
                val found = withContext(Dispatchers.Default) {
                    suggest(s.tree, s.filesNode, s.place.volume.dir.path + "/Download", m, now(), ::canBin)
                }
                if (s === session) ideas = found
            }
            Tool.CHANGES -> {
                pastTimes = history.times(s.historyKey) - setOfNotNull(s.saved)
                changes = null
                val time = pastTime?.takeIf { it in pastTimes } ?: pastTimes.firstOrNull()
                if (time != null) compareWith(time)
            }
        }
    }

    fun closeTool() {
        tool = null
        ticked = emptySet()
        search?.cancel()
        search = null
    }

    fun tick(i: Int) { ticked = if (i in ticked) ticked - i else ticked + i }

    /** Where an item is, below the scanned place. */
    fun placeOf(i: Int): String {
        val s = session ?: return ""
        return s.tree.read { s.tree.path(i) }.removePrefix(s.place.dir.path + "/")
    }

    /** Shows an item in the map. */
    fun reveal(i: Int) {
        val t = session?.tree ?: return
        if (t.read { t.isRemoved(i) }) return
        closeTool()
        tab = Tab.MAP
        go(t.read { t.parent[i] })
        selected = i
    }

    fun findDuplicates() {
        val s = session ?: return
        search?.cancel()
        duplicates = null
        ticked = emptySet()
        searched = s.tree.read { s.tree.name(view) }
        val run = DuplicateSearch(s.tree, view)
        search = run
        viewModelScope.launch {
            val found = withContext(Dispatchers.IO) { run.run() }
            if (search === run) { duplicates = found; search = null }
        }
    }

    fun compareWith(time: Int) {
        val s = session ?: return
        pastTime = time
        val v = view; val m = metric
        viewModelScope.launch {
            val past = withContext(Dispatchers.IO) { history.load(s.historyKey, time) }
            val found = past?.let { withContext(Dispatchers.Default) { compare(s.tree, v, it, m) } }
            if (s !== session || pastTime != time) return@launch
            changes = found
            pastMissing = past != null && found == null
            if (past == null) {
                pastTimes = pastTimes - time
                notice = Notice("That earlier scan could not be read.")
            }
        }
    }

    fun exportName(): String {
        val t = session?.tree ?: return "SauravScope.csv"
        return "SauravScope " + t.read { t.name(view) }.replace(Regex("""[\\/:*?"<>|]"""), "") + ".csv"
    }

    fun export(to: Uri) {
        val s = session ?: return
        val v = view; val f = filter; val m = metric
        viewModelScope.launch {
            notice = try {
                val rows = withContext(Dispatchers.IO) {
                    val weights = if (f.isEmpty) null else analyse(s.tree, f, v, m, now()).weights
                    val out = getApplication<Application>().contentResolver.openOutputStream(to, "wt") ?: throw IOException("It could not be opened.")
                    out.bufferedWriter().use { writeCsv(s.tree, v, m, weights, it) }
                }
                Notice("Saved ${plural(rows, "row", "rows")}")
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                Notice("The spreadsheet was not saved. ${e.message}")
            }
        }
    }

    /** Whether a file still has the size and time the scan saw. */
    private fun unchanged(s: Session, i: Int): Boolean {
        val (path, size, time) = s.tree.read { Triple(s.tree.path(i), s.tree.size[i], s.tree.mtime[i]) }
        val f = File(path)
        return f.isFile && f.length() == size && (f.lastModified() / 1000).toInt() == time
    }

    /** Moves the chosen items to the bin. Each is looked at once more first. */
    fun moveTicked() {
        val s = session ?: return
        val t = s.tree
        val nodes = ticked.toList()
        val groups = if (tool == Tool.DUPLICATES) duplicates?.groups.orEmpty() else null
        val bin = Bin(s.place.volume.dir)
        moving = true
        viewModelScope.launch {
            val moved = ArrayList<Pair<Int, Bin.Item>>()
            val failed = ArrayList<String>()
            withContext(Dispatchers.IO) {
                for (i in nodes) {
                    val (path, name, dir) = t.read { Triple(t.path(i), t.name(i), t.isDir(i)) }
                    try {
                        if (!dir && !unchanged(s, i)) throw IOException("It changed since the scan.")
                        val copies = groups?.let { g -> g.firstOrNull { i in it.files }?.files.orEmpty() }
                        if (copies != null && copies.none { it !in nodes && !t.read { t.isRemoved(it) } && unchanged(s, it) })
                            throw IOException("Its other copy changed or is gone.")
                        moved += i to bin.put(File(path))
                        t.write { t.remove(i) }
                        rescanMedia(File(path))
                    } catch (e: IOException) {
                        failed += "“$name”: ${e.message}"
                    }
                }
            }
            moving = false
            ticked = emptySet()
            selected = null
            // The open folder may have gone with the rest.
            while (s === session && view != ROOT && t.read { t.isRemoved(view) }) view = t.read { t.parent[view] }
            val text = "Moved ${plural(moved.size, "item", "items")} to the bin" + if (failed.isEmpty()) "" else ". ${failed.size} not moved. ${failed[0]}"
            notice = Notice(text, if (moved.isEmpty()) null else { { putBack(s, bin, moved) } })
            refresh()
        }
    }

    private fun putBack(s: Session, bin: Bin, items: List<Pair<Int, Bin.Item>>) = viewModelScope.launch {
        var failed = 0
        withContext(Dispatchers.IO) {
            for ((node, item) in items) try {
                val back = bin.restore(item)
                rescanMedia(back)
                if (back == item.origin) s.tree.write { s.tree.putBack(node) }
            } catch (_: IOException) {
                failed++
            }
        }
        notice = Notice(if (failed == 0) "Put ${plural(items.size, "item", "items")} back" else "$failed could not be put back. They are still in the bin.")
        refresh()
    }.let { }

    private fun refresh() {
        changedAt++
        wake.trySend(Unit)
        loadBin()
    }

    // ---- bin ----

    fun canBin(node: Int): Boolean {
        val s = session ?: return false
        return s.tree.read {
            if (node == ROOT || s.tree.flags[node] and (Flag.APP or Flag.VIRTUAL or Flag.REMOVED) != 0) false
            else !Bin.isProtected(File(s.tree.path(node)).relativeTo(s.place.volume.dir).path)
        }
    }

    fun moveToBin(node: Int) {
        val s = session ?: return
        val (path, name) = s.tree.read { s.tree.path(node) to s.tree.name(node) }
        val bin = Bin(s.place.volume.dir)
        viewModelScope.launch {
            try {
                val item = withContext(Dispatchers.IO) { bin.put(File(path)).also { rescanMedia(File(path)) } }
                withContext(Dispatchers.Default) { s.tree.write { s.tree.remove(node) } }
                if (selected == node) selected = null
                if (s === session && s.tree.read { s.tree.isWithin(view, node) }) go(s.tree.read { s.tree.parent[node] })
                notice = Notice("Moved “$name” to the bin") {
                    viewModelScope.launch {
                        try {
                            val back = withContext(Dispatchers.IO) { bin.restore(item).also(::rescanMedia) }
                            if (back.path == path) s.tree.write { s.tree.putBack(node) } else if (s === session) rescan()
                            notice = Notice("Put “${back.name}” back")
                        } catch (e: IOException) {
                            notice = Notice("Could not put it back. ${e.message}")
                        }
                        wake.trySend(Unit)
                        loadBin()
                    }
                }
            } catch (e: IOException) {
                notice = Notice("“$name” was not moved. ${e.message}")
            }
            wake.trySend(Unit)
            loadBin()
        }
    }

    /** Deletes an item for good, after the person was asked. */
    fun eraseNow(node: Int) {
        val s = session ?: return
        val (path, name) = s.tree.read { s.tree.path(node) to s.tree.name(node) }
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { Bin(s.place.volume.dir).eraseNow(File(path)); rescanMedia(File(path)) }
                withContext(Dispatchers.Default) { s.tree.write { s.tree.remove(node) } }
                if (selected == node) selected = null
                if (s === session && s.tree.read { s.tree.isWithin(view, node) }) go(s.tree.read { s.tree.parent[node] })
                notice = Notice("Deleted “$name” for good")
                volumes = Storage.volumes(getApplication())
            } catch (e: IOException) {
                notice = Notice("“$name” was not deleted completely. ${e.message}")
                if (s === session && !scanning) rescan()
            }
            refresh()
        }
    }

    // ---- finding files ----

    private val namesFile get() = File(getApplication<Application>().cacheDir, "names")

    /** Gets the list of names ready: the saved one at once, and a fresh one if it is old. */
    fun prepareNames() {
        if (listing || !fileAccess) return
        listing = true
        viewModelScope.launch {
            val old = names ?: withContext(Dispatchers.IO) { Names.load(namesFile) }
            names = old
            if (old == null || now() - old.time > 600 || gone.isNotEmpty()) {
                val places = volumes.map { Place(it.name, it.dir, it) }
                val fresh = withContext(Dispatchers.IO) {
                    val out = Names(now())
                    for (p in places) {
                        val t = Tree(p.name, p.dir.path)
                        val bin = p.dir.path + "/" + Bin.NAME
                        Scanner(t, listOf(ROOT to p.dir.path), AndroidLister, { it == bin }).start().await()
                        out.add(t)
                    }
                    // Without the file, the next search only starts more slowly.
                    try { out.save(namesFile) } catch (_: IOException) { }
                    out
                }
                gone = emptySet()
                names = fresh
            }
            listing = false
        }
    }

    private fun volumeOf(path: String) = volumes.filter { path.startsWith(it.dir.path + "/") }.maxByOrNull { it.dir.path.length }

    fun canBin(path: String): Boolean = volumeOf(path)?.let { !Bin.isProtected(File(path).relativeTo(it.dir).path) } ?: false

    fun moveToBin(path: String) = change(path) { bin, f ->
        val item = bin.put(f)
        Notice("Moved “${f.name}” to the bin") {
            viewModelScope.launch {
                notice = try {
                    val back = withContext(Dispatchers.IO) { bin.restore(item).also(::rescanMedia) }
                    gone = gone - path
                    Notice("Put “${back.name}” back")
                } catch (e: IOException) { Notice("Could not put it back. ${e.message}") }
                loadBin()
            }
        }
    }

    fun eraseNow(path: String) = change(path) { bin, f -> bin.eraseNow(f); Notice("Deleted “${f.name}” for good") }

    private fun change(path: String, act: (Bin, File) -> Notice) {
        val v = volumeOf(path) ?: return
        val f = File(path)
        viewModelScope.launch {
            notice = try {
                val said = withContext(Dispatchers.IO) { act(Bin(v.dir), f).also { rescanMedia(f) } }
                gone = gone + path
                said
            } catch (e: IOException) { Notice("“${f.name}” is still there. ${e.message}") }
            loadBin()
        }
    }

    /** Opens the map of the folder around an item, with the item selected. */
    fun showOnMap(path: String) {
        val v = volumeOf(path) ?: return
        val dir = File(path).parentFile ?: return
        finding = false
        scan(Place(if (dir == v.dir) v.name else dir.name, dir, v)) {
            val t = session?.tree ?: return@scan
            selected = t.read { t.kids(ROOT).firstOrNull { t.path(it) == path } }
        }
    }

    /** From a low-space warning: scans that volume and shows what changed. */
    fun showChanges(volume: String) {
        val v = volumes.find { it.dir.path == volume } ?: return
        finding = false
        scan(Place(v.name, v.dir, v)) { openTool(Tool.CHANGES) }
    }

    // ---- updates ----

    fun checkForUpdate() {
        if (updating is Updating.Loading) return
        updating = Updating.Checking
        update = viewModelScope.launch {
            updating = try {
                val r = withContext(Dispatchers.IO) { Updater.latest() }
                if (isNewer(r.version, BuildConfig.VERSION_NAME)) Updating.Ready(r) else Updating.Newest
            } catch (e: IOException) {
                Updating.Failed(if (e is java.net.UnknownHostException) "There is no internet connection." else "${e.message}")
            }
        }
    }

    fun installUpdate(r: Release) {
        updating = Updating.Loading(r, 0f)
        update = viewModelScope.launch {
            val app = getApplication<Application>()
            val job = coroutineContext[Job]
            var shown = 0f
            updating = try {
                val file = withContext(Dispatchers.IO) {
                    Updater.download(app, r, { job?.isCancelled == true }) { p ->
                        if (p - shown > 0.01f || p >= 1f) { shown = p; viewModelScope.launch { if (updating is Updating.Loading) updating = Updating.Loading(r, p) } }
                    }
                }
                withContext(Dispatchers.IO) { Updater.install(app, file) { updating = Updating.Failed(it) } }
                Updating.Installing
            } catch (e: IOException) { Updating.Failed("${e.message}") }
        }
    }

    fun closeUpdate() { update?.cancel(); updating = null }

    fun restore(row: BinRow) = viewModelScope.launch {
        notice = try {
            val back = withContext(Dispatchers.IO) { row.bin.restore(row.item).also(::rescanMedia) }
            Notice("Put back in ${back.parentFile?.name}")
        } catch (e: IOException) {
            Notice("Could not put it back. ${e.message}")
        }
        loadBin()
        if (session != null) rescan()
    }

    fun erase(rows: List<BinRow>) = viewModelScope.launch {
        val ok = withContext(Dispatchers.IO) { rows.groupBy { it.bin }.all { (b, r) -> b.erase(r.map { it.item }) } }
        notice = Notice(if (ok) "Freed ${formatBytes(rows.sumOf { it.bytes })}" else "Some items could not be deleted.")
        volumes = Storage.volumes(getApplication())
        loadBin()
    }

    private fun loadBin() {
        if (!fileAccess) return
        val dirs = volumes.map { it.dir }
        viewModelScope.launch {
            binRows = withContext(Dispatchers.IO) {
                dirs.flatMap { d ->
                    val b = Bin(d)
                    b.items().map { i -> BinRow(b, i, i.stored.walk().filter { it.isFile }.sumOf { it.length() }) }
                }
            }
        }
    }

    /** Tells galleries and players that a file came or went. */
    private fun rescanMedia(f: File) = MediaScannerConnection.scanFile(getApplication(), arrayOf(f.path), null, null)

    override fun onCleared() { session?.scanner?.cancel() }

    companion object {
        fun now() = (System.currentTimeMillis() / 1000).toInt()
    }
}
