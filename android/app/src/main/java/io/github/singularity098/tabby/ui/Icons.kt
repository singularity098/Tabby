package io.github.singularity098.tabby.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * The desktop's icons (crates/tabby/ui/icons.slint): SVG path data on a
 * 24 × 24 grid, a stroked `line` and a filled `solid` (even-odd; faintly
 * if it starts with `~`).
 */
object Icons {
    const val speedLine = "M 3.5 16 A 8.5 8.5 0 0 1 20.5 16 M 12 16 L 16.5 10 M 12 7.5 L 12 9 M 6 10 L 7 11 M 18 10 L 17 11"
    const val followLine = "M 3 8 L 8 8 M 3 12.5 L 8 12.5 M 3 17 L 8 17 M 16 8 L 21 8 M 16 12.5 L 21 12.5 M 16 17 L 21 17 M 12 8 L 12 20.5"
    const val followSolid = "M 8.5 3 L 15.5 3 L 12 8 Z"
    const val moonLine = "M 19.5 14.6 A 8 8 0 1 1 9.4 4.5 A 6.4 6.4 0 0 0 19.5 14.6 Z"
    const val stopSolid = "M 7 6 L 17 6 A 1 1 0 0 1 18 7 L 18 17 A 1 1 0 0 1 17 18 L 7 18 A 1 1 0 0 1 6 17 L 6 7 A 1 1 0 0 1 7 6 Z"
    const val prevSolid = "M 5.5 5 L 8 5 L 8 19 L 5.5 19 Z M 18.5 5.6 L 18.5 18.4 A 0.9 0.9 0 0 1 17.1 19.1 L 9.4 12.7 A 0.9 0.9 0 0 1 9.4 11.3 L 17.1 4.9 A 0.9 0.9 0 0 1 18.5 5.6 Z"
    const val nextSolid = "M 16 5 L 18.5 5 L 18.5 19 L 16 19 Z M 5.5 5.6 L 5.5 18.4 A 0.9 0.9 0 0 0 6.9 19.1 L 14.6 12.7 A 0.9 0.9 0 0 0 14.6 11.3 L 6.9 4.9 A 0.9 0.9 0 0 0 5.5 5.6 Z"
    const val playSolid = "M 8.2 4.6 A 1.2 1.2 0 0 1 10 3.6 L 19.4 10.9 A 1.4 1.4 0 0 1 19.4 13.1 L 10 20.4 A 1.2 1.2 0 0 1 8.2 19.4 Z"
    const val pauseSolid = "M 6.5 5 L 10 5 L 10 19 L 6.5 19 Z M 14 5 L 17.5 5 L 17.5 19 L 14 19 Z"
    const val loopLine = "M 4 12 A 5.5 5.5 0 0 1 9.5 6.5 L 18.5 6.5 M 15.8 3.8 L 18.5 6.5 L 15.8 9.2 M 20 12 A 5.5 5.5 0 0 1 14.5 17.5 L 5.5 17.5 M 8.2 20.2 L 5.5 17.5 L 8.2 14.8"
    const val metronomeLine = "M 9.5 3.5 L 14.5 3.5 L 19 20.5 L 5 20.5 Z M 7 15.5 L 17 15.5 M 12 15.5 L 17.5 6"
    const val countLine = "M 4 19 L 4 15 M 9.3 19 L 9.3 11 M 14.6 19 L 14.6 7 M 20 19 L 20 3"
    const val homeLine = "M 3.5 11 L 12 3.8 L 20.5 11 M 6 9 L 6 20 L 18 20 L 18 9 M 10 20 L 10 14.5 L 14 14.5 L 14 20"
    const val archiveLine = "M 6 3.5 L 18 3.5 A 2 2 0 0 1 20 5.5 L 20 18.5 A 2 2 0 0 1 18 20.5 L 6 20.5 A 2 2 0 0 1 4 18.5 L 4 5.5 A 2 2 0 0 1 6 3.5 Z M 12 3.5 L 12 5.3 M 10.6 6.6 L 13.4 6.6 M 12 7.9 L 12 9.4 M 10.6 10.7 L 13.4 10.7 M 10.6 13 L 13.4 13 L 13.4 16.4 L 10.6 16.4 Z"
    // The file browser's button (Viddy's): a side panel, shaded, the arrow
    // the way it goes: to open it, and to close it.
    const val panelLine = "M 5 4 L 19 4 A 2 2 0 0 1 21 6 L 21 18 A 2 2 0 0 1 19 20 L 5 20 A 2 2 0 0 1 3 18 L 3 6 A 2 2 0 0 1 5 4 Z M 9.5 4 L 9.5 20 M 13.5 9 L 16.5 12 L 13.5 15"
    const val panelCloseLine = "M 5 4 L 19 4 A 2 2 0 0 1 21 6 L 21 18 A 2 2 0 0 1 19 20 L 5 20 A 2 2 0 0 1 3 18 L 3 6 A 2 2 0 0 1 5 4 Z M 9.5 4 L 9.5 20 M 16.5 9 L 13.5 12 L 16.5 15"
    const val panelSolid = "~M 3 6 A 2 2 0 0 1 5 4 L 9.5 4 L 9.5 20 L 5 20 A 2 2 0 0 1 3 18 Z"
    const val tabbyLine = "M 12.0 1.8 C 17.6 1.8 21.3 3.6 21.3 7.7 C 21.3 12.4 15.7 18.9 13.3 21.7 C 12.6 22.6 11.4 22.6 10.7 21.7 C 8.3 18.9 2.7 12.4 2.7 7.7 C 2.7 3.6 6.4 1.8 12.0 1.8 Z M 6 9.8 L 6 11.4 M 9 6.0 L 9 15.2 M 12 4.6 L 12 16.6 M 15 6.3 L 15 14.9 M 18 9.8 L 18 11.4"
    const val tabbySolid = ""
    const val folderLine = "M 3 6.5 A 1.5 1.5 0 0 1 4.5 5 L 9.3 5 L 11.3 7.2 L 19.5 7.2 A 1.5 1.5 0 0 1 21 8.7 L 21 17.5 A 1.5 1.5 0 0 1 19.5 19 L 4.5 19 A 1.5 1.5 0 0 1 3 17.5 Z"
    const val searchLine = "M 16 10.5 A 5.5 5.5 0 1 1 5 10.5 A 5.5 5.5 0 1 1 16 10.5 Z M 14.6 14.6 L 20 20"
    const val filterLine = "M 4 5 L 20 5 L 14 12.5 L 14 19 L 10 17 L 10 12.5 Z"
    const val backLine = "M 19 12 L 5 12 M 11 6 L 5 12 L 11 18"
    const val forwardLine = "M 5 12 L 19 12 M 13 6 L 19 12 L 13 18"
    const val upLine = "M 12 19 L 12 5 M 6 11 L 12 5 L 18 11"
    const val refreshLine = "M 19.05 9.43 A 7.5 7.5 0 1 1 13.30 4.61 M 10.75 2.07 L 13.30 4.61 L 10.76 7.16"
    const val chevronUp = "M 5.5 14.5 L 12 8 L 18.5 14.5"
    const val chevronDown = "M 5.5 9.5 L 12 16 L 18.5 9.5"
    const val close = "M 6.5 6.5 L 17.5 17.5 M 17.5 6.5 L 6.5 17.5"
    const val plus = "M 6 12 L 18 12 M 12 6 L 12 18"
    const val minus = "M 6 12 L 18 12"
    const val guitarLine = "M 12.9 12.1 C 14.1 11.5 16.1 10.7 16.7 11.5 C 17.3 12.4 15.7 13.8 14.5 14.6 C 13.4 15.3 13.4 16.8 12.5 18.6 C 11.0 21.5 7.7 22.3 4.6 19.2 C 1.5 16.1 2.3 12.7 5.2 11.3 C 6.9 10.5 8.2 10.3 9.4 8.6 C 10.7 7.0 12.9 5.2 13.7 6.0 C 14.5 6.8 12.5 9.4 11.7 10.9 Z M 12.3 11.5 L 18.6 5.2 M 18.6 5.2 L 18.9 3.9 L 20.9 2.2 C 21.6 1.7 22.5 2.6 21.9 3.4 L 18.6 5.2 M 7.9 13.5 L 10.2 15.8 M 5.9 15.8 L 7.9 17.9"
    const val chipLine = "M 7 5 L 17 5 A 2 2 0 0 1 19 7 L 19 17 A 2 2 0 0 1 17 19 L 7 19 A 2 2 0 0 1 5 17 L 5 7 A 2 2 0 0 1 7 5 Z M 9 2.5 L 9 5 M 12 2.5 L 12 5 M 15 2.5 L 15 5 M 9 19 L 9 21.5 M 12 19 L 12 21.5 M 15 19 L 15 21.5 M 2.5 9 L 5 9 M 2.5 12 L 5 12 M 2.5 15 L 5 15 M 19 9 L 21.5 9 M 19 12 L 21.5 12 M 19 15 L 21.5 15"
    const val chipSolid = "M 9.2 9.2 L 14.8 9.2 L 14.8 14.8 L 9.2 14.8 Z"
    const val noteLine = "M 9 18 L 9 5.6 L 19 3.6 L 19 16"
    const val noteSolid = "M 9 18 A 2.6 2.2 0 1 1 3.8 18 A 2.6 2.2 0 1 1 9 18 Z M 19 16 A 2.6 2.2 0 1 1 13.8 16 A 2.6 2.2 0 1 1 19 16 Z"
    // A stretch of a guitar's neck, a note on it: the fretboard.
    const val fretboardLine = "M 2.5 7.5 L 21.5 7.5 M 2.5 16.5 L 21.5 16.5 M 4 7.5 L 4 16.5 M 9 7.5 L 9 16.5 M 13.5 7.5 L 13.5 16.5 M 17.6 7.5 L 17.6 16.5 M 4 10.5 L 21.5 10.5 M 4 13.5 L 21.5 13.5"
    const val fretboardSolid = "M 13.3 12 A 2.05 2.05 0 1 1 9.2 12 A 2.05 2.05 0 1 1 13.3 12 Z"
    const val soundfontLine = "M 4 5 L 20 5 L 20 19 L 4 19 Z M 7.5 5 L 7.5 13 L 9.5 13 L 9.5 5 M 12 13 L 12 19 M 14.5 5 L 14.5 13 L 16.5 13 L 16.5 5 M 7.5 13 L 7.5 19 M 16.5 13 L 16.5 19"
    const val slidersLine = "M 4 7 L 7 7 M 11 7 L 20 7 M 9 4.5 A 2.5 2.5 0 1 1 9 9.5 A 2.5 2.5 0 1 1 9 4.5 Z M 4 17 L 12 17 M 16 17 L 20 17 M 14 14.5 A 2.5 2.5 0 1 1 14 19.5 A 2.5 2.5 0 1 1 14 14.5 Z"
    const val volumeSolid = "M 3 9 L 7 9 L 12 4.5 L 12 19.5 L 7 15 L 3 15 Z"
    const val volumeLine = "M 15.5 8.8 A 4.5 4.5 0 0 1 15.5 15.2 M 18.4 5.8 A 8.6 8.6 0 0 1 18.4 18.2"
}

