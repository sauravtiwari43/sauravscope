package com.sauravtiwari.sauravscope.core

data class Box(val l: Float, val t: Float, val r: Float, val b: Float) {
    val w get() = r - l
    val h get() = b - t
    fun has(x: Float, y: Float) = x >= l && x < r && y >= t && y < b
    fun shrink(d: Float) = Box(l + d, t + d, r - d, b - d)
}

/** Maps [r] from the space of [from] to the space of [to]. */
fun remap(r: Box, from: Box, to: Box): Box {
    val sx = to.w / maxOf(from.w, 0.001f)
    val sy = to.h / maxOf(from.h, 0.001f)
    return Box(to.l + (r.l - from.l) * sx, to.t + (r.t - from.t) * sy, to.l + (r.r - from.l) * sx, to.t + (r.b - from.t) * sy)
}

enum class Kind {
    FILE,
    /** A folder with a title and its contents. */
    FOLDER,
    /** A folder with no room for a title: only its contents show. */
    UNTITLED,
    /** A folder too small to show anything inside it. */
    CLOSED,
    /** Everything in a folder that is too small to draw, as one block. */
    REST,
}

class Tile(
    /** For [Kind.REST], the folder that holds the items. */
    val node: Int,
    val kind: Kind,
    val box: Box,
    val depth: Int,
    /** Index of the enclosing tile, or -1. Always earlier in the list. */
    val parent: Int,
    val bytes: Long,
    val items: Int = 0,
) {
    /** Identity across layouts. */
    val key get() = node.toLong() * 2 + if (kind == Kind.REST) 1 else 0
}

/** Sizes in pixels. */
class LayoutStyle(val dp: Float, detail: Int = DETAIL) {
    val header = floatArrayOf(20f, 18f, 16f)[maxOf(0, detail - DETAIL)] * dp
    val pad = floatArrayOf(3f, 2f, 1.5f)[maxOf(0, detail - DETAIL)] * dp
    val gap = floatArrayOf(2f, 1.5f, 1f)[maxOf(0, detail - DETAIL)] * dp
    val minArea = floatArrayOf(110f, 56f, 26f)[maxOf(0, detail - DETAIL)] * dp * dp
    /** Folders this deep are shown closed. */
    val levels = if (detail >= DETAIL) Int.MAX_VALUE else intArrayOf(1, 2, 3, 5)[detail]
}

/** Steps of detail, from the main folders alone to the smallest blocks. */
const val DETAILS = 7
const val DETAIL = 4

/**
 * Lays out [weights] (largest first, all positive) inside [area]. Each block's
 * area is proportional to its weight, and together they fill [area].
 */
fun squarify(weights: DoubleArray, area: Box): List<Box> {
    val out = ArrayList<Box>(weights.size)
    val total = weights.sum()
    var x = area.l.toDouble(); var y = area.t.toDouble()
    var w = area.w.toDouble(); var h = area.h.toDouble()
    if (total <= 0 || w <= 0 || h <= 0) return weights.map { Box(area.l, area.t, area.l, area.t) }
    val scale = w * h / total
    var i = 0
    while (i < weights.size) {
        val side = minOf(w, h)
        val largest = weights[i] * scale
        fun worst(sum: Double, smallest: Double) =
            maxOf(side * side * largest / (sum * sum), sum * sum / (side * side * smallest))
        var sum = largest
        var score = worst(sum, largest)
        var end = i + 1
        while (end < weights.size) {
            val a = weights[end] * scale
            val next = worst(sum + a, a)
            if (next > score) break
            sum += a; score = next; end++
        }
        val long = maxOf(w, h)
        val thick = if (end == weights.size) long else minOf(sum / side, long)
        var along = 0.0
        for (k in i until end) {
            val len = if (k + 1 == end) side - along else weights[k] * scale / sum * side
            out += if (w >= h) Box(x.toFloat(), (y + along).toFloat(), (x + thick).toFloat(), (y + along + len).toFloat())
            else Box((x + along).toFloat(), y.toFloat(), (x + along + len).toFloat(), (y + thick).toFloat())
            along += len
        }
        if (w >= h) { x += thick; w = maxOf(0.0, w - thick) } else { y += thick; h = maxOf(0.0, h - thick) }
        i = end
    }
    return out
}

/** Tiles for the contents of [view], folders before what they hold. */
fun layout(tree: Tree, view: Int, area: Box, metric: Metric, weights: LongArray?, style: LayoutStyle): List<Tile> {
    class Open(val dir: Int, val area: Box, val tile: Int)
    fun bytesOf(i: Int) = when {
        tree.has(i, Flag.REMOVED) -> 0L
        weights == null -> tree.bytes(i, metric)
        else -> weights.getOrElse(i) { 0L }
    }
    val tiles = ArrayList<Tile>()
    val open = ArrayDeque(listOf(Open(view, area, -1)))
    while (open.isNotEmpty()) {
        val o = open.removeFirst()
        val kids = tree.kids(o.dir)
        val total = kids.sumOf { bytesOf(it) }
        if (total == 0L || o.area.w < 3 || o.area.h < 3) continue
        val perByte = o.area.w.toDouble() * o.area.h / total
        var rest = 0L
        var restItems = 0
        val kept = ArrayList<Int>()
        for (k in kids) {
            val b = bytesOf(k)
            if (b == 0L) continue
            if (b * perByte < style.minArea) { rest += b; restItems++ } else kept += k
        }
        kept.sortWith(compareBy({ -bytesOf(it) }, { it }))
        // The merged block goes last whatever its size: a steady place is easier to follow.
        val sizes = DoubleArray(kept.size + if (rest > 0) 1 else 0) { if (it < kept.size) bytesOf(kept[it]).toDouble() else rest.toDouble() }
        val depth = if (o.tile < 0) 0 else tiles[o.tile].depth + 1
        squarify(sizes, o.area).forEachIndexed { i, r ->
            val box = r.shrink(minOf(style.gap / 2, r.w * 0.2f, r.h * 0.2f))
            if (i == kept.size) {
                tiles += Tile(o.dir, Kind.REST, box, depth, o.tile, rest, restItems)
                return@forEachIndexed
            }
            val n = kept[i]
            val kind = when {
                !tree.isDir(n) -> Kind.FILE
                depth + 1 >= style.levels -> Kind.CLOSED
                box.w >= 48 * style.dp && box.h >= style.header + 16 * style.dp -> Kind.FOLDER
                box.w >= 9 * style.dp && box.h >= 9 * style.dp -> Kind.UNTITLED
                else -> Kind.CLOSED
            }
            tiles += Tile(n, kind, box, depth, o.tile, bytesOf(n))
            if (kind == Kind.FOLDER) {
                val inside = Box(box.l + style.pad, box.t + style.header, box.r - style.pad, box.b - style.pad)
                open.addLast(Open(n, inside, tiles.size - 1))
            } else if (kind == Kind.UNTITLED) open.addLast(Open(n, box, tiles.size - 1))
        }
    }
    return tiles
}
