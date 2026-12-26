package io.github.singularity098.tabby.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.withTimeoutOrNull

/** The thin line between the banner's groups. */
@Composable
private fun Divider() {
    Box(Modifier.padding(horizontal = 2.dp).width(1.dp).height(28.dp).background(BorderStrong))
}

/** A group's small caption. */
@Composable
private fun Caption(text: String) {
    Text(text, color = TextFaint, fontSize = 11.sp, letterSpacing = 0.5.sp)
}

/** A button of the banner: a fixed width, so the row is steady. */
@Composable
private fun Key(text: String, width: Dp = 40.dp, active: Boolean = false, enabled: Boolean = true, fontSize: Int = 14, onClick: () -> Unit) {
    ToolButton(text, active = active, enabled = enabled, modifier = Modifier.width(width).height(38.dp), fontSize = fontSize, onClick = onClick)
}

/** A button as wide as its words. */
@Composable
private fun Tool(text: String, active: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    ToolButton(text, active = active, enabled = enabled, modifier = Modifier.height(38.dp), fontSize = 13, onClick = onClick)
}

/**
 * The edit bar under the tracks, in two rows that each scroll sideways.
 * The first is for putting notes in: the cursor's keys, the fret keypad
 * (press and slide to a number, or tap it to keep it open), the note value,
 * and the effects (in one menu). The second edits the note, the beat, the
 * bar and the song. Choices that exclude each other (note values, dots,
 * tuplets...) are lists, opened with a tap or by pressing and sliding to
 * one; the rest are toggles. How the tab is shown is set in Settings.
 */
@Composable
fun EditBanner(model: Model, onTrack: () -> Unit, onSong: () -> Unit, modifier: Modifier = Modifier) {
    val p = model.panel
    val shape = RoundedCornerShape(12.dp)
    val noteOrSel = p.hasNote || p.hasSelection
    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Surface)
            .border(1.dp, Border, shape)
            .padding(vertical = 3.dp),
    ) {
        BannerRow {
            // The cursor and the frets.
            Key("◀") { model.act("left") }
            Key("▲") { model.act("up") }
            Key("▼") { model.act("down") }
            Key("▶") { model.act("right") }
            FretPad(model)
            Key("⌫", width = 44.dp, fontSize = 16) { model.act("delete-note") }
            Key("Rest", width = 52.dp, active = p.rest, fontSize = 13) { model.act("rest") }
            Divider()

            // The note value.
            val bases = listOf(1, 2, 4, 8, 16, 32, 64)
            Choice(
                listOf("Whole", "Half", "Quarter", "Eighth", "16th", "32nd", "64th"),
                bases.indexOf(p.base.toInt()),
                modifier = Modifier.width(96.dp),
            ) { model.act("base", bases[it]) }
            Choice(listOf("No dot", "Dotted", "Double dot"), p.dots.toInt(), modifier = Modifier.width(100.dp)) { model.act("dots", it) }
            val tuplets = listOf(1, 3, 5, 6, 7, 9)
            Choice(
                listOf("No tuplet", "Triplet", "5-tuplet", "6-tuplet", "7-tuplet", "9-tuplet"),
                tuplets.indexOf(p.tuplet.toInt()),
                modifier = Modifier.width(100.dp),
            ) { model.act("tuplet", tuplets[it]) }
            Divider()

            // The effects, and how loud.
            EffectsMenu(model)
            Choice(listOf("ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"), p.dynamic, "Dyn.", enabled = p.hasNote, modifier = Modifier.width(76.dp)) { model.act("dynamic", it) }
            Divider()
            Tool("Undo", enabled = p.canUndo) { model.act("undo") }
            Tool("Redo", enabled = p.canRedo) { model.act("redo") }
        }
        BannerRow {
            // The note.
            Choice(listOf("Voice 1", "Voice 2"), p.voice.toInt(), modifier = Modifier.width(90.dp)) { model.act("voice", it) }
            Tool("Fret −", enabled = noteOrSel) { model.act("transpose", -1) }
            Tool("Fret +", enabled = noteOrSel) { model.act("transpose", 1) }
            Tool("String ↑", enabled = p.hasNote) { model.act("move-string", 1) }
            Tool("String ↓", enabled = p.hasNote) { model.act("move-string", -1) }
            // Picking notes: taps pick notes out, a drag draws a box round
            // them; ⌫, Fret ±, String ↑↓ and the effects act on them all.
            Tool(if (model.picking) "Picking" else "Pick notes", active = model.picking) { model.picking = !model.picking }
            if (p.picked > 0) Tool("Let go") { model.act("clear-picks") }
            Divider()

            // The beat.
            Caption("BEAT")
            CompactField(p.beatText, "Text above", Modifier.width(130.dp), onStart = { model.typing("text") }) { model.act("text", 0, it) }
            Tool("Insert") { model.act("insert-beat") }
            Tool("Delete") { model.act("delete-beat") }
            Divider()

            // The bar.
            Caption("BAR")
            Choice(model.signatures, p.signature, p.signatureText, modifier = Modifier.width(76.dp)) { model.act("signature", it) }
            CompactField(p.tempo, "♩ =", Modifier.width(86.dp), onStart = { model.typing("tempo") }) { model.act("tempo", 0, it) }
            Choice(model.keys, p.key, modifier = Modifier.width(120.dp)) { model.act("key", it) }
            Tool("|: Repeat", active = p.repeatOpen) { model.act("repeat-open") }
            Choice(
                listOf("No :|", ":| x2", ":| x3", ":| x4", ":| x5", ":| x6", ":| x7", ":| x8"),
                if (p.repeatTimes <= 1) 0 else minOf(7, p.repeatTimes - 1),
                modifier = Modifier.width(92.dp),
            ) { model.act("repeat-times", it + 1) }
            CompactField(p.endings, "Ending", Modifier.width(90.dp), onStart = { model.typing("endings") }) { model.act("endings", 0, it) }
            CompactField(p.marker, "Marker", Modifier.width(110.dp), onStart = { model.typing("marker") }) { model.act("marker", 0, it) }
            Tool("Swing", active = p.swing) { model.act("swing") }
            Tool("Insert") { model.act("insert-bar") }
            Tool("Add") { model.act("append-bar") }
            Tool("Clear") { model.act("clear-bars") }
            Tool("Delete") { model.act("delete-bars") }
            Tool("Copy") { model.act("copy") }
            Tool("Cut") { model.act("cut") }
            Tool("Paste", enabled = p.hasClip) { model.act("paste") }
            Tool("Select all") { model.act("select-all") }
            Tool("Unselect", enabled = p.hasSelection) { model.act("clear-selection") }
            Divider()

            Tool("Track…") { onTrack() }
            Tool("Song…") { onSong() }
        }
    }
}

