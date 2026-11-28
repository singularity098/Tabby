package io.github.singularity098.tabby.ui

import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.DecayAnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.rememberSplineBasedDecay
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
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
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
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
 * Where the sheet is scrolled to (px), in both directions at once: a drag
 * pans it freely (not locked to across or down) and a fling glides on.
 */
private class Pan(private val scope: CoroutineScope) {
    var x by mutableFloatStateOf(0f)
    var y by mutableFloatStateOf(0f)
    var maxX = 0f
    var maxY = 0f
    /** A finger is on it: following the playing waits. */
    var held = false
    private var job: Job? = null

    fun by(dx: Float, dy: Float) {
        x = (x + dx).coerceIn(0f, maxX)
        y = (y + dy).coerceIn(0f, maxY)
    }

    fun clamp() = by(0f, 0f)

    fun stop() {
        job?.cancel()
        job = null
    }

    fun fling(vx: Float, vy: Float, decay: DecayAnimationSpec<Float>) {
        stop()
        job = scope.launch {
            launch {
                AnimationState(x, vx).animateDecay(decay) {
                    x = value.coerceIn(0f, maxX)
                    if (x != value) cancelAnimation()
                }
            }
            launch {
                AnimationState(y, vy).animateDecay(decay) {
                    y = value.coerceIn(0f, maxY)
                    if (y != value) cancelAnimation()
                }
            }
        }
    }

    /** Glides to (`toX`, `toY`); null leaves that direction be. */
    fun glide(toX: Float?, toY: Float?) {
        stop()
        job = scope.launch {
            if (toX != null) launch { animate(x, toX.coerceIn(0f, maxX)) { v, _ -> x = v } }
            if (toY != null) launch { animate(y, toY.coerceIn(0f, maxY)) { v, _ -> y = v } }
        }
    }
}

/**
 * The tab: rows of bars down a sheet, or down pages with the song's title
 * (fitted to the width), drawn from the engine's layout (the same as the
 * desktop's), with standard notation above the tab when it is shown. The
 * sheet pans freely in every direction. The cursor sits on its beat and
 * string, the playhead shows while playing. A tap puts the cursor there;
 * a long press selects bars up to the one pressed. Picking notes, a tap
 * picks a note out (or lets it go) and a drag draws a box round notes to
 * pick them.
 *
 * Only the rows in view are drawn, the words are measured once, and the
 * playhead is a layer of its own, so playing and panning stay smooth.
 */
