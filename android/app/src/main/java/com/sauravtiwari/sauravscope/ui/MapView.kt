package com.sauravtiwari.sauravscope.ui

import android.graphics.Paint
import android.text.TextPaint
import android.graphics.Canvas as Native
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Shader
import android.text.TextUtils
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box as Stack
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import com.sauravtiwari.sauravscope.Picture
import com.sauravtiwari.sauravscope.Pictures
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import com.sauravtiwari.sauravscope.core.*

/** One finished layout with everything drawing needs, so it never touches the tree. */
class Frame(
    val tree: Tree,
    val view: Int,
    /** From the root to [view]. */
    val chain: List<Int>,
    val area: Box,
    val tiles: List<Tile>,
    /** Colour group per tile; -1 for the plain look of a folder. */
    val slots: IntArray,
    val by: By,
    val type: Type,
    /** Files to show as pictures. */
    val pictures: Array<String?>,
    val titles: Array<String?>,
    val notes: Array<String?>,
)

private const val PAD = 5f

private fun titlePaint(dp: Float, type: Type) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 12 * dp; typeface = type.bold }
private fun notePaint(dp: Float, type: Type) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 11 * dp; typeface = type.normal }

/** What a layout depends on besides the tree. */
class FrameStyle(val metric: Metric, val by: By, val mains: List<Int>, val detail: Int, val type: Type, val pictures: Boolean, val now: Int)

/** Runs off the main thread. Labels are shortened once here, not on every frame. */
fun makeFrame(tree: Tree, view: Int, area: Box, weights: LongArray?, dp: Float, s: FrameStyle): Frame = tree.read {
    val tiles = layout(tree, view, area, s.metric, weights, LayoutStyle(dp, s.detail))
    val title = titlePaint(dp, s.type)
    val note = notePaint(dp, s.type)
    val titles = arrayOfNulls<String>(tiles.size)
    val notes = arrayOfNulls<String>(tiles.size)
    fun fit(s: String, p: TextPaint, w: Float) = TextUtils.ellipsize(s, p, w, TextUtils.TruncateAt.END).toString().takeIf { it.length > 1 }
    tiles.forEachIndexed { i, t ->
        val w = t.box.w - 2 * PAD * dp
        if (w < 24 * dp || t.box.h < 18 * dp || t.kind == Kind.UNTITLED) return@forEachIndexed
        val size = formatBytes(t.bytes)
        if (t.kind == Kind.FOLDER) {
            val sizeWidth = note.measureText(size)
            val roomy = w > sizeWidth + 60 * dp
            titles[i] = fit(tree.name(t.node), title, if (roomy) w - sizeWidth - 8 * dp else w)
            if (roomy) notes[i] = size
        } else {
            titles[i] = fit(if (t.kind == Kind.REST) plural(t.items, "small item", "small items") else tree.name(t.node), title, w)
            if (t.box.h > 36 * dp && note.measureText(size) <= w) notes[i] = size
        }
    }
    val slots = IntArray(tiles.size) {
        val t = tiles[it]
        when {
            t.kind == Kind.FILE -> paintSlot(tree, s.by, view, s.mains, t.node, s.now)
            t.kind != Kind.CLOSED || minOf(t.box.w, t.box.h) < 9 * dp -> -1
            s.by == By.FOLDER -> paintSlot(tree, s.by, view, s.mains, t.node, s.now)
            else -> mainSlot(tree, s.by, t.node, s.metric, s.now)
        }
    }
    val pictures = Array(tiles.size) {
        val t = tiles[it]
        val shown = s.pictures && t.kind == Kind.FILE && minOf(t.box.w, t.box.h) >= 36 * dp && tree.category(t.node) == Category.IMAGE
        if (shown) tree.path(t.node) else null
    }
    Frame(tree, view, tree.chain(view), area, tiles, slots, s.by, s.type, pictures, titles, notes)
}

private class Layer(val frame: Frame, val from: Array<Box>, val to: Array<Box>) {
    fun box(i: Int, t: Float): Box {
        val a = from[i]; val b = to[i]
        if (t >= 1f) return b
        return Box(a.l + (b.l - a.l) * t, a.t + (b.t - a.t) * t, a.r + (b.r - a.r) * t, a.b + (b.b - a.b) * t)
    }
}

/** What is on screen now, including the change under way. */
private class Stage {
    var top by mutableStateOf<Layer?>(null)
    /** The view being left, during a zoom. */
    var under by mutableStateOf<Layer?>(null)
    var fade = false
    var t by mutableFloatStateOf(1f)