/** One of the banner's rows, scrolling sideways. */
@Composable
private fun BannerRow(content: @Composable RowScope.() -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .height(46.dp)
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

/**
 * The note's and the beat's effects, in one menu: each list of choices
 * that exclude each other a row of chips (the one on again takes it off),
 * the rest toggles. It stays open, for more than one.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EffectsMenu(model: Model) {
    val look = LocalLook.current
    val p = model.panel
    var open by remember { mutableStateOf(false) }
    val on = p.effects.count { it.on } + p.fxGroups.count { it.current != 0 }
    Box {
        Tool(if (on > 0) "Effects ($on) ▾" else "Effects ▾", active = open) { open = !open }
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            modifier = Modifier.background(Popup).widthIn(max = 340.dp),
        ) {
            Column(Modifier.padding(horizontal = 12.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (beat in listOf(false, true)) {
                    val enabled = beat || p.hasNote
                    Text(if (beat) "BEAT" else "NOTE", color = look.textDim, fontSize = 12.sp, letterSpacing = 1.5.sp, modifier = Modifier.padding(top = 4.dp))
                    if (!enabled) Text("Put the cursor on a note (or pick notes) for these.", color = TextFaint, fontSize = 12.sp)
                    for (g in p.fxGroups.filter { it.beat == beat }) {
                        Text(g.label, color = look.text, fontSize = 13.sp)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            g.items.forEachIndexed { i, item ->
                                if (i == 0) return@forEachIndexed
                                ToolButton(item, active = i == g.current, enabled = enabled, modifier = Modifier.height(34.dp)) {
                                    model.act("pick-fx", if (i == g.current) 0 else i, g.id)
                                }
                            }
                        }
                    }
                    val toggles = p.effects.filter { it.beat == beat && !it.grouped }
                    if (toggles.isNotEmpty()) {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            for (fx in toggles) {
                                ToolButton(fx.label, active = fx.on, enabled = enabled, modifier = Modifier.height(34.dp)) { model.act("effect", 0, fx.id) }
                            }
                        }
                    }
                }
                TextButton(onClick = { open = false }, modifier = Modifier.align(Alignment.End)) { Text("Done", color = look.accent) }
            }
        }
    }
}

/** The fret keypad's keys: 1 to 9, then ⌫, 0 and ✓ (shut it). */
private val PadKeys = listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "✓")
private val PadKey = 56.dp
private val PadGap = 6.dp
private val PadInset = 8.dp

