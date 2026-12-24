package com.sauravtiwari.sauravscope.ui

import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import com.sauravtiwari.sauravscope.core.Category

/**
 * Colour is reserved for file types; everything else is neutral. The eight hues
 * were checked for colour-blind separation on these surfaces, one set per theme.
 */
class Colors(
    val dark: Boolean,
    val canvas: Color,
    val panel: Color,
    val raised: Color,
    val line: Color,
    val text: Color,
    val dim: Color,
    val danger: Color,
    private val folderNear: Color,
    private val folderDeep: Color,
    private val cats: List<Color>,
) {
    fun of(c: Category) = cats[c.ordinal]

    /** One small step per level, so nesting reads without lines. */
    fun folder(depth: Int) = lerp(folderNear, folderDeep, minOf(depth, 6) / 6f)

    /** White on deep colours, black on bright ones. */
    fun inkOn(fill: Color): Color {
        val l = fill.luminance()
        return if (1.05f / (l + 0.05f) >= (l + 0.05f) / 0.05f * 0.55f) Color.White else Color(0xff0b0b0b)
    }
}

private fun colors(vararg v: Long) = v.map { Color(0xff000000 or it) }

val DarkColors = Colors(
    true, Color(0xff0f1012), Color(0xff191a1d), Color(0xff26282c), Color(0xff303236), Color(0xffefefef),
    Color(0xffa2a5ab), Color(0xffeb6263), Color(0xff202226), Color(0xff3c4047),
    colors(0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263, 0x73767d),
)
val LightColors = Colors(
    false, Color(0xffeceef1), Color.White, Color(0xffeff0f2), Color(0xffdfe1e5), Color(0xff191919),
    Color(0xff5f6368), Color(0xffc62f30), Color.White, Color(0xffd3d7dd),
    colors(0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647, 0x9a9ea6),
)

val LocalColors = staticCompositionLocalOf { DarkColors }
