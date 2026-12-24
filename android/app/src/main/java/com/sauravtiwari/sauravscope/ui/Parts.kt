package com.sauravtiwari.sauravscope.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Line icons on a 24-unit grid. */
enum class Glyph(d: String) {
    BACK("M20 12H4M11 5l-7 7 7 7"),
    CLOSE("M6 6l12 12M18 6L6 18"),
    SEARCH("M4 10.5a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0 -13 0M15.5 15.5L20 20"),
    FILTER("M4 6h16M7 12h10M10 18h4"),
    REFRESH("M20 12a8 8 0 1 1 -2.5 -5.8M20 4v5h-5"),
    SETTINGS("M4 7h9M17 7h3M4 17h3M11 17h9M13 7a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M7 17a2 2 0 1 0 4 0a2 2 0 1 0 -4 0"),
    PHONE("M8 3h8a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2H8a2 2 0 0 1 -2 -2V5a2 2 0 0 1 2 -2M11 18h2"),
    CARD("M7 3h7l4 4v12a2 2 0 0 1 -2 2H8a2 2 0 0 1 -2 -2V4a1 1 0 0 1 1 -1M10 7v3M13 7v3"),
    FOLDER("M3 7a2 2 0 0 1 2 -2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2z"),
    BIN("M5 7h14M10 7V4h4v3M7 7l1 13h8l1 -13M10.5 11v5M13.5 11v5"),
    OPEN("M19 13v5a2 2 0 0 1 -2 2H6a2 2 0 0 1 -2 -2V7a2 2 0 0 1 2 -2h5M14 4h6v6M20 4l-9 9"),
    SHARE("M12 15V4M8 7.5L12 3.5l4 4M6 11v7a2 2 0 0 0 2 2h8a2 2 0 0 0 2 -2v-7"),
    COPY("M9 9h9a1 1 0 0 1 1 1v9a1 1 0 0 1 -1 1H9a1 1 0 0 1 -1 -1V10a1 1 0 0 1 1 -1M5 15H4V5a1 1 0 0 1 1 -1h9v1"),
    ZOOM("M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7 -7"),
    INFO("M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0M12 11v5M12 7.8v.4"),
    NEXT("M9 5l7 7 -7 7"),
    CHECK("M5 12.5l4.5 4.5L19 7.5"),
    BROOM("M19.5 4.5L13 11M9.5 9l5.5 5.5L12 20L4 12zM8 16l2 -2.3"),
    HISTORY("M4.5 9a8 8 0 1 1 -.5 3M4 4.5V9h4.5M12 7.5V12l3 2"),
    SAVE("M4 4h12.5L20 7.5V20H4zM8 4v5h7V4M7.5 20v-6.5h9V20"),
    MORE_BLOCKS("M12 5v14M5 12h14"),
    FEWER_BLOCKS("M5 12h14"),
    MAP("M4 4h9v16H4zM16 4h4v7h-4zM16 14h4v6h-4z"),
    MORE("M4.5 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0M17.5 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0"),
    DOWNLOAD("M12 4v11M7 10.5l5 5 5-5M5 20h14"),
    ERASE("M4 12l6-6h10v12H10zM12.5 9.5l5 5M17.5 9.5l-5 5"),
    DUPLICATE("M4 4h10v10H4zM10 14v6h10V10h-6");

    val path by lazy { PathParser().parsePathString(d).toPath() }
}

