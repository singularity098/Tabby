package io.github.singularity098.tabby.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import kotlin.math.abs
import kotlinx.coroutines.withTimeoutOrNull
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Chippy's boxes: translucent black with a hairline outline. */
val Surface = Color(0x80000000)
val Surface2 = Color(0x8C000000)
val Popup = Color(0xF2000000)
val Border = Color(0x1AFFFFFF)
val BorderStrong = Color(0x29FFFFFF)
val TextFaint = Color(0xFF5C5C64)
val Warn = Color(0xFFF0C040)

/** A small toggle with a short label; on, it takes the theme's paint. */
@Composable
fun ToolButton(
    text: String,
    active: Boolean = false,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    fontSize: Int = 13,
    onClick: () -> Unit,
) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(8.dp)
    Box(
        modifier
            .heightIn(min = 36.dp)
            .clip(shape)
            .then(if (active) Modifier.background(look.paintHorizontal) else Modifier.background(Surface2).border(1.dp, Border, shape))
            .alpha(if (enabled) 1f else 0.35f)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            color = if (active) Color.Black else look.text,
            fontSize = fontSize.sp,
            fontWeight = FontWeight.Normal,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

/** A round button with a glyph; on, filled with the paint. */
@Composable
fun RoundButton(
    glyph: String,
    active: Boolean = false,
    enabled: Boolean = true,
    size: Dp = 42.dp,
    big: Boolean = false,
    onClick: () -> Unit,
) {
    val look = LocalLook.current
    Box(
        Modifier
            .size(size)
            .clip(CircleShape)
            .then(if (active || big) Modifier.background(look.paint()) else Modifier)
            .alpha(if (enabled) 1f else 0.35f)
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(glyph, color = if (active || big) Color.Black else look.text, fontSize = if (big) 22.sp else 18.sp)
    }
}

@Composable
fun Card(title: String, content: @Composable ColumnScope.() -> Unit) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Surface)
            .border(1.dp, Border, shape)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(title, color = look.textDim, fontSize = 13.sp, fontWeight = FontWeight.Normal, letterSpacing = 1.5.sp)
        content()
    }
}

/** A row of buttons sharing the width. */
@Composable
fun ButtonRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp), content = content)
}

@Composable
fun Label(text: String, modifier: Modifier = Modifier.widthIn(min = 56.dp)) {
    Text(text, color = LocalLook.current.textDim, fontSize = 13.sp, modifier = modifier)
}

/** How tall a row of a [Choice]'s list is. */
private val ChoiceRow = 40.dp

/** Puts a [Choice]'s list under its button (above it, or up the window, if it doesn't fit). */
private class ListBelow(private val placed: (Int) -> Unit) : PopupPositionProvider {
    override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
        val x = anchorBounds.left.coerceIn(0, (windowSize.width - popupContentSize.width).coerceAtLeast(0))
        val y = when {
            anchorBounds.bottom + popupContentSize.height <= windowSize.height -> anchorBounds.bottom
            anchorBounds.top - popupContentSize.height >= 0 -> anchorBounds.top - popupContentSize.height
            else -> (windowSize.height - popupContentSize.height).coerceAtLeast(0)
        }
        placed(y)
        return IntOffset(x, y)
    }
}

/**
 * A choice from a list. Tap it to open the list and tap an item; or press
 * and hold (or drag down from it), slide to an item and let go. A list too
 * long to show whole scrolls, and is tapped.
 */
