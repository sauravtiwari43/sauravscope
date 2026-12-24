package com.sauravtiwari.sauravscope.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sauravtiwari.sauravscope.*
import com.sauravtiwari.sauravscope.core.*
import kotlinx.coroutines.delay
import java.io.File

private enum class Overlay { FILTER, SETTINGS, CONFIRM_BIN, CONFIRM_MANY, CONFIRM_ERASE, UNREADABLE, MORE, CONFIRM_DELETE, FOUND, BIN_FOUND, UPDATE }

@Composable
fun Root(m: Model, out: Outside) {
    val c = LocalColors.current
    var overlay by remember { mutableStateOf<Overlay?>(null) }
    var showBin by remember { mutableStateOf(false) }
    var toBin by remember { mutableStateOf<Int?>(null) }
    var toErase by remember { mutableStateOf(emptyList<BinRow>()) }
    var found by remember { mutableStateOf<Found?>(null) }
    val close = { if (overlay == Overlay.UPDATE) m.closeUpdate(); overlay = null }
    LaunchedEffect(m.called) { if (m.called > 0) { close(); showBin = false } }
    val screen = when {
        !m.fileAccess -> 0
        m.finding -> 5
        showBin -> 2
        m.session != null && m.tool != null -> 4
        m.session != null -> 3
        else -> 1
    }

    Box(Modifier.fillMaxSize().then(remember(c) { c.backdrop() })) {
        AnimatedContent(screen, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(120)) }, label = "screen") {
            Box(Modifier.fillMaxSize().safeDrawingPadding(), Alignment.TopCenter) {
                when (it) {
                    0 -> Welcome(out)
                    1 -> Home(m, out, { showBin = true }, { overlay = Overlay.SETTINGS })
                    2 -> BinScreen(m, { showBin = false }) { rows -> toErase = rows; overlay = Overlay.CONFIRM_ERASE }
                    3 -> MapScreen(
                        m, out, covered = overlay != null,
                        onFilter = { overlay = Overlay.FILTER },
                        onSettings = { overlay = Overlay.SETTINGS },
                        onUnreadable = { overlay = Overlay.UNREADABLE },
                        onBin = { node -> toBin = node; overlay = Overlay.CONFIRM_BIN },
                        onMore = { node -> toBin = node; overlay = Overlay.MORE },
                    )
                    4 -> ToolScreen(m) { overlay = Overlay.CONFIRM_MANY }
                    5 -> SearchScreen(m, { f -> found = f; overlay = Overlay.FOUND }) { m.finding = false }
                }
            }
        }
        NoticeBar(m)
        Sheet(overlay == Overlay.FILTER, close) { FilterSheet(m, close) }
        Sheet(overlay == Overlay.SETTINGS, close) { SettingsSheet(m, out) { m.checkForUpdate(); overlay = Overlay.UPDATE } }
        Sheet(overlay == Overlay.UNREADABLE, close) { UnreadableSheet(m) }
        Sheet(overlay == Overlay.UPDATE, close) { UpdateSheet(m, close) }
        Sheet(overlay == Overlay.MORE, close) {
            toBin?.let { node -> MoreSheet(m, out, node, close) { found = null; overlay = Overlay.CONFIRM_DELETE } }
        }
        Sheet(overlay == Overlay.FOUND, close) {
            found?.let { f -> FoundSheet(m, out, f, close, { overlay = Overlay.BIN_FOUND }) { overlay = Overlay.CONFIRM_DELETE } }
        }
        Sheet(overlay == Overlay.BIN_FOUND, close) {
            found?.let { f ->
                Txt("Move “${f.name}” to the bin?", size = 20, bold = true)
                Dim("${formatBytes(f.size)}. You can put it back from the bin. The space is freed once you empty the bin.", size = 15)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button("Cancel", Modifier.weight(1f), onClick = close)
                    Button("Move to bin", Modifier.weight(1f), Look.DANGER) { close(); m.moveToBin(f.path) }
                }
            }
        }
        Sheet(overlay == Overlay.CONFIRM_DELETE, close) {
            val f = found
            val node = toBin
            val t = m.session?.tree
            val (name, note) = when {
                f != null -> f.name to formatBytes(f.size)
                node != null && t != null -> remember(node) { t.read { t.name(node) to (if (t.isDir(node)) plural(t.files[node], "file", "files") + ", " else "") + formatBytes(t.bytes(node, m.metric)) } }
                else -> "" to ""
            }
            Txt("Delete “$name” permanently?", size = 20, bold = true)
            Dim("$note. It does not go to the bin and cannot be put back.", size = 15)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button("Cancel", Modifier.weight(1f), onClick = close)
                Button("Delete", Modifier.weight(1f), Look.DANGER) { close(); if (f != null) m.eraseNow(f.path) else if (node != null) m.eraseNow(node) }
            }
        }
        Sheet(overlay == Overlay.CONFIRM_BIN, close) {
            val node = toBin
            val t = m.session?.tree
            if (node != null && t != null) {
                val (name, size, files) = remember(node) { t.read { Triple(t.name(node), t.bytes(node, m.metric), if (t.isDir(node)) t.files[node] else 0) } }
                Txt("Move “$name” to the bin?", size = 20, bold = true)
                Dim((if (files > 0) "${plural(files, "file", "files")}, " else "") + "${formatBytes(size)}. You can put it back from the bin. The space is freed once you empty the bin.", size = 15)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button("Cancel", Modifier.weight(1f), onClick = close)
                    Button("Move to bin", Modifier.weight(1f), Look.DANGER) { close(); m.moveToBin(node) }
                }
            }
        }
        Sheet(overlay == Overlay.CONFIRM_MANY, close) {
            val t = m.session?.tree
            if (t != null) {
                val rows = remember(m.ticked) { t.read { m.ticked.sortedByDescending { t.alloc[it] }.map { m.placeOf(it) to t.alloc[it] } } }
                Txt("Move ${plural(rows.size, "item", "items")} to the bin?", size = 20, bold = true)
                Dim("${formatBytes(rows.sumOf { it.second })}. You can put them back from the bin. The space is freed once you empty the bin.", size = 15)
                for ((where, _) in rows.take(8)) Txt(where, size = 14, lines = 1)
                if (rows.size > 8) Dim("and ${formatCount(rows.size - 8)} more", size = 14)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button("Cancel", Modifier.weight(1f), onClick = close)
                    Button("Move to bin", Modifier.weight(1f), Look.DANGER) { close(); m.moveTicked() }
                }
            }
        }
        Sheet(overlay == Overlay.CONFIRM_ERASE, close) {
            val one = toErase.singleOrNull()
            Txt(if (one != null) "Delete “${one.item.origin.name}” for good?" else "Delete ${toErase.size} items for good?", size = 20, bold = true)
            Dim("This frees ${formatBytes(toErase.sumOf { it.bytes })} and cannot be undone.", size = 15)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button("Cancel", Modifier.weight(1f), onClick = close)
                Button("Delete for good", Modifier.weight(1f), Look.DANGER) { close(); m.erase(toErase) }
            }
        }
    }
    BackHandler(showBin && overlay == null) { showBin = false }
    BackHandler(screen == 4 && overlay == null) { m.closeTool() }
    BackHandler(screen == 5 && overlay == null) { m.finding = false }
    BackHandler(overlay != null) { close() }
}