/**
 * The fret digits, as one button. Press and hold (or slide down from it)
 * and a keypad shows below: slide to a number and let go to put it in. A
 * tap keeps the keypad open, for tapping numbers (two quickly: 10–24)
 * while tapping the tab between them; the button again (or ✓, or Back)
 * shuts it. A sideways swipe scrolls the banner as usual.
 */
@Composable
private fun FretPad(model: Model) {
    val look = LocalLook.current
    val density = LocalDensity.current
    val view = LocalView.current
    var open by remember { mutableStateOf(false) }
    var hover by remember { mutableStateOf(-1) }
    var buttonX by remember { mutableStateOf(0f) }
    var buttonSize by remember { mutableStateOf(IntSize.Zero) }
    val key = with(density) { PadKey.toPx() }
    val gap = with(density) { PadGap.toPx() }
    val inset = with(density) { PadInset.toPx() }
    val padW = 3 * key + 2 * gap + 2 * inset
    // Where the keypad's corner is, from the button's.
    fun origin(): Offset {
        val edge = with(density) { 8.dp.toPx() }
        val x = (buttonSize.width / 2f - padW / 2f)
            .coerceAtMost(view.rootView.width - buttonX - padW - edge)
            .coerceAtLeast(edge - buttonX)
        return Offset(x, buttonSize.height + with(density) { 6.dp.toPx() })
    }
    // The key under a point (from the button's corner), or -1.
    fun keyAt(at: Offset): Int {
        val q = at - origin() - Offset(inset, inset)
        if (q.x < -gap / 2 || q.y < -gap / 2) return -1
        val col = ((q.x + gap / 2) / (key + gap)).toInt()
        val row = ((q.y + gap / 2) / (key + gap)).toInt()
        return if (col in 0..2 && row in 0..3) row * 3 + col else -1
    }
    // Returns whether the keypad stays open.
    fun press(i: Int): Boolean = when (i) {
        in 0..8 -> { model.act("digit", i + 1); true }
        9 -> { model.act("delete-note"); true }
        10 -> { model.act("digit", 0); true }
        else -> false
    }
    BackHandler(enabled = open) { open = false }
    Box {
        val shape = RoundedCornerShape(8.dp)
        Box(
            Modifier
                .width(56.dp)
                .height(38.dp)
                .onGloballyPositioned {
                    buttonX = it.positionInWindow().x
                    buttonSize = it.size
                }
                .pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val wasOpen = open
                        // 1 a tap, 2 a slide down, 3 something else's (a
                        // sideways swipe scrolls the banner), 0 held.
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
                                    if (d.getDistance() > viewConfiguration.touchSlop) outcome = if (wasOpen || abs(d.y) > abs(d.x)) 2 else 3
                                }
                            }
                        }
                        when (outcome) {
                            3 -> return@awaitEachGesture
                            1 -> {
                                open = !wasOpen
                                hover = -1
                                return@awaitEachGesture
                            }
                        }
                        open = true
                        while (true) {
                            val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            ch.consume()
                            hover = keyAt(ch.position)
                            if (ch.changedToUp() || !ch.pressed) {
                                val h = hover
                                hover = -1
                                if (h >= 0) press(h)
                                open = false
                                break
                            }
                        }
                    }
                }
                .clip(shape)
                .then(if (open) Modifier.background(look.paintHorizontal) else Modifier.background(Surface2).border(1.dp, Border, shape)),
            contentAlignment = Alignment.Center,
        ) {
            Text("0–9", color = if (open) Color.Black else look.text, fontSize = 15.sp, maxLines = 1)
        }
        if (open) {
            val o = origin()
            Popup(
                offset = IntOffset(o.x.roundToInt(), o.y.roundToInt()),
                properties = PopupProperties(focusable = false, clippingEnabled = false),
            ) {
                val shape = RoundedCornerShape(14.dp)
                Column(
                    Modifier
                        .clip(shape)
                        .background(Color(0xFF16161B))
                        .border(1.dp, BorderStrong, shape)
                        .padding(PadInset),
                    verticalArrangement = Arrangement.spacedBy(PadGap),
                ) {
                    for (r in 0..3) {
                        Row(horizontalArrangement = Arrangement.spacedBy(PadGap)) {
                            for (c in 0..2) {
                                val i = r * 3 + c
                                val ks = RoundedCornerShape(10.dp)
                                Box(
                                    Modifier
                                        .size(PadKey)
                                        .clip(ks)
                                        .then(if (i == hover) Modifier.background(look.paintHorizontal) else Modifier.background(Surface2).border(1.dp, Border, ks))
                                        .clickable { if (!press(i)) open = false },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(PadKeys[i], color = if (i == hover) Color.Black else look.text, fontSize = 22.sp)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** The track's own settings (its sound, tuning, capo, volume), merged and moved. */
@Composable
fun TrackDialog(model: Model, onClose: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Popup,
        title = { Text("Track", color = look.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Label("Name")
                    Field(p.trackName, modifier = Modifier.weight(1f)) { model.act("rename", 0, it) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Label("Sound")
                    Choice(model.programs, if (p.drums) -1 else p.program, "Drum kit", enabled = !p.drums, modifier = Modifier.weight(1f)) { model.act("program", it) }
                }
                if (!p.drums) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Label("Tuning")
                        Choice(model.tunings, p.tuning, p.tuningText, modifier = Modifier.weight(1f)) { model.act("tuning", it) }
                    }
                    Text("${p.tuningText} · ${p.strings} strings", color = look.textDim, fontSize = 13.sp)
                    ButtonRow {
                        ToolButton("Cursor's string −", modifier = Modifier.weight(2f)) { model.act("tune-string", -1) }
                        ToolButton("+", modifier = Modifier.weight(1f)) { model.act("tune-string", 1) }
                    }
                    ButtonRow {
                        ToolButton("+ low", modifier = Modifier.weight(1f)) { model.act("add-string", 0) }
                        ToolButton("+ high", modifier = Modifier.weight(1f)) { model.act("add-string", 1) }
                        ToolButton("− low", enabled = p.strings > 1, modifier = Modifier.weight(1f)) { model.act("remove-string", 0) }
                        ToolButton("− high", enabled = p.strings > 1, modifier = Modifier.weight(1f)) { model.act("remove-string", 1) }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Label("Capo")
                        Stepper(if (p.capo == 0) "none" else "fret ${p.capo}") { model.act("capo", it) }
                    }
                }
                Text("Volume ${p.volume * 100 / 127}% · pan ${if (p.pan == 64) "centre" else if (p.pan < 64) "left ${(64 - p.pan) * 100 / 64}%" else "right ${(p.pan - 64) * 100 / 63}%"}", color = look.textDim, fontSize = 13.sp)
                ButtonRow {
                    ToolButton("Volume −", modifier = Modifier.weight(1f)) { model.act("volume", p.volume - 10) }
                    ToolButton("Volume +", modifier = Modifier.weight(1f)) { model.act("volume", p.volume + 10) }
                    ToolButton("Pan ◀", modifier = Modifier.weight(1f)) { model.act("pan", p.pan - 16) }
                    ToolButton("Pan ▶", modifier = Modifier.weight(1f)) { model.act("pan", p.pan + 16) }
                }
                if (p.mergeNames.isNotEmpty()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Label("Merge")
                        Choice(p.mergeNames, -1, "with another track…", modifier = Modifier.weight(1f)) { model.mergeTrack(it) }
                    }
                    Text("Their notes together in this track, fingered afresh (as Chippy merges a tune's channels). Undo takes it apart.", color = TextFaint, fontSize = 12.sp)
                }
                ButtonRow {
                    ToolButton("Move left", modifier = Modifier.weight(1f)) { model.act("move-track", -1) }
                    ToolButton("Move right", modifier = Modifier.weight(1f)) { model.act("move-track", 1) }
                    ToolButton("Delete", enabled = p.tracks.size > 1, modifier = Modifier.weight(1f)) { model.act("remove-track", p.track) }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("Done", color = look.accent) } },
    )
}
