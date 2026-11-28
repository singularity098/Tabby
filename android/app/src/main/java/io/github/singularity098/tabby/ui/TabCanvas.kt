package io.github.singularity098.tabby.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.singularity098.tabby.core.RowDraw

/** The colours the tab is drawn in: the theme's, or ink on paper (pages). */
private class Ink(
    val ink: Color,
    val dim: Color,
    val faint: Color,
    val staff: Color,
    val noteBg: Color,
    /** The page (pages only). */
    val paper: Color = Color.White,
)

/**
 * The tab: rows of bars down a scrolling sheet, or down pages with the
 * song's title (fitted to the width), drawn from the engine's layout (the
 * same as the desktop's), with standard notation above the tab when it is
 * shown. The cursor sits on its beat and string, the playhead shows while
 * playing. A tap puts the cursor there; a long press selects bars up to
 * the one pressed. Picking notes, a tap picks a note out (or lets it go)
 * and a drag draws a box round notes to pick them.
 */
@Composable
fun TabCanvas(model: Model, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val measurer = rememberTextMeasurer()
    val scroll = rememberScrollState()
    val hscroll = rememberScrollState()
    val density = LocalDensity.current
    BoxWithConstraints(modifier) {
        val widthDp = maxWidth.value
        LaunchedEffect(widthDp) { model.setWidth(widthDp) }
        val tab = model.tab
        val panel = model.panel
        val frame = model.frame
        val heightDp = (tab?.height ?: 0f) + 24f
        // A bar with many notes can't be squeezed to the width: the sheet is
        // as wide as its widest row, and scrolls sideways.
        val reach = tab?.rows?.maxOfOrNull { r -> r.bars.maxOfOrNull { it.x + it.w } ?: 0f } ?: 0f
        val paper = tab?.pages?.isNotEmpty() == true
        val pageW = tab?.pages?.firstOrNull()?.w ?: 0f
        // Where the page (or sheet) starts across.
        val offsetDp = if (paper) maxOf(8f, (widthDp - pageW) / 2f) else 0f
        val k = tab?.scale ?: 1f
        val contentDp = maxOf(widthDp, if (paper) offsetDp + reach + 8f else reach + 12f)
        val sp = tab?.sp ?: 8f
        val showTab = panel.notation != 2
        val fs = density.fontScale
        val ink = if (paper && panel.darkPages) {
            // Dark pages (the default); printing is always on white.
            val page = Color(0xFF212127)
            Ink(Color(0xFFE4E4EA), Color(0xFFB4B4BC), Color(0xFF7C7C86), Color(0xFF5C5C66), page, page)
        } else if (paper) {
            Ink(Color(0xFF1B1B1F), Color(0xFF4A4A52), Color(0xFF8A8A92), Color(0xFF9C9CA4), Color.White)
        } else {
            Ink(look.text, look.textDim, Color(0xFF5C5C64), Color(0x29FFFFFF), TabbyBackground)
        }
        // Scrolls sideways so that [x, x + w) (dp, along the sheet) shows.
        suspend fun keepInView(x: Float, w: Float) {
            if (contentDp <= widthDp + 0.5f) return
            val left = with(density) { (offsetDp + x - 24f).dp.toPx() }.toInt()
            val right = with(density) { (offsetDp + x + w + 24f).dp.toPx() }.toInt()
            val view = with(density) { widthDp.dp.toPx() }.toInt()
            if (left < hscroll.value) {
                hscroll.animateScrollTo(left.coerceIn(0, hscroll.maxValue))
            } else if (right > hscroll.value + view) {
                hscroll.animateScrollTo((right - view).coerceIn(0, hscroll.maxValue))
            }
        }
        // A new row of the cursor that isn't wholly in view comes to the top
        // (the first row: the top of the sheet, title and all).
        LaunchedEffect(model.reveal) {
            val t = model.tab ?: return@LaunchedEffect
            val ri = panel.cursorRow
            val row = t.rows.getOrNull(ri) ?: return@LaunchedEffect
            val top = with(density) { row.y.dp.toPx() }.toInt()
            val bottom = with(density) { (row.y + row.height).dp.toPx() }.toInt()
            val view = with(density) { maxHeight.toPx() }.toInt()
            if (top < scroll.value || bottom > scroll.value + view) {
                val to = if (ri == 0) 0 else top - with(density) { 6.dp.toPx() }.toInt()
                scroll.animateScrollTo(to.coerceIn(0, scroll.maxValue))
            }
            keepInView(panel.cursorX, panel.cursorW)
        }
        // Playing, the playhead is kept in view too.
        LaunchedEffect(frame.playX, frame.playRow, frame.state) {
            if (frame.state.toInt() != 0 && panel.follow && frame.playRow >= 0) keepInView(frame.playX, 2f)
        }
        // The box being dragged round notes (dp, from the sheet's top-left).
        var box by remember { mutableStateOf<Pair<Offset, Offset>?>(null) }
        val noteStyle = TextStyle(fontSize = (13f * k / fs).sp, fontWeight = FontWeight.Normal, color = ink.ink)
        val small = TextStyle(fontSize = (10f * k / fs).sp, fontWeight = FontWeight.Normal, color = ink.dim)
        Canvas(
            Modifier
                .fillMaxSize()
                .verticalScroll(scroll)
                .horizontalScroll(hscroll)
                .size(contentDp.dp, heightDp.dp)
                .pointerInput(offsetDp) {
                    val d = density.density
                    detectTapGestures(
                        onTap = { o -> model.tap(o.x / d - offsetDp, o.y / d, false) },
                        onLongPress = { o -> model.tap(o.x / d - offsetDp, o.y / d, true) },
                        onDoubleTap = { o ->
                            model.tap(o.x / d - offsetDp, o.y / d, false)
                            model.act("seek-cursor")
                        },
                    )
                }
                .pointerInput(model.picking, offsetDp) {
                    if (!model.picking) return@pointerInput
                    val d = density.density
                    var start = Offset.Zero
                    detectDragGestures(
                        onDragStart = { o ->
                            start = Offset(o.x / d - offsetDp, o.y / d)
                            box = start to start
                        },
                        onDrag = { change, _ ->
                            change.consume()
                            box = start to Offset(change.position.x / d - offsetDp, change.position.y / d)
                        },
                        onDragEnd = {
                            box?.let { (a, b) -> model.dragSelect(a.x, a.y, b.x, b.y) }
                            box = null
                        },
                        onDragCancel = { box = null },
                    )
                },
        ) {
            val d = density.density
            val ox = offsetDp * d
            // The pages, and their title block and numbers.
            tab?.pages?.forEach { p ->
                drawRect(ink.paper, Offset(ox, p.y * d), Size(p.w * d, p.h * d))
            }
            tab?.texts?.forEach { t ->
                val style = TextStyle(
                    fontSize = (t.size / fs).sp,
                    fontWeight = if (t.bold) FontWeight.Normal else FontWeight.Light,
                    color = ink.ink,
                )
                val m = measurer.measure(t.text, style)
                val w = m.size.width.toFloat()
                val x = ox + t.x * d - when (t.align.toInt()) {
                    1 -> w / 2
                    2 -> w
                    else -> 0f
                }
                drawText(m, topLeft = Offset(x, t.y * d))
            }
            translate(left = ox) {
                tab?.rows?.forEachIndexed { ri, row ->
                    val oy = row.y * d
                    drawRow(row, oy, d, look, ink, sp, k, showTab, ri == panel.cursorRow, panel, frame.playRow == ri, frame.playX)
                    for (l in row.labels) {
                        val style = when (l.kind.toInt()) {
                            0 -> noteStyle
                            1 -> noteStyle.copy(color = ink.dim)
                            2 -> noteStyle.copy(color = look.paintC)
                            4, 11, 12 -> small.copy(color = ink.faint)
                            5 -> small.copy(color = Color(0xFFE5484D))
                            6 -> TextStyle(fontSize = (15f * k / fs).sp, color = ink.ink)
                            8 -> small.copy(color = Color.Black)
                            13 -> TextStyle(fontSize = (sp * 2.3f / fs).sp, color = ink.ink)
                            else -> small.copy(fontSize = (11f * k / fs).sp)
                        }
                        val m = measurer.measure(l.text, style)
                        val w = m.size.width.toFloat()
                        val h = m.size.height.toFloat()
                        when (l.kind.toInt()) {
                            0, 1, 2 -> {
                                val x = l.x * d - w / 2
                                val y = oy + l.y * d - h / 2
                                drawRoundRect(ink.noteBg, Offset(x - 2 * d, y), Size(w + 4 * d, h), CornerRadius(3 * d))
                                drawText(m, topLeft = Offset(x, y))
                            }
                            13 -> drawText(m, topLeft = Offset(l.x * d - w / 2, oy + l.y * d - h / 2))
                            8 -> {
                                val x = l.x * d
                                val y = oy + l.y * d
                                drawRoundRect(look.paint(Offset(x, y), Offset(x + w + 10 * d, y + h)), Offset(x, y), Size(w + 10 * d, h), CornerRadius(4 * d))
                                drawText(m, topLeft = Offset(x + 5 * d, y))
                            }
                            else -> {
                                val x = l.x * d
                                val y = oy + l.y * d
                                drawText(m, topLeft = Offset(x, y))
                                if (l.until > 0f && l.until * d > x + w + 4 * d) {
                                    drawLine(ink.faint, Offset(x + w + 3 * d, y + h / 2), Offset(l.until * d, y + h / 2), d)
                                }
                            }
                        }
                    }
                }
                // The notes picked out.
                tab?.picks?.forEach { pk ->
                    val row = tab.rows.getOrNull(pk.row) ?: return@forEach
                    val c = Offset(pk.x * d, (row.y + pk.y) * d)
                    val sz = Size(22 * d * k, 18 * d * k)
                    val tl = Offset(c.x - sz.width / 2, c.y - sz.height / 2)
                    drawRoundRect(look.paintA.copy(alpha = 0.35f), tl, sz, CornerRadius(4 * d))
                    drawRoundRect(look.paintA, tl, sz, CornerRadius(4 * d), style = Stroke(1.2f * d))
                }
                box?.let { (a, b) ->
                    val tl = Offset(minOf(a.x, b.x) * d, minOf(a.y, b.y) * d)
                    val sz = Size(kotlin.math.abs(b.x - a.x) * d, kotlin.math.abs(b.y - a.y) * d)
                    drawRect(look.paintA.copy(alpha = 0.15f), tl, sz)
                    drawRect(look.paintA.copy(alpha = 0.7f), tl, sz, style = Stroke(d))
                }
            }
        }
    }
}

