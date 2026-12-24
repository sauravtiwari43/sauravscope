package com.sauravtiwari.sauravscope.ui

import android.graphics.Paint
import android.graphics.Typeface
import android.text.TextPaint
import android.text.TextUtils
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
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
    val cats: IntArray,
    val titles: Array<String?>,
    val notes: Array<String?>,
)

private const val PAD = 5f

private fun titlePaint(dp: Float, scale: Float) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
    textSize = 12 * dp * scale
    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
}
private fun notePaint(dp: Float, scale: Float) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 11 * dp * scale }

/** Runs off the main thread. Labels are shortened once here, not on every frame. */
fun makeFrame(tree: Tree, view: Int, area: Box, metric: Metric, weights: LongArray?, dp: Float): Frame = tree.read {
    val tiles = layout(tree, view, area, metric, weights, LayoutStyle(dp))
    val title = titlePaint(dp, 1f)
    val note = notePaint(dp, 1f)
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
    Frame(tree, view, tree.chain(view), area, tiles, IntArray(tiles.size) { tree.category(tiles[it].node).ordinal }, titles, notes)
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
    val fill = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val outline = remember(dp) { Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 3 * dp } }
    val title = remember(dp) { titlePaint(dp, 1f) }
    val note = remember(dp) { notePaint(dp, 1f) }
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

    Canvas(
        modifier.semantics { contentDescription = label }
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
        val top = stage.top ?: return@Canvas
        val t = stage.t
        drawIntoCanvas { canvas ->
            val g = canvas.nativeCanvas
            fun draw(layer: Layer, t: Float) {
                val f = layer.frame
                f.tiles.forEachIndexed { i, tile ->
                    val b = layer.box(i, t)
                    if (b.r < 0 || b.b < 0 || b.l > size.width || b.t > size.height || b.w <= 0 || b.h <= 0) return@forEachIndexed
                    val paper = when (tile.kind) {
                        Kind.FILE -> c.of(Category.entries[f.cats[i]])
                        Kind.CLOSED, Kind.REST -> c.folder(tile.depth + 2)
                        else -> c.folder(tile.depth)
                    }
                    fill.color = paper.toArgb()
                    val r = minOf(4 * dp, b.w / 4, b.h / 4)
                    g.drawRoundRect(b.l, b.t, b.r, b.b, r, r, fill)
                    val name = f.titles[i] ?: return@forEachIndexed
                    if (b.w < 20 * dp || b.h < 16 * dp) return@forEachIndexed
                    val ink = if (tile.kind == Kind.FILE) c.inkOn(paper) else c.text
                    val moving = t < 1f
                    if (moving) { g.save(); g.clipRect(b.l, b.t, b.r, b.b) }
                    title.color = ink.toArgb()
                    note.color = (if (tile.kind == Kind.FILE) ink.copy(alpha = 0.85f) else c.dim).toArgb()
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
            if (selected != null) {
                val i = top.frame.tiles.indexOfFirst { it.node == selected && it.kind != Kind.REST }
                if (i >= 0) {
                    val b = top.box(i, t).shrink(outline.strokeWidth / 2)
                    outline.color = c.text.toArgb()
                    g.drawRoundRect(b.l, b.t, b.r, b.b, 4 * dp, 4 * dp, outline)
                }
            }
        }
    }
}