    fun push(f: Frame) {
        val old = top
        val target = Array(f.tiles.size) { f.tiles[it].box }
        under = null
        fade = false
        if (old == null || old.frame.tree !== f.tree) {
            top = Layer(f, target, target)
            fade = true
        } else if (old.frame.view != f.view) {
            val now = Array(old.frame.tiles.size) { old.box(it, t) }
            val into = f.chain.contains(old.frame.view)
            val area = f.area
            if (into) {
                // The new view grows out of the place it had in the old one.
                val at = f.chain.asReversed().firstNotNullOfOrNull { n ->
                    old.frame.tiles.indexOfFirst { it.node == n && it.kind != Kind.REST }.takeIf { it >= 0 }
                }?.let { now[it] } ?: area.shrink(minOf(area.w, area.h) * 0.2f)
                under = Layer(old.frame, now, Array(now.size) { remap(now[it], at, area) })
                top = Layer(f, Array(target.size) { remap(target[it], area, at) }, target)
            } else {
                val at = old.frame.chain.asReversed().firstNotNullOfOrNull { n ->
                    f.tiles.indexOfFirst { it.node == n && it.kind != Kind.REST }.takeIf { it >= 0 }
                }?.let { target[it] } ?: area.shrink(minOf(area.w, area.h) * 0.2f)
                under = Layer(old.frame, now, Array(now.size) { remap(now[it], area, at) })
                top = Layer(f, Array(target.size) { remap(target[it], at, area) }, target)
            }
            fade = true
        } else {
            val was = HashMap<Long, Box>(old.frame.tiles.size * 2)
            old.frame.tiles.forEachIndexed { i, x -> was[x.key] = old.box(i, t) }
            top = Layer(f, Array(target.size) { i ->
                val b = target[i]
                was[f.tiles[i].key] ?: Box((b.l + b.r) / 2, (b.t + b.b) / 2, (b.l + b.r) / 2, (b.t + b.b) / 2)
            }, target)
        }
        t = 0f
    }
}

/**
 * The treemap. Tap selects, a second tap on the selection goes in, spreading two
 * fingers goes into the folder under them and pinching goes back up.
 */