@Composable
private fun BoxScope.NoticeBar(m: Model) {
    val c = LocalColors.current
    var last by remember { mutableStateOf<Notice?>(null) }
    val n = m.notice
    LaunchedEffect(n) {
        if (n != null) { last = n; delay(if (n.undo != null) 7000 else 3500); if (m.notice === n) m.notice = null }
    }
    AnimatedVisibility(
        n != null, Modifier.align(Alignment.BottomCenter).safeDrawingPadding()
            // Clear of the details panel and its buttons.
            .padding(16.dp, 0.dp, 16.dp, if (m.session != null && m.tool == null && m.selected != null) 310.dp else 84.dp),
        enter = slideInVertically { it / 2 } + fadeIn(), exit = fadeOut(),
    ) {
        val shown = n ?: last ?: return@AnimatedVisibility
        Row(
            Modifier.widthIn(max = 520.dp).clip(RoundedCornerShape(14.dp)).background(c.text).padding(start = 16.dp, end = 8.dp)
                .heightIn(min = 48.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Txt(shown.text, Modifier.weight(1f, fill = false).padding(vertical = 10.dp).padding(end = 8.dp), 14, color = c.panel, lines = 3)
            shown.undo?.let { undo ->
                Box(Modifier.heightIn(min = 48.dp).clip(RoundedCornerShape(10.dp)).clickable(role = Role.Button) { m.notice = null; undo() }.padding(horizontal = 12.dp), Alignment.Center) {
                    Txt("Undo", bold = true, color = c.panel)
                }
            }
        }
    }
}

@Composable
private fun Welcome(out: Outside) = Column(
    Modifier.widthIn(max = 480.dp).fillMaxSize().padding(24.dp),
    Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
) {
    Txt("See what fills your phone", size = 30, bold = true)
    Dim("SauravScope draws your storage as a map. The bigger the block, the more space it takes.", size = 16)
    Dim("To measure your folders it needs access to all files. It opens files only to compare duplicates or show thumbnails, and it goes online only when you check for updates.", size = 16)
    Button("Allow file access", Modifier.fillMaxWidth(), Look.PRIMARY, onClick = out::askFileAccess)
}

@Composable
private fun Home(m: Model, out: Outside, onBin: () -> Unit, onSettings: () -> Unit) {
    val c = LocalColors.current
    val places = remember(m.volumes) {
        m.volumes.find { it.primary }?.let { v ->
            listOf(
                "Downloads" to "Download", "Camera" to "DCIM", "Pictures" to "Pictures", "Videos" to "Movies", "Music" to "Music",
                "Documents" to "Documents", "WhatsApp" to "Android/media/com.whatsapp",
            ).map { (n, p) -> Place(n, File(v.dir, p), v) }.filter { it.dir.isDirectory }
        }.orEmpty()
    }
    LazyColumn(Modifier.widthIn(max = 600.dp).fillMaxSize(), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt("SauravScope", Modifier.weight(1f), 26, true)
                IconButton(Glyph.SETTINGS, "Settings", onClick = onSettings)
            }
        }
        item {
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(c.card).clickable(role = Role.Button) { m.finding = true }
                    .heightIn(min = 52.dp).padding(horizontal = 16.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) { Icon(Glyph.SEARCH, tint = c.dim, size = 22.dp); Dim("Search every file by name", size = 16) }
        }
        items(m.volumes) { v ->
            Card(onClick = { m.scan(Place(v.name, v.dir, v)) }) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (v.primary) Glyph.PHONE else Glyph.CARD)
                    Txt(v.name, Modifier.weight(1f).padding(start = 12.dp), 18, true)
                    Txt("Scan", bold = true)
                    Icon(Glyph.NEXT, size = 18.dp)
                }
                Spacer(Modifier.height(16.dp))
                Bar(v.used.toFloat() / maxOf(v.total, 1))
                Spacer(Modifier.height(10.dp))
                Dim("${formatBytes(v.used)} used, ${formatBytes(v.free)} free of ${formatBytes(v.total)}", size = 14)
            }
        }
        if (!m.usageAccess) item {
            Card {
                Txt("Include installed apps", size = 16, bold = true)
                Dim("Optional. Turn on usage access for SauravScope and the map also shows how much each app takes.", Modifier.padding(top = 4.dp, bottom = 12.dp), 14)
                Button("Open Settings", onClick = out::askUsageAccess)
            }
        }
        if (places.isNotEmpty()) item {
            Txt("Folders", Modifier.padding(top = 8.dp, start = 4.dp), 16, true)
        }
        if (places.isNotEmpty()) item {
            Column(Modifier.clip(RoundedCornerShape(16.dp)).background(c.card)) {
                for (p in places) Line(Glyph.FOLDER, p.name) { m.scan(p) }
            }
        }
        item {
            Column(Modifier.clip(RoundedCornerShape(16.dp)).background(c.card)) {
                Line(Glyph.BIN, "Bin", if (m.binRows.isEmpty()) "Empty" else formatBytes(m.binRows.sumOf { it.bytes }), onBin)
            }
        }
    }
}

