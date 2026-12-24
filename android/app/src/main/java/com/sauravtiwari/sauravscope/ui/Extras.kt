package com.sauravtiwari.sauravscope.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.horizontalDrag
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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sauravtiwari.sauravscope.*
import com.sauravtiwari.sauravscope.core.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.io.File

// ---- finding a file ----

@Composable
fun SearchScreen(m: Model, onPick: (Found) -> Unit, onClose: () -> Unit) {
    val c = LocalColors.current
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<Found>?>(null) }
    LaunchedEffect(Unit) { m.prepareNames(); focus.requestFocus() }
    LaunchedEffect(query, m.names) {
        val n = m.names ?: return@LaunchedEffect
        if (query.isBlank()) { found = null; return@LaunchedEffect }
        delay(60)
        found = withContext(Dispatchers.Default) { n.find(query, 100, Model.now()) }
    }
    Column(Modifier.widthIn(max = 600.dp).fillMaxSize()) {
        Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Glyph.BACK, "Back", onClick = onClose)
            BasicTextField(
                query, { query = it },
                Modifier.weight(1f).focusRequester(focus).semantics { contentDescription = "Search files" },
                textStyle = TextStyle(c.text, 17.sp, fontFamily = LocalType.current.family), singleLine = true, cursorBrush = SolidColor(c.text),
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions { manager.clearFocus() },
                decorationBox = { field ->
                    Box(Modifier.clip(RoundedCornerShape(12.dp)).background(c.card).heightIn(min = 48.dp).padding(horizontal = 14.dp), Alignment.CenterStart) {
                        if (query.isEmpty()) Dim("Search every file by name", size = 17, lines = 1)
                        field()
                    }
                },
            )
            if (query.isEmpty()) Spacer(Modifier.width(12.dp)) else IconButton(Glyph.CLOSE, "Clear") { query = "" }
        }
        val rows = found?.filter { f -> m.gone.none { f.path == it || f.path.startsWith("$it/") } }
        val note = when {
            m.names == null -> "Getting the names of your files. This takes a moment the first time."
            rows == null -> "${formatCount(m.names!!.count)} files and folders. Try part of a name, or add .pdf, >100mb or newer:7d."
            rows.isEmpty() -> "Nothing found."
            else -> null
        }
        if (note != null) Dim(note, Modifier.padding(20.dp, 12.dp), 15)
        LazyColumn(Modifier.weight(1f).imePadding()) {
            items(rows.orEmpty(), key = { it.path }) { f ->
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { manager.clearFocus(); onPick(f) }.padding(16.dp, 10.dp),
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(24.dp), Alignment.Center) {
                        if (f.isDir) Icon(Glyph.FOLDER, size = 22.dp) else Box(Modifier.size(12.dp).clip(CircleShape).background(c.of(f.category)))
                    }
                    Column(Modifier.weight(1f)) {
                        Txt(f.name, lines = 1)
                        Dim(short(m, File(f.path).parent.orEmpty()), lines = 1)
                    }
                    Txt(formatBytes(f.size))
                }
            }
        }
    }
}

/** A path without the part every path on that volume shares. */
private fun short(m: Model, path: String): String {
    val v = m.volumes.find { path == it.dir.path || path.startsWith(it.dir.path + "/") } ?: return path
    return path.removePrefix(v.dir.path).trim('/').ifEmpty { v.name }
}