private fun DrawScope.drawRow(
    row: RowDraw,
    oy: Float,
    d: Float,
    look: Look,
    ink: Ink,
    sp: Float,
    k: Float,
    showTab: Boolean,
    cursorHere: Boolean,
    panel: io.github.singularity098.tabby.core.Panel,
    playHere: Boolean,
    playX: Float,
) {
    val top = oy + row.staffTop * d
    val bottom = oy + row.staffBottom * d
    for (b in row.bars) {
        if (b.selected || b.overfull) {
            drawRoundRect(
                if (b.selected) look.paintB.copy(alpha = 0.18f) else Color(0xFFE5484D).copy(alpha = 0.12f),
                Offset(b.x * d, top - 8 * d * k),
                Size(b.w * d, bottom - top + 16 * d * k),
                CornerRadius(4 * d),
            )
        }
    }
    if (cursorHere) {
        drawRoundRect(
            look.paintA.copy(alpha = 0.14f),
            Offset(panel.cursorX * d, top - 10 * d * k),
            Size(panel.cursorW * d, bottom - top + 20 * d * k),
            CornerRadius(4 * d),
        )
    }
    for (s in row.segs) {
        val (color, width) = when (s.layer.toInt()) {
            0 -> ink.staff to 1f
            1 -> ink.dim to 3f * k
            2 -> look.paintB to 1.3f * k
            3 -> ink.dim to 1.2f * k
            4 -> ink.ink to maxOf(1f, 1.1f * k)
            5 -> ink.ink to sp * 0.42f
            6 -> ink.ink to 1.6f * k
            else -> ink.ink to 2f * k
        }
        if (s.curved) {
            val p = Path().apply {
                moveTo(s.x0 * d, oy + s.y0 * d)
                if (s.cubic) {
                    cubicTo(s.cx * d, oy + s.cy * d, s.cx2 * d, oy + s.cy2 * d, s.x1 * d, oy + s.y1 * d)
                } else {
                    quadraticTo(s.cx * d, oy + s.cy * d, s.x1 * d, oy + s.y1 * d)
                }
            }
            drawPath(p, color, style = Stroke(width * d))
        } else {
            drawLine(color, Offset(s.x0 * d, oy + s.y0 * d), Offset(s.x1 * d, oy + s.y1 * d), width * d)
        }
    }
    for (dot in row.dots) {
        if (dot.hollow || dot.ry != dot.r) {
            // A note head.
            drawOval(
                ink.ink,
                Offset((dot.x - dot.r) * d, oy + (dot.y - dot.ry) * d),
                Size(2 * dot.r * d, 2 * dot.ry * d),
                style = if (dot.hollow) Stroke(maxOf(1f, 1.3f * k) * d) else Fill,
            )
        } else {
            drawCircle(ink.dim, dot.r * d, Offset(dot.x * d, oy + dot.y * d))
        }
    }
    if (cursorHere && showTab) {
        val cx = panel.cursorMid * d
        val cy = oy + panel.cursorY * d
        drawRoundRect(
            look.paintA,
            Offset(cx - 12 * d * k, cy - 9 * d * k),
            Size(24 * d * k, 18 * d * k),
            CornerRadius(5 * d),
            style = Stroke(1.5f * d),
        )
    }
    if (playHere) {
        drawRect(look.paintB, Offset(playX * d, top - 14 * d * k), Size(2 * d, bottom - top + 28 * d * k))
    }
}