@Composable
fun Line(g: Glyph, text: String, note: String = "", onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 54.dp).clickable(role = Role.Button, onClick = onClick).padding(16.dp, 8.dp),
    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
) {
    Icon(g, size = 22.dp)
    Txt(text, Modifier.weight(1f), 16)
    if (note.isNotEmpty()) Dim(note, size = 14)
}

@Composable
private fun BinScreen(m: Model, onBack: () -> Unit, onErase: (List<BinRow>) -> Unit) = Column(Modifier.widthIn(max = 600.dp).fillMaxSize()) {
    Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(Glyph.BACK, "Back", onClick = onBack)
        Txt("Bin", Modifier.weight(1f).padding(start = 4.dp), 20, true)
    }
    if (m.binRows.isEmpty()) {
        Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.Center, Alignment.CenterHorizontally) {
            Txt("The bin is empty", size = 18, bold = true)
            Dim("Files you remove in SauravScope wait here until you empty it.", Modifier.padding(top = 6.dp), 15)
        }
        return@Column
    }
    LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(16.dp, 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        items(m.binRows, key = { it.item.id }) { r ->
            Card(Modifier.animateItem()) {
                Row {
                    Txt(r.item.origin.name, Modifier.weight(1f), 16, true, lines = 2)
                    Txt(formatBytes(r.bytes), Modifier.padding(start = 12.dp))
                }
                Dim("From ${r.item.origin.parent}. ${formatAge((r.item.deletedAt / 1000).toInt(), Model.now())}", Modifier.padding(top = 4.dp, bottom = 12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button("Put back", Modifier.weight(1f)) { m.restore(r) }
                    Button("Delete", Modifier.weight(1f)) { onErase(listOf(r)) }
                }
            }
        }
    }
    Button("Empty bin (${formatBytes(m.binRows.sumOf { it.bytes })})", Modifier.fillMaxWidth().padding(16.dp), Look.DANGER) { onErase(m.binRows) }
}