@Composable
fun TabCanvas(model: Model, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val pan = remember { Pan(scope) }
    val decay = rememberSplineBasedDecay<Float>()
    BoxWithConstraints(modifier.clipToBounds()) {
        val widthDp = maxWidth.value
        LaunchedEffect(widthDp) { model.setWidth(widthDp) }
        val tab = model.tab
        val panel = model.panel
        val heightDp = (tab?.height ?: 0f) + 24f
        // A bar too long for a row is wrapped onto the next; should a row
        // still reach past the width, the sheet is as wide as its widest
        // row, and pans sideways.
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
        val d = density.density
        val viewW = constraints.maxWidth.toFloat()
        val viewH = constraints.maxHeight.toFloat()
        pan.maxX = maxOf(0f, contentDp * d - viewW)
        pan.maxY = maxOf(0f, heightDp * d - viewH)
        SideEffect { pan.clamp() }
        val darkPages = paper && panel.darkPages
        val ink = remember(paper, darkPages, look) {
            if (darkPages) {
                // Dark pages (the default); printing is always on white.
                val page = Color(0xFF212127)
                Ink(Color(0xFFE4E4EA), Color(0xFFB4B4BC), Color(0xFF7C7C86), Color(0xFF5C5C66), page, page)
            } else if (paper) {
                Ink(Color(0xFF1B1B1F), Color(0xFF4A4A52), Color(0xFF8A8A92), Color(0xFF9C9CA4), Color.White)
            } else {
                Ink(look.text, look.textDim, Color(0xFF5C5C64), Color(0x29FFFFFF), TabbyBackground)
            }
        }
        // Words measured once (fret numbers repeat a great deal), kept
        // while the look and the size stay the same.
        val measured = remember(ink, k, fs, sp, look) { HashMap<String, TextLayoutResult>() }
        val noteStyle = TextStyle(fontSize = (13f * k / fs).sp, fontWeight = FontWeight.Normal, color = ink.ink)
        val small = TextStyle(fontSize = (10f * k / fs).sp, fontWeight = FontWeight.Normal, color = ink.dim)
        fun label(kind: Int, text: String): TextLayoutResult {
            val key = "$kind\u0000$text"
            measured[key]?.let { return it }
            val style = when (kind) {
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
            if (measured.size > 4000) measured.clear()
            return measurer.measure(text, style).also { measured[key] = it }
        }
        fun pageText(size: Float, bold: Boolean, text: String): TextLayoutResult {
            val key = "t$size$bold\u0000$text"
            measured[key]?.let { return it }
            val style = TextStyle(fontSize = (size / fs).sp, fontWeight = if (bold) FontWeight.Normal else FontWeight.Light, color = ink.ink)
            return measurer.measure(text, style).also { measured[key] = it }
        }
        // Pans across so that [x, x + w) (dp, along the sheet) shows.
        fun acrossFor(x: Float, w: Float): Float? {
            if (pan.maxX <= 0.5f) return null
            val left = (offsetDp + x - 24f) * d
            val right = (offsetDp + x + w + 24f) * d
            return if (left < pan.x) left else if (right > pan.x + viewW) right - viewW else null
        }
        // A new row of the cursor that isn't wholly in view comes to the top
        // (the first row: the top of the sheet, title and all).
        LaunchedEffect(model.reveal) {
            val t = model.tab ?: return@LaunchedEffect
            val ri = panel.cursorRow
            val row = t.rows.getOrNull(ri) ?: return@LaunchedEffect
            val top = row.y * d
            val bottom = (row.y + row.height) * d
            val down = if (top < pan.y || bottom > pan.y + viewH) (if (ri == 0) 0f else top - 6 * d) else null
            val across = acrossFor(panel.cursorX, panel.cursorW)
            if (down != null || across != null) pan.glide(across, down)
        }
        // Playing, the playhead is kept in view too (asked for apart, so
        // the playing doesn't recompose the sheet).
        val follow by rememberUpdatedState(panel.follow)
        val across by rememberUpdatedState<(Float) -> Float?>({ acrossFor(it, 2f) })
        LaunchedEffect(Unit) {
            snapshotFlow { Triple(model.frame.playX, model.frame.playRow, model.frame.state) }.collect { (x, row, state) ->
                if (state.toInt() != 0 && follow && row >= 0 && !pan.held) across(x)?.let { pan.glide(it, null) }
            }
        }
        // The box being dragged round notes (dp, from the sheet's top-left).
        var box by remember { mutableStateOf<Pair<Offset, Offset>?>(null) }
        // Where a touch is on the sheet (dp, from the page's left).
        fun sheet(o: Offset) = Offset((o.x + pan.x) / d - offsetDp, (o.y + pan.y) / d)
        Canvas(
            Modifier
                .fillMaxSize()
                .pointerInput(offsetDp) {
                    // A tap acts the moment the finger lifts. (Listening for
                    // double taps the usual way holds every tap back until
                    // no second one can follow, a third of a second.) A
                    // second tap soon after, nearby, is a double tap: it
                    // seeks there as well.
                    var lastUp = 0L
                    var lastAt = Offset.Zero
                    val slop = 48.dp.toPx()
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        pan.stop()
                        var held = true
                        val up = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                            waitForUpOrCancellation().also { held = false }
                        }
                        if (held) {
                            // A long press: selects, and the rest of the touch is spent.
                            sheet(down.position).let { model.tap(it.x, it.y, true) }
                            lastUp = 0L
                            do {
                                val e = awaitPointerEvent()
                                e.changes.forEach { it.consume() }
                            } while (e.changes.any { it.pressed })
                        } else if (up != null) {
                            up.consume()
                            sheet(up.position).let { model.tap(it.x, it.y, false) }
                            val double = up.uptimeMillis - lastUp <= viewConfiguration.doubleTapTimeoutMillis &&
                                (up.position - lastAt).getDistance() <= slop
                            if (double) {
                                model.act("seek-cursor")
                                lastUp = 0L
                            } else {
                                lastUp = up.uptimeMillis
                                lastAt = up.position
                            }
                        }
                    }
                }
                .pointerInput(model.picking, offsetDp) {
                    if (model.picking) {
                        var start = Offset.Zero
                        detectDragGestures(
                            onDragStart = { o ->
                                start = sheet(o)
                                box = start to start
                            },
                            onDrag = { change, _ ->
                                change.consume()
                                box = start to sheet(change.position)
                            },
                            onDragEnd = {
                                box?.let { (a, b) -> model.dragSelect(a.x, a.y, b.x, b.y) }
                                box = null
                            },
                            onDragCancel = { box = null },
                        )
                    } else {
                        val tracker = VelocityTracker()
                        detectDragGestures(
                            onDragStart = {
                                pan.stop()
                                pan.held = true
                                tracker.resetTracking()
                            },
                            onDrag = { change, amount ->
                                change.consume()
                                tracker.addPosition(change.uptimeMillis, change.position)
                                pan.by(-amount.x, -amount.y)
                            },
                            onDragEnd = {
                                pan.held = false
                                val v = tracker.calculateVelocity()
                                pan.fling(-v.x, -v.y, decay)
                            },
                            onDragCancel = { pan.held = false },
                        )
                    }
                },
        ) {
            val sx = pan.x
            val sy = pan.y
            val ox = offsetDp * d
            // Only what's in view is drawn (rows reach a little past their
            // box: the notation's stems and marks).
            val margin = 40 * d
            fun inView(top: Float, bottom: Float) = bottom >= sy - margin && top <= sy + size.height + margin
            translate(-sx, -sy) {
                // The pages, and their title block and numbers.
                tab?.pages?.forEach { p ->
                    if (inView(p.y * d, (p.y + p.h) * d)) drawRect(ink.paper, Offset(ox, p.y * d), Size(p.w * d, p.h * d))
                }
                tab?.texts?.forEach { t ->
                    if (!inView(t.y * d, t.y * d + t.size * 2 * d)) return@forEach
                    val m = pageText(t.size, t.bold, t.text)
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
                        if (!inView(oy, oy + row.height * d)) return@forEachIndexed
                        drawRow(row, oy, d, look, ink, sp, k, showTab, ri == panel.cursorRow, panel)
                        for (l in row.labels) {
                            val kind = l.kind.toInt()
                            val m = label(kind, l.text)
                            val w = m.size.width.toFloat()
                            val h = m.size.height.toFloat()
                            when (kind) {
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
        // The playhead, over the sheet: the playing redraws only this.
        Canvas(Modifier.fillMaxSize()) {
            val f = model.frame
            val row = tab?.rows?.getOrNull(f.playRow) ?: return@Canvas
            val oy = row.y * d
            val top = oy + row.staffTop * d
            val bottom = oy + row.staffBottom * d
            translate(offsetDp * d - pan.x, -pan.y) {
                drawRect(look.paintB, Offset(f.playX * d, top - 14 * d * k), Size(2 * d, bottom - top + 28 * d * k))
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
}
