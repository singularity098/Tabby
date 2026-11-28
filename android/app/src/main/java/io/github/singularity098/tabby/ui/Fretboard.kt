package io.github.singularity098.tabby.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.singularity098.tabby.core.FretBoard

/**
 * The fretboard (as Chippy shows one): a guitar's neck, the strings across
 * it (the highest on top, as in the tab), with the notes of the bar playing
 * on it: those sounding now lit, the rest dimmed, each with its name.
 */
@Composable
fun FretboardView(f: FretBoard, modifier: Modifier = Modifier) {
    val measurer = rememberTextMeasurer()
    val look = LocalLook.current
    val lineColor = BorderStrong
    val faint = TextFaint
    val neckColor = Color(0xFF212129)
    val dimDot = Color(0xFF3A3A42)
    val n = f.strings.size.coerceAtLeast(1)
    val frets = f.frets.toInt().coerceAtLeast(1)
    val gap = 20.dp
    Canvas(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(Surface)
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(horizontal = 8.dp, vertical = 4.dp)
            .height(gap * (n - 1) + 34.dp),
    ) {
        val g = gap.toPx()
        val names = 22.dp.toPx()
        val open = 24.dp.toPx()
        val left = names + open
        val fw = (size.width - left - 4.dp.toPx()) / frets
        val top = 10.dp.toPx()
        val h = (n - 1) * g
        val small = TextStyle(fontSize = 11.sp, color = faint)
        val tiny = TextStyle(fontSize = 9.sp, color = faint)
        drawRoundRect(
            neckColor,
            topLeft = Offset(left, top - 6.dp.toPx()),
            size = Size(fw * frets, h + 12.dp.toPx()),
            cornerRadius = CornerRadius(4.dp.toPx()),
        )
        val inlay = 3.5.dp.toPx()
        for (fr in listOf(3, 5, 7, 9, 15, 17, 19, 21)) {
            if (fr <= frets) drawCircle(lineColor, inlay, Offset(left + (fr - 0.5f) * fw, top + h / 2))
        }
        for (fr in listOf(12, 24)) {
            if (fr <= frets) {
                drawCircle(lineColor, inlay, Offset(left + (fr - 0.5f) * fw, top + h / 2 - g))
                drawCircle(lineColor, inlay, Offset(left + (fr - 0.5f) * fw, top + h / 2 + g))
            }
        }
        drawLine(look.textDim, Offset(left, top - 6.dp.toPx()), Offset(left, top + h + 6.dp.toPx()), 4.dp.toPx())
        for (fr in 1..frets) {
            val x = left + fr * fw
            drawLine(lineColor, Offset(x, top - 6.dp.toPx()), Offset(x, top + h + 6.dp.toPx()), 2.dp.toPx())
            val m = measurer.measure(fr.toString(), tiny)
            drawText(m, topLeft = Offset(x - fw / 2 - m.size.width / 2f, top + h + 8.dp.toPx()))
        }
        f.strings.forEachIndexed { i, name ->
            val y = top + (n - 1 - i) * g
            drawLine(faint, Offset(names + 4.dp.toPx(), y), Offset(left + fw * frets, y), if (i < 2) 2f else 1.2f)
            val m = measurer.measure(name, small)
            drawText(m, topLeft = Offset((names - m.size.width) / 2f, y - m.size.height / 2f))
        }
        val r = minOf(10.dp.toPx(), g / 2 - 0.5f, fw / 2 - 1.5f)
        for (d in f.dots) {
            val fret = d.fret.toInt()
            val cx = if (fret == 0) names + open / 2 else left + (fret - 0.5f) * fw
            val cy = top + (n - 1 - d.string.toInt()) * g
            if (d.now) {
                drawCircle(look.accent, r, Offset(cx, cy))
            } else {
                drawCircle(dimDot, r, Offset(cx, cy))
                drawCircle(lineColor, r, Offset(cx, cy), style = Stroke(1.dp.toPx()))
            }
            val style = TextStyle(
                fontSize = (r * (if (d.name.length > 1) 0.95f else 1.15f)).toSp(),
                color = if (d.now) Color.Black else look.textDim,
                fontWeight = FontWeight.Medium,
            )
            val m = measurer.measure(d.name, style)
            drawText(m, topLeft = Offset(cx - m.size.width / 2f, cy - m.size.height / 2f))
        }
    }
}