// ---- map ----

@Composable
private fun MapScreen(
    m: Model, out: Outside, covered: Boolean, onFilter: () -> Unit, onSettings: () -> Unit, onUnreadable: () -> Unit, onBin: (Int) -> Unit, onMore: (Int) -> Unit,
) {
    val s = m.session ?: return
    var searching by remember(s.place) { mutableStateOf(m.query.isNotEmpty()) }
    // A filter can also come from the Types list; it must never be active unseen.
    LaunchedEffect(m.query.isEmpty()) { if (m.query.isNotEmpty()) searching = true }
    // While a sheet is open, Back belongs to the sheet.
    BackHandler(!covered) { if (!m.up()) m.close() }
    BackHandler(!covered && m.selected != null) { m.selected = null }
    BackHandler(!covered && searching) { searching = false; m.search("") }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth >= 700.dp
        val tall = maxHeight >= 600.dp
        Column(Modifier.fillMaxSize()) {
            if (searching) SearchBar(m, onFilter) { searching = false; m.search("") }
            else TopBar(m, onSearch = { searching = true }, onSettings)
            Crumbs(m)
            Summary(m, onUnreadable)
            Row(Modifier.weight(1f).fillMaxWidth()) {
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    if (wide || m.tab == Tab.MAP) MapPane(m) else ListPane(m, out, m.tab)
                }
                if (wide) Column(Modifier.width(340.dp).fillMaxHeight()) {
                    // A phone on its side has room for the list or the details, not both.
                    if (tall || m.selected == null) {
                        Tabs(if (m.tab == Tab.MAP) Tab.LARGEST else m.tab, listOf(Tab.LARGEST, Tab.TYPES, Tab.TOOLS)) { m.tab = it }
                        Box(Modifier.weight(1f)) { ListPane(m, out, if (m.tab == Tab.MAP) Tab.LARGEST else m.tab) }
                    }
                    Details(m, out, onBin, onMore)
                    Spacer(Modifier.height(8.dp))
                }
            }
            if (!wide) {
                Details(m, out, onBin, onMore)
                Tabs(m.tab, Tab.entries) { m.tab = it; if (it == Tab.TOOLS) m.selected = null }
            }
        }
    }
}

@Composable
private fun TopBar(m: Model, onSearch: () -> Unit, onSettings: () -> Unit) = Row(Modifier.padding(4.dp, 4.dp, 4.dp, 0.dp), verticalAlignment = Alignment.CenterVertically) {
    IconButton(Glyph.BACK, "Back") { if (!m.up()) m.close() }
    val s = m.session ?: return@Row
    val name = remember(m.view, s) { s.tree.read { s.tree.name(m.view) } }
    Txt(name, Modifier.weight(1f).padding(horizontal = 4.dp), 20, true, lines = 1)
    IconButton(Glyph.SEARCH, "Search and filter", onClick = onSearch)
    if (m.scanning) IconButton(Glyph.CLOSE, "Stop scanning") { m.stopScan() }
    else IconButton(Glyph.REFRESH, "Scan again") { m.rescan() }
    IconButton(Glyph.SETTINGS, "Settings", onClick = onSettings)
}

