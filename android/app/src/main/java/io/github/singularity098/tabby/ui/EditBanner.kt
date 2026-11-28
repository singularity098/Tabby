package io.github.singularity098.tabby.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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
 * The edit bar under the tracks, as on the desktop: the cursor's keys and
 * the fret digits, the view, the note value, the note and its effects, the
 * beat and the bar, in one row that scrolls sideways. Choices that exclude
 * each other (note values, dots, tuplets, slides, bends, harmonics...) are
 * lists, opened with a tap or by pressing and sliding to one; the rest are
 * toggles.
 */
@Composable
fun EditBanner(model: Model, onTrack: () -> Unit, onSong: () -> Unit, modifier: Modifier = Modifier) {
    val p = model.panel
    val shape = RoundedCornerShape(12.dp)
    val noteOrSel = p.hasNote || p.hasSelection
    Row(
        modifier
            .fillMaxWidth()
            .height(54.dp)
            .clip(shape)
            .background(Surface)
            .border(1.dp, Border, shape)
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        // The cursor and the frets.
        Key("◀") { model.act("left") }
        Key("▲") { model.act("up") }
        Key("▼") { model.act("down") }
        Key("▶") { model.act("right") }
        for (n in 0..9) Key("$n", width = 38.dp, fontSize = 16) { model.act("digit", n) }
        Key("⌫", width = 44.dp, fontSize = 16) { model.act("delete-note") }
        Key("Rest", width = 52.dp, active = p.rest, fontSize = 13) { model.act("rest") }
        Divider()
        Tool("Undo", enabled = p.canUndo) { model.act("undo") }
        Tool("Redo", enabled = p.canRedo) { model.act("redo") }
        // Picking notes: taps pick notes out, a drag draws a box round
        // them; ⌫, Fret ±, String ↑↓ and the effects act on them all.
        Tool(if (model.picking) "Picking" else "Pick notes", active = model.picking) { model.picking = !model.picking }
        if (p.picked > 0) Tool("Let go") { model.act("clear-picks") }
        Divider()

        // The view.
        Choice(listOf("Screen view", "Page view"), p.viewMode, modifier = Modifier.width(122.dp)) { model.act("view-mode", it) }
        IconButton(Icons.moonLine, active = p.darkPages, size = 38.dp, iconSize = 18.dp) { model.act("dark-pages", if (p.darkPages) 0 else 1) }
        Choice(listOf("Staff and tab", "Tab only", "Staff only"), p.notation, modifier = Modifier.width(134.dp)) { model.act("notation", it) }
        Divider()

        // The note value.
        Caption("NOTE")
        val bases = listOf(1, 2, 4, 8, 16, 32, 64)
        Choice(
            listOf("Whole", "Half", "Quarter", "Eighth", "16th", "32nd", "64th"),
            bases.indexOf(p.base.toInt()),
            modifier = Modifier.width(104.dp),
        ) { model.act("base", bases[it]) }
        Choice(listOf("No dot", "Dotted", "Double dot"), p.dots.toInt(), modifier = Modifier.width(104.dp)) {
            if (it == 0) model.act("dot", p.dots.toInt()) else if (it != p.dots.toInt()) model.act("dot", it)
        }
        val tuplets = listOf(1, 3, 5, 6, 7, 9)
        Choice(
            listOf("No tuplet", "Triplet", "5-tuplet", "6-tuplet", "7-tuplet", "9-tuplet"),
            tuplets.indexOf(p.tuplet.toInt()),
            modifier = Modifier.width(104.dp),
        ) { model.act("tuplet", tuplets[it]) }
        Choice(listOf("Voice 1", "Voice 2"), p.voice.toInt(), modifier = Modifier.width(90.dp)) { model.act("voice", it) }
        Divider()

        // The note.
        Choice(listOf("ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"), p.dynamic, "Dyn.", enabled = p.hasNote, modifier = Modifier.width(76.dp)) { model.act("dynamic", it) }
        Tool("Fret −", enabled = noteOrSel) { model.act("transpose", -1) }
        Tool("Fret +", enabled = noteOrSel) { model.act("transpose", 1) }
        Tool("String ↑", enabled = p.hasNote) { model.act("move-string", 1) }
        Tool("String ↓", enabled = p.hasNote) { model.act("move-string", -1) }
        Divider()

        // The note's effects.
        Caption("EFFECTS")
        for (g in p.fxGroups.filter { !it.beat }) {
            Choice(g.items, if (g.current == 0) -1 else g.current, g.label, enabled = p.hasNote, modifier = Modifier.width(fxWidth(g.id))) { model.act("pick-fx", it, g.id) }
        }
        for (fx in p.effects.filter { !it.beat && !it.grouped }) {
            Tool(fx.label, active = fx.on, enabled = p.hasNote) { model.act("effect", 0, fx.id) }
        }
        Divider()

        // The beat.
        Caption("BEAT")
        for (g in p.fxGroups.filter { it.beat }) {
            Choice(g.items, if (g.current == 0) -1 else g.current, g.label, modifier = Modifier.width(fxWidth(g.id))) { model.act("pick-fx", it, g.id) }
        }
        for (fx in p.effects.filter { it.beat && !it.grouped }) {
            Tool(fx.label, active = fx.on) { model.act("effect", 0, fx.id) }
        }
        CompactField(p.beatText, "Text above", Modifier.width(140.dp)) { model.act("text", 0, it) }
        Tool("Insert") { model.act("insert-beat") }
        Tool("Delete") { model.act("delete-beat") }
        Divider()

        // The bar.
        Caption("BAR")
        Choice(model.signatures, p.signature, p.signatureText, modifier = Modifier.width(76.dp)) { model.act("signature", it) }
        CompactField(p.tempo, "♩ =", Modifier.width(86.dp)) { model.act("tempo", 0, it) }
        Choice(model.keys, p.key, modifier = Modifier.width(120.dp)) { model.act("key", it) }
        Tool("|: Repeat", active = p.repeatOpen) { model.act("repeat-open") }
        Choice(
            listOf("No :|", ":| x2", ":| x3", ":| x4", ":| x5", ":| x6", ":| x7", ":| x8"),
            if (p.repeatTimes <= 1) 0 else minOf(7, p.repeatTimes - 1),
            modifier = Modifier.width(92.dp),
        ) { model.act("repeat-times", it + 1) }
        CompactField(p.endings, "Ending", Modifier.width(90.dp)) { model.act("endings", 0, it) }
        CompactField(p.marker, "Marker", Modifier.width(110.dp)) { model.act("marker", 0, it) }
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

private fun fxWidth(id: String): Dp = when (id) {
    "slide", "harmonic" -> 112.dp
    "technique", "accent" -> 104.dp
    else -> 92.dp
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