/** What can be done with a search result. */
@Composable
fun FoundSheet(m: Model, out: Outside, f: Found, close: () -> Unit, onBin: () -> Unit, onErase: () -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        if (!f.isDir) Preview(out, f.path, f.category, 72)
        Column(Modifier.weight(1f)) {
            Txt(f.name, size = 18, bold = true, lines = 3)
            Dim(formatBytes(f.size) + (if (f.mtime > 0) ", changed ${formatAge(f.mtime, Model.now()).lowercase()}" else ""), size = 14)
        }
    }
    Dim(f.path, size = 14)
    Lines {
        if (!f.isDir) {
            Line(Glyph.OPEN, "Open") { close(); out.open(f.path) }
            Line(Glyph.SHARE, "Share") { close(); out.share(f.path) }
        }
        Line(Glyph.FOLDER, "Show in the Files app") { close(); out.showFolder(if (f.isDir) f.path else File(f.path).parent.orEmpty()) }
        Line(Glyph.MAP, "Show on the map") { close(); m.showOnMap(f.path) }
        Line(Glyph.COPY, "Copy path") { close(); out.copy(f.path) }
        if (m.canBin(f.path)) {
            Line(Glyph.BIN, "Move to the bin", onClick = onBin)
            Line(Glyph.ERASE, "Delete permanently", onClick = onErase)
        }
    }
}

@Composable
fun Lines(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(LocalColors.current.raised), content = content)

/** The rest of what can be done with an item on the map. */
@Composable
fun MoreSheet(m: Model, out: Outside, node: Int, close: () -> Unit, onErase: () -> Unit) {
    val s = m.session ?: return
    val t = s.tree
    class Item(val name: String, val path: String, val dir: Boolean, val ext: String, val real: Boolean)
    val i = remember(node) { t.read { Item(t.name(node), t.path(node), t.isDir(node), extensionOf(t.name(node)), !t.has(node, Flag.VIRTUAL or Flag.APP)) } }
    Txt(i.name, size = 20, bold = true, lines = 2)
    Lines {
        if (i.real) {
            Line(Glyph.COPY, "Copy path") { close(); out.copy(i.path) }
            Line(Glyph.COPY, "Copy name") { close(); out.copy(i.name) }
            Line(Glyph.FOLDER, "Show in the Files app") { close(); out.showFolder(if (i.dir) i.path else File(i.path).parent.orEmpty()) }
        }
        if (i.dir && i.real) {
            Line(Glyph.REFRESH, "Scan only this folder") { close(); m.scan(Place(i.name, File(i.path), s.place.volume)) }
            if (!m.scanning) Line(Glyph.DUPLICATE, "Find duplicates in here") { close(); m.go(node); m.findDuplicates(); m.openTool(Tool.DUPLICATES) }
        }
        if (!i.dir && i.ext.isNotEmpty() && i.real) Line(Glyph.FILTER, "Show only .${i.ext} files") { close(); m.search(".${i.ext}"); m.tab = Tab.MAP }
        if (i.real && remember(node) { m.canBin(node) }) Line(Glyph.ERASE, "Delete permanently", onClick = onErase)
    }
}

/** A picture of an image file, or its colour. Hold it to drag the file to another app. */
@Composable
fun Preview(out: Outside, path: String, cat: Category, size: Int) {
    val view = LocalView.current
    val picture by produceState<Bitmap?>(null, path) {
        value = null
        if (cat == Category.IMAGE) value = withContext(Dispatchers.IO) { Pictures.make(path, 512) }
    }
    val p = picture ?: return
    Image(
        p.asImageBitmap(), "Preview. Hold to drag the file to another app.",
        Modifier.size(size.dp).clip(RoundedCornerShape(10.dp)).pointerInput(path) { detectTapGestures(onLongPress = { out.drag(view, path) }) { out.open(path) } },
        contentScale = ContentScale.Crop,
    )
}

// ---- looks ----

