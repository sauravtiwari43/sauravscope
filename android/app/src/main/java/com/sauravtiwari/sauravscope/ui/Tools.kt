package com.sauravtiwari.sauravscope.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.sauravtiwari.sauravscope.*
import com.sauravtiwari.sauravscope.core.*
import kotlinx.coroutines.delay
import kotlin.math.abs

/** The list of tools, next to the other tabs. */
@Composable
fun ToolList(m: Model, out: Outside) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(12.dp, 0.dp, 12.dp, 12.dp), Arrangement.spacedBy(8.dp),
) {
    if (m.scanning) Dim("Ready when the scan is finished.", Modifier.padding(4.dp, 8.dp), 15)
    else {
        Item(Glyph.COPY, "Duplicate files", "Find files that are stored more than once") { m.openTool(Tool.DUPLICATES) }
        Item(Glyph.BROOM, "Clean-up ideas", "Old downloads, installers and forgotten large files") { m.openTool(Tool.CLEANUP) }
        if (m.session?.scanner?.cancelled == false) Item(Glyph.HISTORY, "What changed", "Compare with an earlier scan") { m.openTool(Tool.CHANGES) }
        Item(Glyph.SAVE, "Save as spreadsheet", if (m.filter.isEmpty) "A list of everything in this folder" else "A list of what matches the filter") { out.export(m.exportName()) }
    }
}

@Composable
private fun Item(g: Glyph, title: String, note: String, onClick: () -> Unit) = Card(onClick = onClick) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(g)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Txt(title, size = 16, bold = true)
            Dim(note, size = 14)
        }
        Icon(Glyph.NEXT, size = 18.dp)
    }
}

@Composable
fun ToolScreen(m: Model, onMove: () -> Unit) = Column(Modifier.widthIn(max = 600.dp).fillMaxSize()) {
    val tool = m.tool ?: return@Column
    Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(Glyph.BACK, "Back") { m.closeTool() }
        Txt(tool.title, Modifier.weight(1f).padding(start = 4.dp), 20, true)
    }
    Box(Modifier.weight(1f)) {
        when (tool) {
            Tool.DUPLICATES -> DuplicatesPage(m)
            Tool.CLEANUP -> CleanupPage(m)
            Tool.CHANGES -> ChangesPage(m)
        }
    }
    if (m.ticked.isNotEmpty()) {
        val t = m.session?.tree ?: return@Column
        val bytes = remember(m.ticked) { t.read { m.ticked.sumOf { t.alloc[it] } } }
        Row(Modifier.background(LocalColors.current.panel).padding(16.dp, 10.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Txt("${formatCount(m.ticked.size)} selected", bold = true)
                Dim(formatBytes(bytes))
            }
            if (m.moving) Dim("Moving", size = 15) else Button("Move to bin", look = Look.DANGER, onClick = onMove)
        }
    }
}

private val edges = PaddingValues(16.dp, 4.dp, 16.dp, 24.dp)

@Composable
private fun Head(big: String, text: String) = Column(Modifier.padding(bottom = 8.dp)) {
    Txt(big, size = 30, bold = true)
    Dim(text, size = 15)
}

@Composable
private fun DuplicatesPage(m: Model) {
    val search = m.search
    if (search != null) {
        var total by remember { mutableLongStateOf(0) }
        var done by remember { mutableLongStateOf(0) }
        LaunchedEffect(search) { while (true) { total = search.total; done = search.done; delay(150) } }
        Column(Modifier.padding(16.dp), Arrangement.spacedBy(14.dp)) {
            Dim(if (total == 0L) "Looking for files of the same size in ${m.searched}" else "Comparing contents, ${formatBytes(done)} of ${formatBytes(total)}", size = 15)
            Bar(if (total == 0L) 0f else done.toFloat() / total)
            Button("Stop") { m.closeTool() }
        }
        return
    }
    val found = m.duplicates ?: return
    val t = m.session?.tree ?: return
    val groups = remember(found, m.changedAt) {
        t.read { found.groups.map { g -> g.size to g.files.filterNot(t::isRemoved) }.filter { it.second.size > 1 }.take(1000) }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = edges) {
        item {
            if (groups.isEmpty()) Txt("No duplicates in ${m.searched}", size = 18, bold = true)
            else Head(formatBytes(groups.sumOf { it.first * (it.second.size - 1) }), "in extra copies of ${plural(groups.size, "file", "files")} in ${m.searched}")
            Dim("Files under 100 KB are left out." + if (found.unread > 0) " ${plural(found.unread, "file", "files")} could not be compared." else "", Modifier.padding(bottom = 10.dp))
            Row(Modifier.padding(bottom = 6.dp), Arrangement.spacedBy(8.dp)) {
                // Each list is oldest first, and the oldest stays.
                if (groups.isNotEmpty()) Button("Select extra copies") { m.ticked = groups.flatMapTo(HashSet()) { it.second.drop(1) } }
                Button("Search again") { m.findDuplicates() }
            }
        }
        for ((size, files) in groups) {
            item(key = "head ${files[0]}") {
                Column(Modifier.padding(top = 14.dp, bottom = 2.dp)) {
                    Txt(remember(files) { t.read { t.name(files[0]) } }, size = 16, bold = true, lines = 1)
                    Dim("${files.size} copies, ${formatBytes(size)} each")
                }
            }
            items(files, key = { it }) { i ->
                val row = remember(i) { t.read { Triple(t.name(t.parent[i]), m.placeOf(i), t.mtime[i]) } }
                TickRow(m, i, row.first, row.second, formatAge(row.third, Model.now())) {
                    if (i !in m.ticked && files.all { it == i || it in m.ticked }) m.notice = Notice("Keep at least one copy.") else m.tick(i)
                }
            }
        }
    }
}

