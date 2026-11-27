package io.github.singularity098.tabby.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The edit panel down the left: a fret keypad (there is rarely a keyboard),
 * the cursor's note value, note, effects, beat, bar, track and the song,
 * as on the desktop.
 */
@Composable
fun EditPanel(model: Model, onSongDetails: () -> Unit, modifier: Modifier = Modifier) {
    val p = model.panel
    val look = LocalLook.current
    Column(
        modifier.verticalScroll(rememberScrollState()).padding(end = 4.dp, bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Card("FRET") {
            Text(p.location, color = look.text, fontSize = 14.sp, fontWeight = FontWeight.Normal)
            if (p.noteInfo.isNotEmpty()) Text(p.noteInfo, color = look.accent, fontSize = 13.sp)
            for (row in listOf(listOf(7, 8, 9), listOf(4, 5, 6), listOf(1, 2, 3))) {
                ButtonRow {
                    for (n in row) ToolButton("$n", modifier = Modifier.weight(1f), fontSize = 16) { model.act("digit", n) }
                }
            }
            ButtonRow {
                ToolButton("⌫", modifier = Modifier.weight(1f), fontSize = 16) { model.act("delete-note") }
                ToolButton("0", modifier = Modifier.weight(1f), fontSize = 16) { model.act("digit", 0) }
                ToolButton("Rest", active = p.rest, modifier = Modifier.weight(1f)) { model.act("rest") }
            }
            ButtonRow {
                ToolButton("◀", modifier = Modifier.weight(1f), fontSize = 16) { model.act("left") }
                ToolButton("▲", modifier = Modifier.weight(1f), fontSize = 16) { model.act("up") }
                ToolButton("▼", modifier = Modifier.weight(1f), fontSize = 16) { model.act("down") }
                ToolButton("▶", modifier = Modifier.weight(1f), fontSize = 16) { model.act("right") }
            }
            // Picking notes: taps pick notes out, a drag draws a box round
            // them; ⌫, Fret ±, String ↑↓ and the effects act on them all.
            ButtonRow {
                ToolButton(if (model.picking) "Picking notes" else "Pick notes", active = model.picking, modifier = Modifier.weight(2f)) {
                    model.picking = !model.picking
                }
                ToolButton("Let go", enabled = p.picked > 0, modifier = Modifier.weight(1f)) { model.act("clear-picks") }
            }
            if (model.picking) Text("Tap notes to pick them out, or drag a box round them.", color = TextFaint, fontSize = 12.sp)
            ButtonRow {
                ToolButton("Undo", enabled = p.canUndo, modifier = Modifier.weight(1f)) { model.act("undo") }
                ToolButton("Redo", enabled = p.canRedo, modifier = Modifier.weight(1f)) { model.act("redo") }
            }
        }

        Card("VIEW") {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Choice(listOf("Screen view", "Page view"), p.viewMode, modifier = Modifier.weight(1f)) { model.act("view-mode", it) }
                Choice(listOf("Staff and tab", "Tab only", "Staff only"), p.notation, modifier = Modifier.weight(1f)) { model.act("notation", it) }
                // Dark pages (printing stays white).
                IconButton(Icons.moonLine, active = p.darkPages, size = 38.dp, iconSize = 18.dp) { model.act("dark-pages", if (p.darkPages) 0 else 1) }
            }
        }

        Card("NOTE VALUE") {
            ButtonRow {
                for (b in listOf(1, 2, 4, 8, 16, 32, 64)) {
                    ToolButton(if (b == 1) "1" else "1/$b", active = p.base.toInt() == b, modifier = Modifier.weight(1f), fontSize = 11) { model.act("base", b) }
                }
            }
            ButtonRow {
                ToolButton("Dotted", active = p.dots.toInt() == 1, modifier = Modifier.weight(1f)) { model.act("dot", 1) }
                ToolButton("Double", active = p.dots.toInt() == 2, modifier = Modifier.weight(1f)) { model.act("dot", 2) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Tuplet")
                ButtonRow {
                    for (n in listOf(1, 3, 5, 6, 7, 9)) {
                        ToolButton(if (n == 1) "–" else "$n", active = p.tuplet.toInt() == n, modifier = Modifier.weight(1f)) { model.act("tuplet", n) }
                    }
                }
            }
        }

        Card("NOTE") {
            ButtonRow {
                listOf("ppp", "pp", "p", "mp", "mf", "f", "ff", "fff").forEachIndexed { i, d ->
                    ToolButton(d, active = p.dynamic == i, enabled = p.hasNote, modifier = Modifier.weight(1f), fontSize = 10) { model.act("dynamic", i) }
                }
            }
            ButtonRow {
                ToolButton("Fret −", enabled = p.hasNote || p.hasSelection, modifier = Modifier.weight(1f)) { model.act("transpose", -1) }
                ToolButton("Fret +", enabled = p.hasNote || p.hasSelection, modifier = Modifier.weight(1f)) { model.act("transpose", 1) }
                ToolButton("String ↑", enabled = p.hasNote, modifier = Modifier.weight(1f)) { model.act("move-string", 1) }
                ToolButton("String ↓", enabled = p.hasNote, modifier = Modifier.weight(1f)) { model.act("move-string", -1) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Voice")
                ButtonRow {
                    ToolButton("1", active = p.voice.toInt() == 0, modifier = Modifier.weight(1f)) { model.act("voice", 0) }
                    ToolButton("2", active = p.voice.toInt() == 1, modifier = Modifier.weight(1f)) { model.act("voice", 1) }
                }
            }
        }

        Card("EFFECTS") {
            for (row in p.fxGroups.filter { !it.beat }.chunked(2)) {
                ButtonRow {
                    for (g in row) {
                        Choice(g.items, if (g.current == 0) -1 else g.current, g.label, enabled = p.hasNote, modifier = Modifier.weight(1f)) { model.act("pick-fx", it, g.id) }
                    }
                }
            }
            for (row in p.effects.filter { !it.beat && !it.grouped }.chunked(3)) {
                ButtonRow {
                    for (fx in row) ToolButton(fx.label, active = fx.on, enabled = p.hasNote, modifier = Modifier.weight(1f), fontSize = 12) { model.act("effect", 0, fx.id) }
                }
            }
        }

        Card("BEAT") {
            for (row in p.fxGroups.filter { it.beat }.chunked(3)) {
                ButtonRow {
                    for (g in row) {
                        Choice(g.items, if (g.current == 0) -1 else g.current, g.label, modifier = Modifier.weight(1f)) { model.act("pick-fx", it, g.id) }
                    }
                }
            }
            for (row in p.effects.filter { it.beat && !it.grouped }.chunked(3)) {
                ButtonRow {
                    for (fx in row) ToolButton(fx.label, active = fx.on, modifier = Modifier.weight(1f), fontSize = 12) { model.act("effect", 0, fx.id) }
                }
            }
            Field(p.beatText, "Text above the beat", Modifier.fillMaxWidth()) { model.act("text", 0, it) }
            ButtonRow {
                ToolButton("Insert", modifier = Modifier.weight(1f)) { model.act("insert-beat") }
                ToolButton("Delete", modifier = Modifier.weight(1f)) { model.act("delete-beat") }
            }
        }

        Card("BAR") {
            Text(p.barInfo, color = look.text, fontSize = 13.sp)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Time")
                Choice(model.signatures, p.signature, p.signatureText, modifier = Modifier.weight(1f)) { model.act("signature", it) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Tempo")
                Field(p.tempo, "As before", Modifier.weight(1f)) { model.act("tempo", 0, it) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Key")
                Choice(model.keys, p.key, modifier = Modifier.weight(1f)) { model.act("key", it) }
            }
            ButtonRow {
                ToolButton("|: Repeat", active = p.repeatOpen, modifier = Modifier.weight(1f)) { model.act("repeat-open") }
                ToolButton("Swing", active = p.swing, modifier = Modifier.weight(1f)) { model.act("swing") }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label(if (p.repeatBars > 0) "Repeat" else "Repeat :|")
                Stepper(if (p.repeatTimes <= 1) "none" else "x${p.repeatTimes}") { model.act("repeat-times", maxOf(1, p.repeatTimes + it)) }
            }
            Text(
                if (p.repeatBars > 0) {
                    "The repeat goes round the ${if (p.repeatBars == 1) "selected bar" else "${p.repeatBars} selected bars"}."
                } else {
                    "Select bars (or pick notes across them) to repeat them all."
                },
                color = TextFaint,
                fontSize = 12.sp,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Ending")
                Field(p.endings, "1 or 1, 2", Modifier.weight(1f)) { model.act("endings", 0, it) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Marker")
                Field(p.marker, "Verse, Chorus…", Modifier.weight(1f)) { model.act("marker", 0, it) }
            }
            ButtonRow {
                ToolButton("Insert", modifier = Modifier.weight(1f)) { model.act("insert-bar") }
                ToolButton("Add", modifier = Modifier.weight(1f)) { model.act("append-bar") }
                ToolButton("Clear", modifier = Modifier.weight(1f)) { model.act("clear-bars") }
                ToolButton("Delete", modifier = Modifier.weight(1f)) { model.act("delete-bars") }
            }
            ButtonRow {
                ToolButton("Copy", modifier = Modifier.weight(1f)) { model.act("copy") }
                ToolButton("Cut", modifier = Modifier.weight(1f)) { model.act("cut") }
                ToolButton("Paste", enabled = p.hasClip, modifier = Modifier.weight(1f)) { model.act("paste") }
                ToolButton("Unselect", enabled = p.hasSelection, modifier = Modifier.weight(1f)) { model.act("clear-selection") }
            }
            ButtonRow {
                ToolButton("Select all", modifier = Modifier.weight(1f)) { model.act("select-all") }
            }
            Text("Long-press a bar to select up to it.", color = TextFaint, fontSize = 12.sp)
        }

        Card("TRACK") {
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

        Card("SONG") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Title")
                Field(p.songTitle, modifier = Modifier.weight(1f)) { model.act("info", 0, "title=$it") }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Artist")
                Field(p.artist, modifier = Modifier.weight(1f)) { model.act("info", 0, "artist=$it") }
            }
            ToolButton("More details…", modifier = Modifier.fillMaxWidth()) { onSongDetails() }
        }
    }
}
