package com.sauravtiwari.sauravscope.ui

import android.content.res.AssetManager
import android.graphics.Typeface
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.font.FontFamily
import com.sauravtiwari.sauravscope.core.By
import com.sauravtiwari.sauravscope.core.Category
import com.sauravtiwari.sauravscope.core.SLOTS

/** The looks to choose from. [dark] is null if it comes in both. */
enum class Skin(val label: String, val dark: Boolean?) {
    CLASSIC("Classic", null),
    ACRYLIC("Acrylic glass", null),
    TINTED("Tinted glass", true),
    AURORA("Aurora", true),
    NEON("Neon night", true),
    OCEAN("Ocean", false),
    SUNSET("Sunset", true),
    FOREST("Forest", false),
    PASTEL("Pastel paper", false);

    val glass get() = this == ACRYLIC || this == TINTED
}

/** Glass tints. The first one is no tint. */
val TINTS: List<Pair<String, Color?>> = listOf(
    "None" to null, "Blue" to rgb(0x2f6fe0), "Teal" to rgb(0x10a08c), "Green" to rgb(0x3f9a3a),
    "Amber" to rgb(0xd98a10), "Rose" to rgb(0xd84a7a), "Violet" to rgb(0x7d55e0),
)

/** Everything the person can choose about colour. [clear] is how much shows through glass, 0 to 1. */
data class Choice(val skin: Skin = Skin.CLASSIC, val tint: Int = 0, val clear: Float = 0.5f, val distinct: Boolean = false)

/** How a block's face is drawn. */
enum class Finish { FLAT, GLASS, GRADIENT, NEON }

/** A soft spot of colour in the background: centre and radius as a share of the screen. */
class Spot(val x: Float, val y: Float, val r: Float, color: Long) { val color = rgb(color) }

private fun rgb(v: Long) = Color(0xff000000 or v)
private val INK = rgb(0x0b0b0b)

private fun contrast(a: Color, b: Color): Float {
    val x = a.luminance(); val y = b.luminance()
    return (maxOf(x, y) + 0.05f) / (minOf(x, y) + 0.05f)
}

/** The plain parts of a look: canvas, panel, raised, line; text, dim, danger; folders; types; strongest age colour. */
private class Sheet(val surface: LongArray, val ink: LongArray, val folders: Pair<Long, Long>, val cats: LongArray, val hot: Long)

private fun l(vararg v: Long) = v

private val DARK = Sheet(l(0x0f1012, 0x191a1d, 0x26282c, 0x303236), l(0xefefef, 0xa2a5ab, 0xeb6263), 0x202226L to 0x3c4047L,
    l(0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263, 0x73767d), 0xff7a2f)
private val LIGHT = Sheet(l(0xeceef1, 0xffffff, 0xeff0f2, 0xdfe1e5), l(0x191919, 0x5f6368, 0xc62f30), 0xffffffL to 0xd3d7ddL,
    l(0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647, 0x9a9ea6), 0xd9480f)
private val FROST_LIGHT = Sheet(l(0xdfe4ee, 0xf6f8fc, 0xffffff, 0xffffff), l(0x10131c, 0x363c4a, 0xa81f24), 0xffffffL to 0xffffffL,
    l(0x6fabff, 0xffa565, 0x5fd6b4, 0xffd04f, 0xff93bf, 0x93d977, 0xb39dff, 0xff8a84, 0xc3c9d4), 0xff7a3c)
private val FROST_DARK = Sheet(l(0x14161c, 0x1d2028, 0xffffff, 0xffffff), l(0xf4f6fb, 0xc6ccd8, 0xff9a98), 0xffffffL to 0xffffffL,
    l(0x3f8ff0, 0xf07a35, 0x16b395, 0xe0a21a, 0xea5f9b, 0x35b34a, 0xa48ff5, 0xf0605f, 0x8a91a0), 0xff7a2f)
private val TINTED = Sheet(l(0x0b0e15, 0x171b26, 0xffffff, 0xffffff), l(0xf2f5fb, 0xbcc4d4, 0xff9a98), 0xffffffL to 0xffffffL,
    l(0x3385ff, 0xf2702a, 0x12c4a0, 0xe3a412, 0xf05fa0, 0x3cc455, 0x9d7bff, 0xf34b4d, 0x98a2b4), 0xff6a1f)