/** A little map drawn in a look, to choose it by. */
@Composable
private fun Sample(choice: Choice, dark: Boolean, on: Boolean, pick: () -> Unit) {
    val now = LocalColors.current
    val c = remember(choice, dark) { Colors(choice, dark) }
    Column(
        Modifier.width(104.dp).selectable(on, role = Role.RadioButton, onClick = pick),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Canvas(
            Modifier.size(104.dp, 72.dp).clip(RoundedCornerShape(12.dp)).then(c.backdrop())
                .border(if (on) 2.5.dp else 1.dp, if (on) now.text else now.line, RoundedCornerShape(12.dp)),
        ) {
            val u = size.width / 104
            val r = CornerRadius(3 * u)
            drawRoundRect(c.folder(0), Offset(7 * u, 7 * u), Size(90 * u, 58 * u), r)
            val blocks = listOf(
                Triple(Offset(10f, 10f), Size(40f, 34f), 0), Triple(Offset(10f, 46f), Size(19f, 16f), 1), Triple(Offset(31f, 46f), Size(19f, 16f), 2),
                Triple(Offset(52f, 10f), Size(22f, 24f), 3), Triple(Offset(76f, 10f), Size(18f, 24f), 4), Triple(Offset(52f, 36f), Size(24f, 26f), 5),
                Triple(Offset(78f, 36f), Size(16f, 12f), 6), Triple(Offset(78f, 50f), Size(16f, 12f), 7),
            )
            for ((at, d, slot) in blocks) {
                val o = at * u
                val z = Size(d.width * u, d.height * u)
                val face = c.slot(By.TYPE, slot)
                when (c.finish) {
                    Finish.NEON -> {
                        drawRoundRect(lerp(c.canvas, face, .15f), o, z, r)
                        drawRoundRect(face, o, z, r, Stroke(1.2f * u))
                    }
                    Finish.GRADIENT -> drawRoundRect(Brush.linearGradient(listOf(face, c.end(By.TYPE, slot)), o, o + Offset(z.width, z.height)), o, z, r)
                    Finish.GLASS -> {
                        drawRoundRect(face.copy(alpha = c.face), o, z, r)
                        drawRoundRect(Brush.verticalGradient(listOf(Color.White.copy(alpha = if (c.dark) .2f else .34f), Color.Transparent), o.y, o.y + z.height / 2), o, z, r)
                        drawRoundRect(Color.White.copy(alpha = if (c.dark) .24f else .55f), o, z, r, Stroke(u))
                    }
                    Finish.FLAT -> drawRoundRect(face, o, z, r)
                }
            }
        }
        Txt(choice.skin.label, size = 13, bold = on, lines = 1)
    }
}

@Composable
fun LookSettings(m: Model) {
    val c = LocalColors.current
    Txt("Theme", size = 15, bold = true)
    // Opens with the chosen one in sight.
    val width = with(LocalDensity.current) { 114.dp.roundToPx() }
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState(maxOf(0, m.look.skin.ordinal - 1) * width)), Arrangement.spacedBy(10.dp)) {
        for (s in Skin.entries) Sample(m.look.copy(skin = s), c.dark, m.look.skin == s) { m.useLook(m.look.copy(skin = s)) }
    }
    if (m.look.skin.dark == null) Choices("Light or dark", listOf("Same as phone" to "0", "Light" to "1", "Dark" to "2"), { it == "${m.theme.ordinal}" }) { m.useTheme(Theme.entries[it!!.toInt()]) }
    if (m.look.skin.glass) {
        Choices("Glass tint", TINTS.mapIndexed { i, t -> t.first to "$i" }, { it == "${m.look.tint}" }) { m.useLook(m.look.copy(tint = it!!.toInt())) }
        Txt("See-through", size = 15, bold = true)
        Slider(m.look.clear, "See-through") { m.useLook(m.look.copy(clear = it)) }
    }
    OnOff("Easier to tell apart when colour-blind", m.look.distinct) { m.useLook(m.look.copy(distinct = it)) }
    Choices("Font", Face.entries.map { it.label to it.name }, { it == m.face.name }) { m.useFace(Face.valueOf(it!!)) }
    OnOff("Show images as thumbnails", m.showPictures, m::usePictures)
}