@Composable
private fun SearchBar(m: Model, onFilter: () -> Unit, onClose: () -> Unit) {
    val c = LocalColors.current
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    LaunchedEffect(Unit) { if (m.query.isEmpty()) focus.requestFocus() }
    Row(Modifier.padding(4.dp, 4.dp, 4.dp, 0.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(Glyph.BACK, "Close search", onClick = onClose)
        BasicTextField(
            m.query, m::search,
            Modifier.weight(1f).focusRequester(focus).semantics { contentDescription = "Search and filter" },
            textStyle = TextStyle(c.text, 17.sp), singleLine = true, cursorBrush = SolidColor(c.text),
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions { manager.clearFocus() },
            decorationBox = { field ->
                Box(Modifier.clip(RoundedCornerShape(12.dp)).background(c.card).heightIn(min = 44.dp).padding(horizontal = 14.dp), Alignment.CenterStart) {
                    if (m.query.isEmpty()) Dim("Name, .mp4, >100mb", size = 17, lines = 1)
                    field()
                }
            },
        )
        IconButton(Glyph.FILTER, "Filters") { manager.clearFocus(); onFilter() }
    }
}

@Composable
private fun Crumbs(m: Model) {
    val s = m.session ?: return
    val c = LocalColors.current
    val scroll = rememberScrollState()
    val chain = remember(m.view, s) { s.tree.read { s.tree.chain(m.view).map { it to s.tree.name(it) } } }
    LaunchedEffect(chain, scroll.maxValue) { scroll.animateScrollTo(scroll.maxValue) }
    AnimatedVisibility(chain.size > 1, enter = expandVertically(), exit = shrinkVertically()) {
        Row(Modifier.horizontalScroll(scroll).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            chain.forEachIndexed { i, (node, name) ->
                val last = i == chain.lastIndex
                if (i > 0) Icon(Glyph.NEXT, tint = c.dim, size = 14.dp)
                Box(Modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(8.dp)).clickable(!last, role = Role.Button) { m.go(node) }.padding(horizontal = 6.dp), Alignment.Center) {
                    Txt(name, size = 14, color = if (last) c.text else c.dim, lines = 1)
                }
            }
        }
    }
}

@Composable
private fun Summary(m: Model, onUnreadable: () -> Unit) {
    val c = LocalColors.current
    val s = m.session ?: return
    val a = m.analysis
    Column(Modifier.padding(16.dp, 0.dp, 16.dp, 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Txt(formatBytes(a?.total?.bytes ?: 0), size = 26, bold = true)
            Dim(
                (if (m.scanning) "Scanning, " else "") + plural(a?.total?.files ?: 0, "item", "items") + (if (m.filter.isEmpty) "" else if (a?.total?.files == 1) " matches" else " match"),
                Modifier.weight(1f).padding(start = 10.dp), 14, 1,
            )
            val missed = remember(a) { s.tree.read { s.tree.unreadable.size } }
            if (m.tab == Tab.MAP && !m.scanning) {
                IconButton(Glyph.FEWER_BLOCKS, "Fewer subfolders", m.detail > 0) { m.useDetail(m.detail - 1) }
                IconButton(Glyph.MORE_BLOCKS, "More subfolders", m.detail < DETAILS - 1) { m.useDetail(m.detail + 1) }
            }
            if (missed > 0 && !m.scanning) Box(Modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(8.dp)).clickable(role = Role.Button, onClick = onUnreadable).padding(horizontal = 6.dp), Alignment.Center) {
                Dim("$missed not read")
            }
        }
        if (m.filter.problems.isNotEmpty()) Txt("Not understood: ${m.filter.problems.joinToString(" ")}", size = 13, color = c.danger)
        if (m.scanning) {
            // Files the scan can see are at most what the volume says is in use.
            val done by animateFloatAsState(
                if (s.place.whole) s.tree.read { s.tree.alloc[ROOT] }.toFloat() / maxOf(s.place.volume.used, 1) else 0f, label = "scan",
            )
            if (s.place.whole) Bar(done, Modifier.padding(top = 4.dp))
        }
    }
}