private val AURORA = Sheet(l(0x07121f, 0x0f1d2c, 0xffffff, 0x9cffe2), l(0xe9fbf6, 0xa9c6c6, 0xff9a98), 0x9cffe2L to 0x9cffe2L,
    l(0x1f6fd0, 0xb0561f, 0x0f7f6a, 0x86700f, 0xb03a86, 0x2f8434, 0x7a4fd8, 0xb63a48, 0x536075), 0xe0561a)
private val AURORA_ENDS = l(0x0f7f94, 0xa03a5a, 0x1f6a96, 0x4f7a24, 0x6b3fae, 0x137a72, 0x3f5cc8, 0x7a3a9a, 0x3f5270)
private val NEON = Sheet(l(0x07070c, 0x0f0f18, 0x1c1c2a, 0x2c2c42), l(0xececff, 0xa8a8c4, 0xff6d86), 0x0d0d16L to 0x161624L,
    l(0x38b6ff, 0xff8a3d, 0x1effd2, 0xffe23d, 0xff5cf0, 0x7dff5a, 0xa98bff, 0xff4d6d, 0x9aa0b8), 0xff5a1f)
private val OCEAN = Sheet(l(0xdbe8f0, 0xf5fafd, 0xe3eef5, 0xc9dbe7), l(0x0f2c42, 0x46637a, 0xb3282c), 0xf7fbfdL to 0xc3d8e5L,
    l(0x155a8a, 0xc06a2c, 0x178a86, 0xd9b44a, 0xa8456f, 0x5f9a4a, 0x7377c9, 0xc23b37, 0x76899a), 0xc8501e)
private val SUNSET = Sheet(l(0x1f111d, 0x2c1a28, 0x402a3a, 0x4a3043), l(0xffeee4, 0xd0aeb4, 0xff8f86), 0x35202fL to 0x5a3d4fL,
    l(0xf58a5c, 0xb99af0, 0xf9b4cc, 0xf6cd58, 0xdc5c93, 0x93c99c, 0x7f9fe6, 0xe0483c, 0xa3919f), 0xff6b35)
private val FOREST = Sheet(l(0xe4e1d2, 0xf8f6ee, 0xece9dc, 0xd3cfbd), l(0x222c1c, 0x5b6250, 0xa62b22), 0xfaf8f1L to 0xcfcab4L,
    l(0x2f6b3c, 0xb5622c, 0x2f8791, 0xcfa53a, 0x96507a, 0x8fae4b, 0x5563a8, 0x8f2f2b, 0x8d8778), 0xb5451b)
private val PASTEL = Sheet(l(0xefe8e0, 0xfffcf8, 0xf4eee7, 0xe2d9ce), l(0x332c2a, 0x6b605c, 0xb3282c), 0xfffdfaL to 0xdfd4c8L,
    l(0xa9cbf2, 0xf6bd8f, 0xa3dfcd, 0xf5e192, 0xefb0d2, 0xc3dea0, 0xc8b8f2, 0xf09f98, 0xd2cbc2), 0xee8a55)

/** The widely used Okabe-Ito colours, which stay apart in every common kind of colour blindness. */
private val DISTINCT_LIGHT = l(0x0072b2, 0xe69f00, 0x009e73, 0xf0e442, 0xcc79a7, 0x56b4e9, 0xd55e00, 0x2b2f36, 0xa3a7ad)
private val DISTINCT_DARK = l(0x1f86cc, 0xe69f00, 0x009e73, 0xf0e442, 0xcc79a7, 0x7cc8f2, 0xd55e00, 0xeceff4, 0x7d828a)

private val FROST_SPOTS = listOf(Spot(.12f, .15f, .55f, 0x8fb4ff), Spot(.88f, .10f, .50f, 0xf0a9d0), Spot(.72f, .95f, .60f, 0xf7c79a), Spot(.2f, .95f, .5f, 0x9fe0d4))
private val FROST_DARK_SPOTS = listOf(Spot(.12f, .15f, .55f, 0x2c4a86), Spot(.88f, .10f, .50f, 0x6a3560), Spot(.72f, .95f, .60f, 0x6b4426), Spot(.2f, .95f, .5f, 0x1f5a56))
private val TINTED_SPOTS = listOf(Spot(.05f, .05f, .70f, 0x24405f), Spot(.95f, .95f, .65f, 0x452652), Spot(.9f, .05f, .45f, 0x143a3c))
private val AURORA_SPOTS = listOf(Spot(.15f, .10f, .65f, 0x0d4a4c), Spot(.90f, .20f, .60f, 0x33206a), Spot(.55f, 1f, .65f, 0x0c3a5a))