@Composable
fun OnOff(title: String, on: Boolean, set: (Boolean) -> Unit) =
    Choices(title, listOf("On" to "1", "Off" to "0"), { it == if (on) "1" else "0" }) { set(it == "1") }

@Composable
fun Slider(value: Float, label: String, set: (Float) -> Unit) {
    val c = LocalColors.current
    val change by rememberUpdatedState(set)
    Canvas(
        Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 12.dp)
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f, 9)
                setProgress { change(it.coerceIn(0f, 1f)); true }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    fun at(x: Float) = (x / size.width).coerceIn(0f, 1f)
                    val down = awaitFirstDown()
                    change(at(down.position.x))
                    horizontalDrag(down.id) { change(at(it.position.x)); it.consume() }
                }
            },
    ) {
        val y = size.height / 2
        val x = size.width * value
        drawLine(c.line, Offset(0f, y), Offset(size.width, y), 6.dp.toPx(), androidx.compose.ui.graphics.StrokeCap.Round)
        drawLine(c.text, Offset(0f, y), Offset(x, y), 6.dp.toPx(), androidx.compose.ui.graphics.StrokeCap.Round)
        drawCircle(c.text, 11.dp.toPx(), Offset(x, y))
        drawCircle(c.panel, 7.dp.toPx(), Offset(x, y))
    }
}

// ---- updates ----

@Composable
fun UpdateSheet(m: Model, close: () -> Unit) {
    when (val u = m.updating) {
        null, Updating.Checking -> { Txt("Checking for updates", size = 20, bold = true); Dim("Asking GitHub for the latest version.", size = 15) }
        Updating.Newest -> { Txt("You have the latest version", size = 20, bold = true); Dim("SauravScope ${BuildConfig.VERSION_NAME}", size = 15) }
        is Updating.Ready -> {
            Txt("Version ${u.release.version} is ready", size = 20, bold = true)
            Dim("You have ${BuildConfig.VERSION_NAME}." + if (u.release.url != null) " The download is ${formatBytes(u.release.size)}." else " It has no file for phones yet. Try again later.", size = 15)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button("Not now", Modifier.weight(1f), onClick = close)
                if (u.release.url != null) Button("Update", Modifier.weight(1f), Look.PRIMARY) { m.installUpdate(u.release) }
            }
            val notes = remember(u) { plainNotes(u.release.notes) }
            if (notes.isNotEmpty()) { Txt("What's new", size = 15, bold = true); Dim(notes, size = 14) }
        }
        is Updating.Loading -> {
            Txt("Downloading version ${u.release.version}", size = 20, bold = true)
            Bar(u.done)
            Dim("${formatBytes((u.release.size * u.done).toLong())} of ${formatBytes(u.release.size)}", size = 15)
            Button("Cancel", Modifier.fillMaxWidth(), onClick = close)
        }
        Updating.Installing -> { Txt("Ready to install", size = 20, bold = true); Dim("Android asks you to confirm. Your settings stay, and you can open the app again afterwards.", size = 15) }
        is Updating.Failed -> {
            Txt("The update did not work", size = 20, bold = true)
            Dim(u.why, size = 15)
            Button("Try again", Modifier.fillMaxWidth()) { m.checkForUpdate() }
        }
    }
    if (m.updating !is Updating.Ready && m.updating !is Updating.Loading) Button("Close", Modifier.fillMaxWidth(), onClick = close)
}

/** Release notes without their markup, up to the technical parts. */
internal fun plainNotes(text: String): String = text.lines().map { it.trim() }
    .takeWhile { it.trimStart('#', ' ') != "Downloads" }
    .filter { !it.startsWith("|") && !it.startsWith("```") }
    .joinToString("\n") { it.trimStart('#', ' ').replace("**", "").replace("`", "").replace(Regex("""\[([^\]]*)]\([^)]*\)"""), "$1").replace(Regex("^[-*] "), "• ") }
    .replace(Regex("\n{3,}"), "\n\n").trim().take(1800)