@Composable
fun MapView(
    frame: Frame?,
    pictures: Pictures,
    selected: Int?,
    label: String,
    onSize: (Float, Float, Float) -> Unit,
    onSelect: (Int?) -> Unit,
    onEnter: (Int) -> Unit,
    onUp: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalColors.current
    val density = LocalDensity.current
    val dp = density.density
    val stage = remember { Stage() }
    val brush = remember(c, dp) { Brush(c, dp) }
    /** The block under a finger that is held down and moved around. */
    var held by remember { mutableStateOf<Int?>(null) }
    val outline = remember(dp) { Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 3 * dp } }
    val type = LocalType.current
    val title = remember(dp, type) { titlePaint(dp, type) }
    val note = remember(dp, type) { notePaint(dp, type) }
    val feel = LocalHapticFeedback.current
    val current by rememberUpdatedState(frame)
    val chosen by rememberUpdatedState(selected)
    val select by rememberUpdatedState(onSelect)
    val enter by rememberUpdatedState(onEnter)
    val leave by rememberUpdatedState(onUp)

    LaunchedEffect(frame) {
        if (frame == null) { stage.top = null; stage.under = null; return@LaunchedEffect }
        stage.push(frame)
        // Follows the system's animation speed, including "remove animations".
        animate(0f, 1f, animationSpec = tween(if (stage.under != null) 340 else 280, easing = FastOutSlowInEasing)) { v, _ -> stage.t = v }
        stage.under = null
    }

    /** Folder to open for a point: the outermost one below the current view. */
    fun outerFolder(p: Offset): Int? = current?.tiles?.firstOrNull {
        it.depth == 0 && it.box.has(p.x, p.y) && it.kind != Kind.FILE && it.kind != Kind.REST
    }?.node

    fun hit(p: Offset) = current?.let { f -> f.tiles.lastOrNull { it.box.has(p.x, p.y) }?.node?.takeIf { it != f.view } }

    Stack(modifier) {
    Canvas(
        Modifier.fillMaxSize().semantics { contentDescription = label }
            .pointerInput(Unit) {
                detectTapGestures { p ->
                    val f = current ?: return@detectTapGestures
                    // Folders come before their contents, so the last hit is the innermost.
                    val hit = f.tiles.lastOrNull { it.box.has(p.x, p.y) }
                    val node = hit?.node?.takeIf { it != f.view }
                    if (node == null || node != chosen) { select(node); return@detectTapGestures }
                    val folder = if (hit.kind == Kind.FILE) f.tree.read { f.tree.parent[node] } else node
                    if (folder != f.view) enter(folder)
                }
            }
            .pointerInput(Unit) {
                // Hold, then move: the path under the finger lights up. Letting go selects.
                detectDragGesturesAfterLongPress(
                    onDragStart = { held = hit(it); feel.performHapticFeedback(HapticFeedbackType.LongPress) },
                    onDragEnd = { held?.let(select); held = null },
                    onDragCancel = { held = null },
                ) { e, _ -> held = hit(e.position) }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    var zoom = 1f
                    var used = false
                    var at: Offset? = null
                    do {
                        val e = awaitPointerEvent()
                        val down = e.changes.filter { it.pressed }
                        if (down.size >= 2) {
                            // calculateCentroid has no answer when both fingers land at once.
                            val middle = at ?: (down.fold(Offset.Zero) { sum, x -> sum + x.position } / down.size.toFloat()).also { at = it }
                            zoom *= e.calculateZoom()
                            e.changes.forEach { it.consume() }
                            if (!used && zoom > 1.3f) { used = true; outerFolder(middle)?.let(enter) }
                            if (!used && zoom < 0.77f) { used = true; leave() }
                        }
                    } while (e.changes.any { it.pressed })
                }
            },
    ) {
        onSize(size.width, size.height, dp)
        // Draws again when a picture arrives.
        pictures.arrived
        val top = stage.top ?: return@Canvas
        val t = stage.t
        drawIntoCanvas { canvas ->
            val g = canvas.nativeCanvas
            fun draw(layer: Layer, t: Float) {
                val f = layer.frame
                f.tiles.forEachIndexed { i, tile ->
                    val b = layer.box(i, t)
                    if (b.r < 0 || b.b < 0 || b.l > size.width || b.t > size.height || b.w <= 0 || b.h <= 0) return@forEachIndexed
                    val r = minOf(4 * dp, b.w / 4, b.h / 4)
                    val slot = f.slots[i]
                    val picture = f.pictures[i]?.let(pictures::get)
                    when {
                        picture != null -> brush.picture(g, b, r, picture)
                        slot >= 0 -> brush.block(g, b, r, f.by, slot)
                        else -> brush.folder(g, b, r, if (tile.kind == Kind.CLOSED || tile.kind == Kind.REST) tile.depth + 2 else tile.depth)
                    }
                    val name = f.titles[i] ?: return@forEachIndexed
                    if (b.w < 20 * dp || b.h < 16 * dp) return@forEachIndexed
                    if (picture != null) {
                        if (b.h < 64 * dp) return@forEachIndexed
                        brush.band(g, b, r)
                        title.color = android.graphics.Color.WHITE
                        g.drawText(name, b.l + PAD * dp, b.b - 6 * dp, title)
                        return@forEachIndexed
                    }
                    val ink = if (slot >= 0) brush.ink(f.by, slot) else c.text
                    val moving = t < 1f
                    if (moving) { g.save(); g.clipRect(b.l, b.t, b.r, b.b) }
                    title.color = ink.toArgb()
                    note.color = (if (slot >= 0) ink.copy(alpha = 0.88f) else c.dim).toArgb()
                    g.drawText(name, b.l + PAD * dp, b.t + 14 * dp, title)
                    f.notes[i]?.let {
                        if (tile.kind == Kind.FOLDER) g.drawText(it, b.r - PAD * dp - note.measureText(it), b.t + 14 * dp, note)
                        else g.drawText(it, b.l + PAD * dp, b.t + 28 * dp, note)
                    }
                    if (moving) g.restore()
                }
            }
            stage.under?.let { draw(it, t) }
            val fading = stage.fade && t < 1f
            if (fading) g.saveLayerAlpha(0f, 0f, size.width, size.height, (t * 255).toInt())
            draw(top, t)
            if (fading) g.restore()
            val marked = held ?: selected
            if (marked != null) {
                val i = top.frame.tiles.indexOfFirst { it.node == marked && it.kind != Kind.REST }
                if (i >= 0) {
                    // The folders around it, fainter the further out they are.
                    var up = top.frame.tiles[i].parent
                    var strength = 0.75f
                    while (up >= 0) {
                        val b = top.box(up, t)
                        brush.trail(g, b, minOf(4 * dp, b.w / 4, b.h / 4), strength)
                        strength = maxOf(0.3f, strength - 0.15f)
                        up = top.frame.tiles[up].parent
                    }
                    val b = top.box(i, t).shrink(outline.strokeWidth / 2)
                    outline.color = c.text.toArgb()
                    g.drawRoundRect(b.l, b.t, b.r, b.b, 4 * dp, 4 * dp, outline)
                }
            }
        }
    }
    val f = frame
    val at = held
    if (at != null && f != null) {
        val (names, size) = remember(at, f) {
            f.tree.read { f.tree.chain(at).drop(f.chain.size).map(f.tree::name) to f.tiles.firstOrNull { it.node == at }?.bytes }
        }
        Column(
            Modifier.align(Alignment.TopCenter).padding(8.dp).clip(RoundedCornerShape(12.dp)).background(c.text).padding(14.dp, 9.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Txt(names.joinToString(" \u203a "), size = 14, bold = true, color = c.panel, lines = 3)
            if (size != null) Txt(formatBytes(size), size = 13, color = c.panel)
        }
    }
    }
}