/** An icon from [Icons]: `line` stroked, `solid` filled, in `tint`. */
@Composable
fun SvgIcon(line: String = "", solid: String = "", tint: Color, size: Dp = 22.dp, weight: Float = 1.8f, modifier: Modifier = Modifier) {
    val stroke = remember(line) { if (line.isEmpty()) null else PathParser().parsePathString(line).toPath() }
    val fill = remember(solid) {
        if (solid.isEmpty()) null else PathParser().parsePathString(solid.removePrefix("~")).toPath().apply { fillType = PathFillType.EvenOdd }
    }
    Canvas(modifier.size(size)) {
        val k = this.size.minDimension / 24f
        scale(k, k, pivot = Offset.Zero) {
            fill?.let { drawPath(it, tint, alpha = if (solid.startsWith("~")) 0.3f else 1f) }
            stroke?.let { drawPath(it, tint, style = Stroke(width = weight, cap = StrokeCap.Round, join = StrokeJoin.Round)) }
        }
    }
}

/** A round button with an icon; on (or `big`), filled with the paint. */
@Composable
fun IconButton(
    line: String = "",
    solid: String = "",
    active: Boolean = false,
    enabled: Boolean = true,
    size: Dp = 42.dp,
    iconSize: Dp = 22.dp,
    big: Boolean = false,
    onClick: () -> Unit,
) {
    val look = LocalLook.current
    val filled = active || big
    Box(
        Modifier
            .size(size)
            .clip(CircleShape)
            .then(if (filled) Modifier.background(look.paint()) else Modifier)
            .alpha(if (enabled) 1f else 0.35f)
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        SvgIcon(line, solid, if (filled) Color.Black else look.text, iconSize)
    }
}