@Composable
private fun MapPane(m: Model) {
    val a = m.analysis
    val name = m.session?.let { s -> remember(m.view, s) { s.tree.read { s.tree.name(m.view) } } }.orEmpty()
    MapView(
        m.frame, m.pictures, m.selected, "Map of $name. The Largest tab lists the same files as text.",
        m::setArea, { m.selected = it }, m::go, { m.up() }, Modifier.fillMaxSize().padding(horizontal = 6.dp),
    )
    if (!m.scanning && a != null && a.total.bytes == 0L) Empty(m)
}

@Composable
private fun Empty(m: Model) = Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
    if (m.filter.isEmpty) Txt("Nothing here takes up space", size = 18, bold = true)
    else {
        Txt("Nothing matches", size = 18, bold = true)
        Button("Clear filter") { m.search("") }
    }
}

@Composable
private fun Tabs(on: Tab, tabs: List<Tab>, pick: (Tab) -> Unit) {
    val c = LocalColors.current
    Row(Modifier.fillMaxWidth().padding(12.dp, 8.dp).clip(RoundedCornerShape(14.dp)).background(c.card).padding(4.dp)) {
        for (t in tabs) Box(
            Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(11.dp)).background(if (t == on) c.raised else Color.Transparent)
                .selectable(t == on, role = Role.Tab) { pick(t) },
            Alignment.Center,
        ) {
            Txt(when (t) { Tab.MAP -> "Map"; Tab.LARGEST -> "Largest"; Tab.TYPES -> "Types"; Tab.TOOLS -> "Tools" }, bold = t == on, color = if (t == on) c.text else c.dim)
        }
    }
}