/** Paints blocks in the finish of a look. Keeps its shaders, so a frame makes no new ones. */
private class Brush(private val c: Colors, private val dp: Float) {
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val pen = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = dp }
    private val shade = Paint(Paint.ANTI_ALIAS_FLAG)
    private val place = Matrix()
    private val shine = LinearGradient(
        0f, 0f, 0f, 1f,
        intArrayOf(Color.White.copy(alpha = if (c.dark) .20f else .34f).toArgb(), 0x00ffffff, 0x00000000, Color.Black.copy(alpha = if (c.dark) .20f else .05f).toArgb()),
        floatArrayOf(0f, .5f, .5f, 1f), Shader.TileMode.CLAMP,
    )
    private val dusk = LinearGradient(0f, 0f, 0f, 1f, 0x00000000, 0xcc000000.toInt(), Shader.TileMode.CLAMP)
    private val slopes = HashMap<Int, LinearGradient>()
    private val inks = HashMap<Int, Color>()

    fun ink(by: By, slot: Int) = inks.getOrPut(by.ordinal * 16 + slot) { c.ink(by, slot) }

    private fun edge(g: Native, b: Box, r: Float, width: Float, color: Color) {
        pen.strokeWidth = width
        pen.color = color.toArgb()
        val d = width / 2
        g.drawRoundRect(b.l + d, b.t + d, b.r - d, b.b - d, r, r, pen)
    }

    private fun shaded(g: Native, b: Box, r: Float, s: LinearGradient) {
        place.setScale(b.w, b.h)
        place.postTranslate(b.l, b.t)
        s.setLocalMatrix(place)
        shade.shader = s
        g.drawRoundRect(b.l, b.t, b.r, b.b, r, r, shade)
    }

    fun block(g: Native, b: Box, r: Float, by: By, slot: Int) {
        val face = c.slot(by, slot)
        val roomy = b.w > 9 * dp && b.h > 9 * dp
        fill.color = (if (c.finish == Finish.NEON) lerp(c.canvas, face, .15f) else face.copy(alpha = c.face)).toArgb()
        if (c.finish == Finish.GRADIENT && roomy) {
            shaded(g, b, r, slopes.getOrPut(by.ordinal * 16 + slot) { LinearGradient(0f, 0f, 1f, 1f, face.toArgb(), c.end(by, slot).toArgb(), Shader.TileMode.CLAMP) })
            return
        }
        g.drawRoundRect(b.l, b.t, b.r, b.b, r, r, fill)
        if (c.finish == Finish.NEON) {
            if (roomy) edge(g, b, r, 3 * dp, face.copy(alpha = .22f))
            edge(g, b, r, dp, face)
        } else if (c.finish == Finish.GLASS && roomy) {
            shaded(g, b, r, shine)
            edge(g, b, r, dp, Color.White.copy(alpha = if (c.dark) .24f else .55f))
        }
    }

    fun folder(g: Native, b: Box, r: Float, depth: Int) {
        fill.color = c.folder(depth).toArgb()
        g.drawRoundRect(b.l, b.t, b.r, b.b, r, r, fill)
        if (c.finish != Finish.FLAT && b.w > 9 * dp && b.h > 9 * dp) edge(g, b, r, dp, c.line)
    }

    fun picture(g: Native, b: Box, r: Float, p: Picture) {
        // Fills the block; what does not fit is cut off evenly.
        val k = maxOf(b.w / p.bitmap.width, b.h / p.bitmap.height)
        place.setScale(k, k)
        place.postTranslate((b.l + b.r - p.bitmap.width * k) / 2, (b.t + b.b - p.bitmap.height * k) / 2)
        p.shader.setLocalMatrix(place)
        shade.shader = p.shader
        shade.isFilterBitmap = true
        g.drawRoundRect(b.l, b.t, b.r, b.b, r, r, shade)
    }

    fun band(g: Native, b: Box, r: Float) = shaded(g, Box(b.l, b.b - 26 * dp, b.r, b.b), r, dusk)

    fun trail(g: Native, b: Box, r: Float, strength: Float) = edge(g, b, r, 1.5f * dp, c.text.copy(alpha = strength))
}
