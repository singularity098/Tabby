package io.github.singularity098.tabby.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animate
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * A panel that slides in over the screen from the left or the right edge,
 * and is swiped in (from the edge) and out (drag it back, or tap beside it,
 * or Back). It fills the box it is put in; `width` can change while it's open.
 */
@Composable
fun BoxScope.SideDrawer(
    open: Boolean,
    onOpenChange: (Boolean) -> Unit,
    right: Boolean,
    width: Dp,
    content: @Composable BoxScope.() -> Unit,
) {
    val density = LocalDensity.current
    val widthPx = with(density) { width.toPx() }
    val scope = rememberCoroutineScope()
    // 0 shut to 1 open, followed by the finger and then settled.
    var shown by remember { mutableStateOf(if (open) 1f else 0f) }
    val toward = if (right) -1f else 1f

    fun settle(to: Float) {
        scope.launch {
            animate(shown, to) { v, _ -> shown = v }
        }
    }
    LaunchedEffect(open) {
        val to = if (open) 1f else 0f
        if (shown != to) animate(shown, to) { v, _ -> shown = v }
    }
    BackHandler(enabled = open) { onOpenChange(false) }

    val drag = rememberDraggableState { d -> shown = (shown + toward * d / widthPx).coerceIn(0f, 1f) }
    val stop: (Float) -> Unit = { velocity ->
        // Open if it's past halfway, or flung that way.
        val v = toward * velocity
        val to = if (v > 900f) 1f else if (v < -900f) 0f else if (shown > 0.5f) 1f else 0f
        onOpenChange(to == 1f)
        settle(to)
    }

    // The edge it comes from: a strip to swipe in from. It stays put while
    // the panel follows the finger (the drawer is drawn over it).
    Box(
        Modifier
            .align(if (right) Alignment.CenterEnd else Alignment.CenterStart)
            .width(28.dp)
            .fillMaxHeight()
            .draggable(drag, Orientation.Horizontal, onDragStopped = { stop(it) }),
    )
    if (shown > 0.001f || open) {
        Box(
            Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.5f * shown))
                .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { onOpenChange(false) },
        )
        Box(
            Modifier
                .align(if (right) Alignment.CenterEnd else Alignment.CenterStart)
                .offset { IntOffset((toward * -1f * (1f - shown) * widthPx).roundToInt(), 0) }
                .width(width)
                .fillMaxHeight()
                .draggable(drag, Orientation.Horizontal, onDragStopped = { stop(it) }),
            content = content,
        )
    }
}