/** All colours of one look. Same values as on Windows and the Mac. */
class Colors(choice: Choice, wantDark: Boolean) {
    val dark = choice.skin.dark ?: wantDark
    private val sheet = when (choice.skin) {
        Skin.CLASSIC -> if (dark) DARK else LIGHT
        Skin.ACRYLIC -> if (dark) FROST_DARK else FROST_LIGHT
        Skin.TINTED -> TINTED
        Skin.AURORA -> AURORA
        Skin.NEON -> NEON
        Skin.OCEAN -> OCEAN
        Skin.SUNSET -> SUNSET
        Skin.FOREST -> FOREST
        Skin.PASTEL -> PASTEL
    }
    val canvas = rgb(sheet.surface[0])
    /** Sheets, and the ink on strong buttons. Never see-through. */
    val panel: Color
    /** Cards and bars over the background. */
    val card: Color
    val raised: Color
    val line: Color
    val text = rgb(sheet.ink[0])
    val dim = rgb(sheet.ink[1])
    val danger = rgb(sheet.ink[2])
    val finish = when (choice.skin) {
        Skin.ACRYLIC, Skin.TINTED -> Finish.GLASS
        Skin.AURORA -> Finish.GRADIENT
        Skin.NEON -> Finish.NEON
        else -> Finish.FLAT
    }
    /** Opacity of a block's face. */
    val face: Float
    private val plain = choice.skin == Skin.CLASSIC
    private val cats = (if (!choice.distinct) sheet.cats else if (dark) DISTINCT_DARK else DISTINCT_LIGHT).map(::rgb)
    private val ends = if (choice.skin == Skin.AURORA && !choice.distinct) AURORA_ENDS.map(::rgb) else cats
    private val folderNear: Color
    private val folderDeep: Color
    private val base: Color
    private val spots: List<Spot>
    /** Laid over the background, so that what is on it reads well. */
    private val ground: Color

    init {
        val plainPanel = rgb(sheet.surface[1])
        val clear = choice.clear.coerceIn(0f, 1f)
        fun mix(a: Float, b: Float) = a + (b - a) * clear
        when (finish) {
            Finish.GLASS -> {
                val tint = TINTS.getOrNull(choice.tint)?.second
                val edge = if (dark) Color.White else rgb(0x1c2540)
                raised = edge.copy(alpha = if (dark) .12f else .08f)
                line = edge.copy(alpha = if (dark) .16f else .12f)
                folderNear = Color.White.copy(alpha = if (dark) .07f else .34f)
                folderDeep = Color.White.copy(alpha = if (dark) .05f else .20f)
                val tone = if (tint == null) plainPanel else lerp(plainPanel, tint, if (dark) .34f else .26f)
                panel = if (tint == null) plainPanel else lerp(plainPanel, tint, if (dark) .10f else .07f)
                base = if (tint == null) canvas else lerp(canvas, tint, .35f)
                val tinted = choice.skin == Skin.TINTED
                card = tone.copy(alpha = if (tinted) mix(.72f, .34f) else if (dark) mix(.82f, .42f) else mix(.82f, .46f))
                ground = tone.copy(alpha = if (tinted) mix(.45f, .10f) else if (dark) mix(.55f, .12f) else mix(.50f, .10f))
                face = if (tinted) mix(.70f, .44f) else if (dark) mix(.86f, .62f) else mix(.92f, .70f)
                spots = if (tinted) TINTED_SPOTS else if (dark) FROST_DARK_SPOTS else FROST_SPOTS
            }
            Finish.GRADIENT -> {
                val edge = rgb(0x9cffe2)
                raised = edge.copy(alpha = .10f)
                line = edge.copy(alpha = .14f)
                folderNear = edge.copy(alpha = .06f)
                folderDeep = edge.copy(alpha = .05f)
                panel = plainPanel
                card = plainPanel.copy(alpha = .55f)
                base = canvas
                ground = Color.Transparent
                face = 1f
                spots = AURORA_SPOTS
            }
            else -> {
                raised = rgb(sheet.surface[2])
                line = rgb(sheet.surface[3])
                folderNear = rgb(sheet.folders.first)
                folderDeep = rgb(sheet.folders.second)
                panel = plainPanel
                card = plainPanel
                base = canvas
                ground = Color.Transparent
                face = 1f
                spots = emptyList()
            }
        }
    }