@Composable
fun Choice(items: List<String>, current: Int, placeholder: String = "–", enabled: Boolean = true, modifier: Modifier = Modifier, onPick: (Int) -> Unit) {
    val look = LocalLook.current
    val density = LocalDensity.current
    var open by remember { mutableStateOf(false) }
    var hover by remember { mutableStateOf(-1) }
    var buttonHeight by remember { mutableStateOf(0) }
    var buttonTop by remember { mutableStateOf(0f) }
    val listTop = remember { intArrayOf(0) }
    val shape = RoundedCornerShape(10.dp)
    val maxList = (LocalConfiguration.current.screenHeightDp - 140).coerceAtLeast(160).dp
    val fits = ChoiceRow * items.size <= maxList
    val rowPx = with(density) { ChoiceRow.toPx() }
    val itemsNow by rememberUpdatedState(items)
    val pick by rememberUpdatedState(onPick)
    Box(modifier) {
        Box(
            Modifier
                .fillMaxWidth()
                .height(38.dp)
                .clip(shape)
                .background(Surface2)
                .border(1.dp, BorderStrong, shape)
                .alpha(if (enabled) 1f else 0.45f)
                .onSizeChanged { buttonHeight = it.height }
                .onGloballyPositioned { buttonTop = it.positionInWindow().y }
                .pointerInput(enabled, fits) {
                    if (!enabled) return@pointerInput
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        // 1 a tap, 2 a drag down, 3 something else's (a
                        // sideways swipe scrolls what this sits in), 0 held.
                        var outcome = 0
                        withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                            while (outcome == 0) {
                                val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
                                if (ch == null || ch.isConsumed) {
                                    outcome = 3
                                } else if (ch.changedToUp()) {
                                    outcome = 1
                                } else {
                                    val d = ch.position - down.position
                                    if (d.getDistance() > viewConfiguration.touchSlop) outcome = if (abs(d.y) > abs(d.x)) 2 else 3
                                }
                            }
                        }
                        when (outcome) {
                            3 -> return@awaitEachGesture
                            1 -> {
                                hover = -1
                                open = true
                                return@awaitEachGesture
                            }
                        }
                        hover = -1
                        open = true
                        if (!fits) {
                            // Too long to slide along: let go, then tap.
                            waitForUpOrCancellation()
                            return@awaitEachGesture
                        }
                        while (true) {
                            val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            ch.consume()
                            val y = buttonTop + ch.position.y - listTop[0]
                            hover = if (y >= 0f && (y / rowPx).toInt() < itemsNow.size) (y / rowPx).toInt() else -1
                            if (ch.changedToUp() || !ch.pressed) {
                                val h = hover
                                hover = -1
                                if (h >= 0) {
                                    open = false
                                    pick(h)
                                } else if (ch.position.y < 0f || ch.position.y > buttonHeight) {
                                    open = false
                                }
                                break
                            }
                        }
                    }
                }
                .padding(horizontal = 12.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                items.getOrNull(current) ?: placeholder,
                color = if (current in items.indices) look.accent else look.textDim,
                fontSize = 14.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (open) {
            val listShape = RoundedCornerShape(10.dp)
            Popup(
                popupPositionProvider = remember { ListBelow { listTop[0] = it } },
                onDismissRequest = { open = false; hover = -1 },
                properties = PopupProperties(focusable = true),
            ) {
                Column(
                    Modifier
                        .widthIn(min = 120.dp)
                        .heightIn(max = maxList)
                        .clip(listShape)
                        .background(Color(0xFF16161B))
                        .border(1.dp, BorderStrong, listShape)
                        .verticalScroll(rememberScrollState()),
                ) {
                    items.forEachIndexed { i, s ->
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .height(ChoiceRow)
                                .background(if (i == hover) Color(0x2EFFFFFF) else Color.Transparent)
                                .clickable {
                                    open = false
                                    onPick(i)
                                }
                                .padding(horizontal = 14.dp),
                            contentAlignment = Alignment.CenterStart,
                        ) {
                            Text(s, color = if (i == current) look.accent else look.text, fontSize = 14.sp, maxLines = 1)
                        }
                    }
                }
            }
        }
    }
}

/** A text box that hands its text over on Done or when it loses focus. */
@Composable
fun Field(value: String, placeholder: String = "", modifier: Modifier = Modifier, onCommit: (String) -> Unit) {
    val look = LocalLook.current
    var text by remember { mutableStateOf(value) }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(value) { if (!focused) text = value }
    OutlinedTextField(
        value = text,
        onValueChange = { text = it },
        singleLine = true,
        placeholder = { Text(placeholder, color = TextFaint, fontSize = 14.sp) },
        textStyle = androidx.compose.ui.text.TextStyle(color = look.text, fontSize = 14.sp),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { onCommit(text) }),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = look.paintB,
            unfocusedBorderColor = BorderStrong,
            cursorColor = look.paintB,
        ),
        modifier = modifier.onFocusChanged {
            if (focused && !it.isFocused && text != value) onCommit(text)
            focused = it.isFocused
        },
    )
}

/** A short text box, as tall as the buttons beside it (for the edit banner). */
@Composable
fun CompactField(value: String, placeholder: String = "", modifier: Modifier = Modifier, onCommit: (String) -> Unit) {
    val look = LocalLook.current
    val focus = LocalFocusManager.current
    var text by remember { mutableStateOf(value) }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(value) { if (!focused) text = value }
    val shape = RoundedCornerShape(10.dp)
    BasicTextField(
        value = text,
        onValueChange = { text = it },
        singleLine = true,
        textStyle = androidx.compose.ui.text.TextStyle(color = look.text, fontSize = 14.sp),
        cursorBrush = SolidColor(look.paintB),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = {
            onCommit(text)
            focus.clearFocus()
        }),
        modifier = modifier
            .height(38.dp)
            .clip(shape)
            .background(Surface2)
            .border(1.dp, if (focused) look.paintB else BorderStrong, shape)
            .onFocusChanged {
                if (focused && !it.isFocused && text != value) onCommit(text)
                focused = it.isFocused
            },
        decorationBox = { inner ->
            Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.CenterStart) {
                if (text.isEmpty()) Text(placeholder, color = TextFaint, fontSize = 14.sp, maxLines = 1)
                inner()
            }
        },
    )
}

/** A number with − and + buttons. */
@Composable
fun Stepper(text: String, onStep: (Int) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        RoundButton("−", size = 34.dp) { onStep(-1) }
        Text(text, color = LocalLook.current.accent, fontSize = 15.sp, modifier = Modifier.widthIn(min = 64.dp), textAlign = TextAlign.Center)
        RoundButton("+", size = 34.dp) { onStep(1) }
    }
}