@Composable
private fun ListPane(m: Model, out: Outside, tab: Tab) {
    if (tab == Tab.TOOLS) return ToolList(m, out)
    val s = m.session ?: return
    val a = m.analysis ?: return
    val c = LocalColors.current
    val t = s.tree
    if (a.total.bytes == 0L) { if (!m.scanning) Empty(m); return }
    if (tab == Tab.LARGEST) LazyColumn(Modifier.fillMaxSize()) {
        items(a.largest, key = { it }) { i ->
            val row = remember(i, s, m.metric) { t.read { Row4(t.name(i), if (t.has(i, Flag.APP)) "Installed app" else t.path(t.parent[i]).removePrefix(s.place.volume.dir.path + "/"), t.bytes(i, m.metric), t.category(i)) } }
            Row(
                Modifier.fillMaxWidth().background(if (m.selected == i) c.raised else Color.Transparent).clickable(role = Role.Button) { m.selected = i }.padding(16.dp, 10.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                Box(Modifier.size(12.dp).clip(CircleShape).background(c.of(row.cat)))
                Column(Modifier.weight(1f)) {
                    Txt(row.name, lines = 1)
                    Dim(row.where, lines = 1)
                }
                Txt(formatBytes(row.bytes))
            }
        }
    } else LazyColumn(Modifier.fillMaxSize()) {
        item {
            Column(Modifier.padding(16.dp, 4.dp, 16.dp, 8.dp), Arrangement.spacedBy(8.dp)) {
                Choices("Colours show", By.entries.map { it.label to it.name }, { it == m.by.name }) { m.useBy(By.valueOf(it!!)) }
            }
        }
        if (m.by != By.TYPE) items(a.groups, key = { it.first }) { (slot, sum) ->
            val folder = a.mains.getOrNull(slot).takeIf { m.by == By.FOLDER }
            val label = if (m.by == By.AGE) AGE_GROUPS[slot].first else folder?.let { f -> remember(f, s) { t.read { t.name(f) } } } ?: "Everything else"
            Column(Modifier.fillMaxWidth().clickable(folder != null || m.by == By.AGE, role = Role.Button) {
                if (folder != null) m.go(folder)
                else m.search(Filter.replace(m.query, AGE_GROUPS[slot].second) { it.startsWith("newer:") || it.startsWith("older:") || it.startsWith("age:") })
                m.tab = Tab.MAP
            }.padding(16.dp, 10.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Txt(label, Modifier.weight(1f), 16, lines = 1)
                    Dim(plural(sum.files, "item", "items"))
                    Txt(formatBytes(sum.bytes), Modifier.padding(start = 12.dp))
                }
                Bar(sum.bytes.toFloat() / a.total.bytes, Modifier.padding(top = 8.dp), c.slot(m.by, slot))
            }
        } else items(a.categories, key = { it.first.name }) { (cat, sum) ->
            Column(Modifier.fillMaxWidth().clickable(role = Role.Button, onClickLabel = "Show only ${cat.label}") {
                m.search(Filter.replace(m.query, "type:${cat.keyword}") { it.startsWith("type:") })
                m.tab = Tab.MAP
            }.padding(16.dp, 10.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Txt(cat.label, Modifier.weight(1f), 16)
                    Dim(plural(sum.files, "item", "items"))
                    Txt(formatBytes(sum.bytes), Modifier.padding(start = 12.dp))
                }
                Bar(sum.bytes.toFloat() / a.total.bytes, Modifier.padding(top = 8.dp), c.of(cat))
            }
        }
        if (s.place.whole && m.view == ROOT && m.filter.isEmpty && !m.scanning) item {
            val hidden = s.place.volume.used - t.read { t.alloc[ROOT] }
            if (hidden > 0) Dim(
                "Another ${formatBytes(hidden)} is in use by " + (if (s.appsNode == null) "installed apps and Android itself." else "Android itself and private app data."),
                Modifier.padding(16.dp), 14,
            )
        }
    }
}

private class Row4(val name: String, val where: String, val bytes: Long, val cat: Category)

private class Info(val cat: Category, val name: String, val path: String, val bytes: Long, val lines: List<String>, val dir: Boolean, val app: Boolean, val virtual: Boolean)

@Composable
private fun Details(m: Model, out: Outside, onBin: (Int) -> Unit, onMore: (Int) -> Unit) {
    val s = m.session ?: return
    val c = LocalColors.current
    var last by remember(s) { mutableStateOf<Int?>(null) }
    val now = m.selected
    LaunchedEffect(now) { if (now != null) last = now }
    AnimatedVisibility(now != null, enter = expandVertically(tween(200)) + fadeIn(), exit = shrinkVertically(tween(160)) + fadeOut()) {
        val node = now ?: last ?: return@AnimatedVisibility
        val total = m.analysis?.total?.bytes ?: 0
        val info = remember(node, m.metric, total) {
            val t = s.tree
            t.read {
                val b = t.bytes(node, m.metric)
                val path = t.path(node)
                val app = t.has(node, Flag.APP)
                val lines = buildList {
                    val kind = when {
                        app -> "Installed app"
                        t.isDir(node) -> plural(t.files[node], "item", "items")
                        t.has(node, Flag.LINK) -> "Link, not followed"
                        else -> t.category(node).label
                    }
                    add(kind + (if (t.isWithin(node, m.view)) ", ${formatPercent(b, maxOf(total, b))} of this view" else "") +
                        if (t.mtime[node] > 0) ", changed ${formatAge(t.mtime[node], Model.now()).lowercase()}" else "")
                    s.appSizes[path]?.takeIf { app }?.let { add("App ${formatBytes(it.code)}, data ${formatBytes(it.data)}, of which cache ${formatBytes(it.cache)}") }
                    if (!app && t.size[node] != t.alloc[node] && maxOf(t.size[node], t.alloc[node]) > 1.05 * minOf(t.size[node], t.alloc[node]))
                        add("File size ${formatBytes(t.size[node])}, on disk ${formatBytes(t.alloc[node])}")
                    if (path.isNotEmpty()) add(path)
                }
                Info(t.category(node), t.name(node), path, b, lines, t.isDir(node), app, t.has(node, Flag.VIRTUAL))
            }
        }
        Column(Modifier.fillMaxWidth().padding(12.dp, 8.dp, 12.dp, 0.dp).clip(RoundedCornerShape(16.dp)).background(c.card).padding(16.dp, 12.dp, 8.dp, 12.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                if (m.showPictures && !info.dir) Preview(out, info.path, info.cat, 76)
                Column(Modifier.weight(1f)) {
                    Txt(info.name, size = 16, bold = true, lines = 2)
                    Txt(formatBytes(info.bytes), size = 20, bold = true)
                }
                IconButton(Glyph.CLOSE, "Close details") { m.selected = null }
            }
            for (l in info.lines) Dim(l, Modifier.padding(end = 8.dp, top = 2.dp), lines = 2)
            Row(Modifier.padding(top = 10.dp, end = 8.dp), Arrangement.spacedBy(8.dp)) {
                if (info.dir && node != m.view) Action("Zoom in", Glyph.ZOOM) { m.tab = Tab.MAP; m.go(node) }
                if (info.app) Action("App info", Glyph.INFO) { out.appInfo(info.path) }
                if (!info.dir && !info.app) {
                    Action("Open", Glyph.OPEN) { out.open(info.path) }
                    Action("Share", Glyph.SHARE) { out.share(info.path) }
                }
                if (remember(node, m.analysis) { m.canBin(node) }) Action("Bin", Glyph.BIN) { onBin(node) }
                if (!info.app && !info.virtual) Action("More", Glyph.MORE) { onMore(node) }
            }
        }
    }
}

// ---- sheets ----

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Choices(title: String, options: List<Pair<String, String?>>, isOn: (String?) -> Boolean, pick: (String?) -> Unit) {
    Txt(title, size = 15, bold = true)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((label, value) in options) Chip(label, isOn(value)) { pick(value) }
    }
}

