package io.github.singularity098.tabby.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.singularity098.tabby.core.RowDraw

/**
 * The tab: rows of bars down a scrolling page, drawn from the engine's
 * layout (the same as the desktop's), the cursor on its beat and string,
 * the playhead while playing. A tap puts the cursor there; a long press
 * selects bars up to the one pressed.
 */
@Composable
fun TabCanvas(model: Model, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val measurer = rememberTextMeasurer()
    val scroll = rememberScrollState()
    val density = LocalDensity.current
    BoxWithConstraints(modifier) {
        val widthDp = maxWidth.value
        LaunchedEffect(widthDp) { model.setWidth(widthDp) }
        val tab = model.tab
        val panel = model.panel
        val frame = model.frame
        val heightDp = (tab?.height ?: 0f) + 24f
        // Brings the cursor's row into view.
        LaunchedEffect(model.reveal) {
            val t = model.tab ?: return@LaunchedEffect
            val row = t.rows.getOrNull(panel.cursorRow) ?: return@LaunchedEffect
            val top = with(density) { row.y.dp.toPx() }.toInt()
            val bottom = with(density) { (row.y + row.height).dp.toPx() }.toInt()
            val view = with(density) { maxHeight.toPx() }.toInt()
            if (top < scroll.value) scroll.animateScrollTo(top)
            else if (bottom > scroll.value + view) scroll.animateScrollTo(bottom - view)
        }
        val noteStyle = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Normal, color = look.text)
        val small = TextStyle(fontSize = 10.sp, fontWeight = FontWeight.Normal, color = look.textDim)
        Canvas(
            Modifier
                .fillMaxWidth()
                .verticalScroll(scroll)
                .height(heightDp.dp)
                .pointerInput(Unit) {
                    detectTapGestures(
                        onTap = { o -> model.tap(o.x / density.density, o.y / density.density, false) },
                        onLongPress = { o -> model.tap(o.x / density.density, o.y / density.density, true) },
                        onDoubleTap = { o ->
                            model.tap(o.x / density.density, o.y / density.density, false)
                            model.act("seek-cursor")
                        },
                    )
                },
        ) {
            val d = density.density
            tab?.rows?.forEachIndexed { ri, row ->
                val oy = row.y * d
                drawRow(row, oy, d, look, ri == panel.cursorRow, panel, frame.playRow == ri, frame.playX)
                for (l in row.labels) {
                    val style = when (l.kind.toInt()) {
                        0 -> noteStyle
                        1 -> noteStyle.copy(color = look.textDim)
                        2 -> noteStyle.copy(color = look.paintC)
                        4, 11, 12 -> small.copy(color = Color(0xFF5C5C64))
                        5 -> small.copy(color = Color(0xFFE5484D))
                        6 -> TextStyle(fontSize = 15.sp, color = look.text)
                        8 -> small.copy(color = Color.Black)
                        else -> small.copy(fontSize = 11.sp)
                    }
                    val m = measurer.measure(l.text, style)
                    val w = m.size.width.toFloat()
                    val h = m.size.height.toFloat()
                    when (l.kind.toInt()) {
                        0, 1, 2 -> {
                            val x = l.x * d - w / 2
                            val y = oy + l.y * d - h / 2
                            drawRoundRect(TabbyBackground, Offset(x - 2 * d, y), Size(w + 4 * d, h), CornerRadius(3 * d))
                            drawText(m, topLeft = Offset(x, y))
                        }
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
                                drawLine(Color(0xFF5C5C64), Offset(x + w + 3 * d, y + h / 2), Offset(l.until * d, y + h / 2), d)
                            }
                        }
                    }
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
                Offset(b.x * d, top - 8 * d),
                Size(b.w * d, bottom - top + 16 * d),
                CornerRadius(4 * d),
            )
        }
    }
    if (cursorHere) {
        drawRoundRect(
            look.paintA.copy(alpha = 0.12f),
            Offset(panel.cursorX * d, top - 10 * d),
            Size(panel.cursorW * d, bottom - top + 20 * d),
            CornerRadius(4 * d),
        )
    }
    val staff = Color(0x29FFFFFF)
    for (s in row.segs) {
        val (color, width) = when (s.layer.toInt()) {
            0 -> staff to 1f
            1 -> look.textDim to 3f
            2 -> look.paintB to 1.3f
            else -> look.textDim to 1.2f
        }
        if (s.curved) {
            val p = Path().apply {
                moveTo(s.x0 * d, oy + s.y0 * d)
                quadraticTo(s.cx * d, oy + s.cy * d, s.x1 * d, oy + s.y1 * d)
            }
            drawPath(p, color, style = Stroke(width * d))
        } else {
            drawLine(color, Offset(s.x0 * d, oy + s.y0 * d), Offset(s.x1 * d, oy + s.y1 * d), width * d)
        }
    }
    for (dot in row.dots) drawCircle(look.textDim, dot.r * d, Offset(dot.x * d, oy + dot.y * d))
    if (cursorHere) {
        val cx = (panel.cursorX + panel.cursorW / 2) * d
        val cy = oy + panel.cursorY * d
        drawRoundRect(
            look.paintA,
            Offset(cx - 12 * d, cy - 9 * d),
            Size(24 * d, 18 * d),
            CornerRadius(5 * d),
            style = Stroke(1.5f * d),
        )
    }
    if (playHere) {
        drawRect(look.paintB, Offset(playX * d, top - 14 * d), Size(2 * d, bottom - top + 28 * d))
    }
}