@Composable
fun Icon(g: Glyph, modifier: Modifier = Modifier, tint: Color = LocalColors.current.text, size: Dp = 24.dp) {
    Canvas(modifier.size(size)) {
        val k = this.size.width / 24f
        scale(k, k, pivot = androidx.compose.ui.geometry.Offset.Zero) {
            drawPath(g.path, tint, style = Stroke(1.7f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

@Composable
fun Txt(
    text: String,
    modifier: Modifier = Modifier,
    size: Int = 15,
    bold: Boolean = false,
    color: Color = LocalColors.current.text,
    lines: Int = Int.MAX_VALUE,
) = BasicText(
    text,
    modifier,
    TextStyle(color, size.sp, if (bold && LocalType.current.system) FontWeight.SemiBold else FontWeight.Normal, fontFamily = if (bold) LocalType.current.strong else LocalType.current.family, lineHeight = (size * 1.35f).sp, fontFeatureSettings = "tnum"),
    overflow = TextOverflow.Ellipsis,
    maxLines = lines,
)

@Composable
fun Dim(text: String, modifier: Modifier = Modifier, size: Int = 13, lines: Int = Int.MAX_VALUE) =
    Txt(text, modifier, size, color = LocalColors.current.dim, lines = lines)

@Composable
fun IconButton(g: Glyph, label: String, enabled: Boolean = true, onClick: () -> Unit) {
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }.alpha(if (enabled) 1f else 0.35f),
        Alignment.Center,
    ) { Icon(g) }
}

enum class Look { PRIMARY, PLAIN, DANGER }

@Composable
fun Button(text: String, modifier: Modifier = Modifier, look: Look = Look.PLAIN, icon: Glyph? = null, onClick: () -> Unit) {
    val c = LocalColors.current
    val fill = when (look) { Look.PRIMARY -> c.text; Look.PLAIN -> c.raised; Look.DANGER -> c.danger }
    val ink = when (look) { Look.PRIMARY -> c.panel; Look.PLAIN -> c.text; Look.DANGER -> c.inkOn(c.danger) }
    Row(
        modifier.heightIn(min = 48.dp).clip(RoundedCornerShape(12.dp)).background(fill)
            .clickable(role = Role.Button, onClick = onClick).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, tint = ink, size = 20.dp)
        Txt(text, bold = true, color = ink)
    }
}

/** One of several equal actions in a row. */
@Composable
fun RowScope.Action(text: String, icon: Glyph, onClick: () -> Unit) = Column(
    Modifier.weight(1f).heightIn(min = 60.dp).clip(RoundedCornerShape(12.dp)).background(LocalColors.current.raised)
        .clickable(role = Role.Button, onClick = onClick).padding(4.dp, 9.dp),
    Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally,
) {
    Icon(icon, size = 22.dp)
    Txt(text, size = 13, lines = 1)
}

@Composable
fun Chip(text: String, on: Boolean, onClick: () -> Unit) {
    val c = LocalColors.current
    Box(
        Modifier.heightIn(min = 40.dp).clip(CircleShape).background(if (on) c.text else c.raised)
            .selectable(on, role = Role.RadioButton, onClick = onClick).padding(horizontal = 14.dp, vertical = 9.dp),
        Alignment.Center,
    ) { Txt(text, size = 14, color = if (on) c.panel else c.text, lines = 1) }
}

@Composable
fun Card(modifier: Modifier = Modifier, onClick: (() -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) = Column(
    modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(LocalColors.current.card)
        .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier).padding(16.dp),
    content = content,
)

@Composable
fun Bar(fraction: Float, modifier: Modifier = Modifier, color: Color = LocalColors.current.text) =
    Box(modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(LocalColors.current.line)) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(fraction.coerceIn(0f, 1f)).clip(CircleShape).background(color))
    }

/** A panel that slides up from the bottom, over a scrim. */
@Composable
fun Sheet(open: Boolean, onClose: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    AnimatedVisibility(open, enter = fadeIn(tween(160)), exit = fadeOut(tween(160))) {
        Box(Modifier.fillMaxSize().background(Color(0x99000000)).pointerInput(Unit) { detectTapGestures { onClose() } }
            .semantics { contentDescription = "Close" })
    }
    Box(Modifier.fillMaxSize(), Alignment.BottomCenter) {
        AnimatedVisibility(open, enter = slideInVertically(tween(240)) { it }, exit = slideOutVertically(tween(180)) { it }) {
            Column(
                Modifier.statusBarsPadding().padding(top = 24.dp).widthIn(max = 560.dp).fillMaxWidth()
                    .clip(RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)).background(LocalColors.current.panel)
                    .pointerInput(Unit) { detectTapGestures { } }
                    .verticalScroll(rememberScrollState())
                    .padding(20.dp).navigationBarsPadding().imePadding(),
                Arrangement.spacedBy(12.dp),
                content = content,
            )
        }
    }
}