@Composable
private fun FilterSheet(m: Model, close: () -> Unit) {
    val tokens = Filter.tokens(m.query.lowercase())
    @Composable
    fun group(title: String, options: List<Pair<String, String?>>, kind: (String) -> Boolean) = Choices(
        title, options, { v -> if (v == null) tokens.none(kind) else v in tokens },
    ) { m.search(Filter.replace(m.query, it, kind)) }
    group("Size", listOf("Any" to null, "Over 10 MB" to ">10mb", "Over 100 MB" to ">100mb", "Over 1 GB" to ">1gb")) {
        it.startsWith(">") || it.startsWith("<") || it.startsWith("size:")
    }
    group("Last changed", listOf("Any time" to null, "This week" to "newer:7d", "Over 6 months ago" to "older:6m", "Over 1 year ago" to "older:1y")) {
        it.startsWith("newer:") || it.startsWith("older:") || it.startsWith("age:")
    }
    group("Type", listOf<Pair<String, String?>>("Any" to null) + Category.entries.map { it.label to "type:${it.keyword}" }) { it.startsWith("type:") }
    Button("Done", Modifier.fillMaxWidth().padding(top = 8.dp), Look.PRIMARY, onClick = close)
}

@Composable
private fun SettingsSheet(m: Model, out: Outside, onUpdate: () -> Unit) {
    LookSettings(m)
    Choices("Show sizes as", listOf("Space on disk" to "0", "File size" to "1"), { it == "${m.metric.ordinal}" }) { m.useMetric(Metric.entries[it!!.toInt()]) }
    OnOff("Warn when storage is nearly full", m.watching) { m.useWatch(it); if (it) out.askToNotify() }
    OnOff("Remember scans, to see what changed", m.remember, m::useHistory)
    Button("Forget earlier scans") { m.forgetScans() }
    Txt("Installed apps", size = 15, bold = true)
    Dim(if (m.usageAccess) "Included when you scan internal storage." else "Not included. They need usage access, which you can turn on in Settings.", size = 14)
    Button(if (m.usageAccess) "Change in Settings" else "Open Settings", onClick = out::askUsageAccess)
    Txt("Updates", size = 15, bold = true)
    Button("Check for updates", icon = Glyph.DOWNLOAD, onClick = onUpdate)
    Dim("SauravScope ${BuildConfig.VERSION_NAME} by Saurav Tiwari", Modifier.padding(top = 8.dp))
}

@Composable
private fun UnreadableSheet(m: Model) {
    val s = m.session ?: return
    val paths = remember(s, m.analysis) { s.tree.read { s.tree.unreadable.take(100).map { s.tree.path(it) } } }
    Txt("Folders not read", size = 20, bold = true)
    Dim("Android keeps these private, usually because they belong to another app. Their size is not in the map.", size = 15)
    for (p in paths) Txt(p, size = 14)
}