    fun of(c: Category) = cats[c.ordinal]

    /** The colour of a group, in lists and on the map. */
    fun slot(by: By, i: Int): Color {
        if (by != By.AGE) return cats[i.coerceIn(0, SLOTS)]
        // One colour that grows stronger with age.
        return lerp(rgb(if (dark) 0x5a6070 else 0xccd1d9), rgb(sheet.hot), i.coerceIn(0, 4) / 4f)
    }

    /** Second colour of a gradient. */
    fun end(by: By, i: Int) = if (by == By.AGE) lerp(slot(by, i), INK, .22f) else ends[i.coerceIn(0, SLOTS)]

    /** One small step per level, so nesting reads without lines. */
    fun folder(depth: Int) = when {
        // See-through layers add up by themselves.
        folderNear.alpha < 1f -> if (depth == 0) folderNear else folderDeep
        else -> lerp(folderNear, folderDeep, minOf(depth, 6) / 6f)
    }

    /** White on deep colours, black on bright ones. */
    fun inkOn(fill: Color): Color {
        val l = fill.luminance()
        return if (1.05f / (l + 0.05f) >= (l + 0.05f) / 0.05f * 0.55f) Color.White else INK
    }

    /** Ink for names on a block. */
    fun ink(by: By, i: Int): Color {
        val f = slot(by, i)
        return when (finish) {
            Finish.NEON -> lerp(f, Color.White, .25f)
            Finish.GRADIENT -> if (contrast(lerp(f, end(by, i), .3f), Color.White) >= 4f) Color.White else INK
            Finish.GLASS -> {
                val under = folder(0).compositeOver(ground.compositeOver(if (dark) base else rgb(0xd4d9e2)))
                val seen = f.copy(alpha = face).compositeOver(under)
                val first = if (dark) Color.White else INK
                if (contrast(seen, first) >= 4f) first else if (dark) INK else Color.White
            }
            Finish.FLAT -> if (plain) inkOn(f) else if (contrast(f, Color.White) >= 4.5f) Color.White else INK
        }
    }

    /** Paints what lies behind everything. */
    fun backdrop() = Modifier.drawBehind {
        drawRect(base)
        scale(size.width, size.height, Offset.Zero) {
            for (s in spots) {
                fun at(share: Float) = s.color.copy(alpha = share)
                val brush = Brush.radialGradient(0f to at(1f), .25f to at(.88f), .5f to at(.56f), .75f to at(.19f), 1f to at(0f), center = Offset(s.x, s.y), radius = s.r)
                drawRect(brush, Offset.Zero, Size(1f, 1f))
            }
        }
        if (ground.alpha > 0f) drawRect(ground)
    }
}

/** Fonts to choose from. The files are the ones the desktop app uses. */
enum class Face(val label: String, private val file: String?, private val strong: String? = null) {
    SYSTEM("System", null),
    INTER("Inter", "Inter.ttf"),
    ROBOTO("Roboto", "Roboto.ttf"),
    OPEN_SANS("Open Sans", "OpenSans.ttf"),
    POPPINS("Poppins", "Poppins-Regular.ttf", "Poppins-SemiBold.ttf"),
    MONTSERRAT("Montserrat", "Montserrat.ttf");

    fun load(assets: AssetManager): Type {
        if (file == null) return Type(Typeface.create("sans-serif", Typeface.NORMAL), Typeface.create("sans-serif-medium", Typeface.NORMAL), true)
        fun make(name: String, weight: Int): Typeface =
            Typeface.Builder(assets, name).apply { if (strong == null) setFontVariationSettings("'wght' $weight") }.build() ?: Typeface.DEFAULT
        return Type(make(file, 400), make(strong ?: file, 600), false)
    }
}

/** A loaded font in both weights the app uses. */
class Type(val normal: Typeface, val bold: Typeface, val system: Boolean) {
    val family = if (system) FontFamily.Default else FontFamily(androidx.compose.ui.text.font.Typeface(normal))
    val strong = if (system) FontFamily.Default else FontFamily(androidx.compose.ui.text.font.Typeface(bold))
}

val LocalColors = staticCompositionLocalOf { Colors(Choice(), true) }
val LocalType = staticCompositionLocalOf { Type(Typeface.DEFAULT, Typeface.DEFAULT_BOLD, true) }