@Composable
private fun CleanupPage(m: Model) {
    val ideas = m.ideas ?: return
    val t = m.session?.tree ?: return
    val groups = remember(ideas, m.changedAt, m.metric) {
        t.read { ideas.map { s -> s.reason to s.items.filterNot(t::isRemoved) }.filter { it.second.isNotEmpty() } }
    }
    fun sum(v: List<Int>) = t.read { v.sumOf { t.bytes(it, m.metric) } }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = edges) {
        item {
            if (groups.isEmpty()) {
                Txt("Nothing stands out", size = 18, bold = true)
                Dim("Scan your whole storage to check downloads, installers and large files you have not used for a long time.", size = 15)
            } else Head(formatBytes(groups.sumOf { sum(it.second) }), "worth a look. Nothing is selected until you select it.")
        }
        for ((reason, list) in groups) {
            item(key = reason.name) {
                Column(Modifier.padding(top = 14.dp, bottom = 2.dp)) {
                    Row {
                        Txt(reason.title, Modifier.weight(1f), 16, true)
                        Txt(formatBytes(sum(list)), size = 16, bold = true)
                    }
                    Dim(reason.why)
                }
            }
            items(list, key = { it }) { i ->
                val row = remember(i, m.metric) { t.read { Triple(t.name(i), m.placeOf(i), t.bytes(i, m.metric)) } }
                TickRow(m, i, row.first, row.second, formatBytes(row.third)) { m.tick(i) }
            }
        }
    }
}

@Composable
private fun TickRow(m: Model, node: Int, name: String, note: String, value: String, onTick: () -> Unit) {
    val c = LocalColors.current
    val on = node in m.ticked
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(48.dp).toggleable(on, role = Role.Checkbox) { onTick() }.semantics { contentDescription = "Select $name, $note" },
            Alignment.CenterStart,
        ) {
            Box(
                Modifier.size(22.dp).clip(RoundedCornerShape(6.dp)).then(if (on) Modifier.background(c.text) else Modifier.border(2.dp, c.dim, RoundedCornerShape(6.dp))),
                Alignment.Center,
            ) { if (on) Icon(Glyph.CHECK, tint = c.panel, size = 16.dp) }
        }
        Lines(name, note, value, Modifier.clickable(role = Role.Button, onClickLabel = "Show in the map") { m.reveal(node) })
    }
}

@Composable
private fun RowScope.Lines(name: String, note: String, value: String, modifier: Modifier = Modifier, dim: Boolean = false) = Row(
    Modifier.weight(1f).heightIn(min = 56.dp).then(modifier).padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Txt(name, lines = 1)
        if (note.isNotEmpty()) Dim(note, lines = 1)
    }
    if (dim) Dim(value, size = 15) else Txt(value)
}

private fun signed(n: Long) = (if (n > 0) "+" else if (n < 0) "\u2212" else "") + formatBytes(abs(n))

@Composable
private fun ChangesPage(m: Model) {
    if (m.pastTimes.isEmpty()) {
        Dim(
            if (m.remember) "There is no earlier scan of this place yet. This one is remembered, so scan again another day to see what grew."
            else "Scan history is off. Turn it on in Settings, and later scans can be compared.",
            Modifier.padding(16.dp), 16,
        )
        return
    }
    val changes = m.changes
    LazyColumn(Modifier.fillMaxSize(), contentPadding = edges) {
        item {
            Dim("Compared with the scan from", size = 14)
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(top = 8.dp, bottom = 14.dp), Arrangement.spacedBy(8.dp)) {
                for (time in m.pastTimes) Chip(formatAge(time, Model.now()), time == m.pastTime) { m.compareWith(time) }
            }
        }
        if (changes != null) changeRows(m, changes)
        else if (m.pastMissing) item { Txt("This folder was not there yet.", size = 16) }
    }
}

private fun LazyListScope.changeRows(m: Model, c: Changes) {
    item { Head(signed(c.now - c.before), "from ${formatBytes(c.before)} to ${formatBytes(c.now)}") }
    if (c.items.isEmpty()) item { Txt("Nothing changed by 1 MB or more.", size = 16) }
    items(c.items) { x ->
        val state = if (x.node == null) "Gone" else if (x.isNew) "New" else ""
        Row {
            Lines(
                x.name, listOf(state, x.place).filter { it.isNotEmpty() }.joinToString(", "), signed(x.delta),
                if (x.node != null) Modifier.clickable(role = Role.Button, onClickLabel = "Show in the map") { m.reveal(x.node) } else Modifier,
                dim = x.delta < 0,
            )
        }
    }
}
