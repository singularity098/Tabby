package io.github.singularity098.tabby.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** What only the activity can do: pick and write documents, and files. */
interface Host {
    fun openFile()
    fun importFile()
    fun save()
    fun saveAs(ext: String)
    fun chooseSoundfont()
    /** Opens (a tab file) or imports (anything else) a file by its path. */
    fun openPath(path: String)
    /** Whether the file browser may read folders ("All files access"). */
    fun hasFileAccess(): Boolean
    fun askFileAccess()
    /** The device's shared storage, where browsing starts. */
    fun storageRoot(): String
    /** Picks a folder to add to the browser's (in the system's picker). */
    fun chooseLibraryFolder()
}

/**
 * Tabby's screen, in Chippy's style: the title bar with the file buttons,
 * the tracks along the top, the edit panel down the left (beside the tab
 * on a tablet, sliding over it on a phone), the tab, and the transport
 * along the bottom.
 */
@Composable
fun TabbyRoot(model: Model, host: Host, tunes: List<String>?, onTune: (Int?) -> Unit) {
    val look = LocalLook.current
    var settings by remember { mutableStateOf(false) }
    var details by remember { mutableStateOf(false) }
    var saveAs by remember { mutableStateOf(false) }
    var panelOpen by remember { mutableStateOf(false) }
    var browserOpen by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        while (true) {
            withFrameNanos { }
            model.onFrame()
            delay(30)
        }
    }
    LaunchedEffect(model.toast) {
        if (model.toast != null) {
            delay(3000)
            model.toast = null
        }
    }

    Box(Modifier.fillMaxSize().background(TabbyBackground).safeDrawingPadding()) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val wide = maxWidth >= 840.dp
            val p = model.panel
            Column(Modifier.fillMaxSize()) {
                TopBar(
                    model,
                    host,
                    onSettings = { settings = true },
                    onSaveAs = { saveAs = true },
                    // Beside the tab on a tablet (shown or hidden, and kept
                    // so), sliding over it on a phone.
                    onPanel = { if (wide) model.act("side-open", if (p.sideOpen) 0 else 1) else panelOpen = !panelOpen },
                    panelShown = if (wide) p.sideOpen else panelOpen,
                    onFiles = { browserOpen = !browserOpen; if (browserOpen) panelOpen = false },
                )
                TrackBar(model)
                Row(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 10.dp)) {
                    if (wide && p.sideOpen) {
                        EditPanel(model, onSongDetails = { details = true }, modifier = Modifier.width(330.dp).fillMaxHeight())
                        Spacer(Modifier.width(10.dp))
                    }
                    Box(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(12.dp))
                            .background(Surface)
                            .border(1.dp, Border, RoundedCornerShape(12.dp)),
                    ) {
                        TabCanvas(model, Modifier.fillMaxSize())
                    }
                }
                Transport(model)
            }
            if (!wide) {
                AnimatedVisibility(
                    visible = panelOpen,
                    enter = slideInHorizontally { -it },
                    exit = slideOutHorizontally { -it },
                    modifier = Modifier.padding(top = 112.dp, bottom = 92.dp),
                ) {
                    Box(
                        Modifier
                            .width(minOf(maxWidth * 0.92f, 360.dp))
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(topEnd = 16.dp, bottomEnd = 16.dp))
                            .background(Popup)
                            .padding(10.dp),
                    ) {
                        EditPanel(model, onSongDetails = { details = true }, modifier = Modifier.fillMaxSize())
                    }
                }
            }
            // The file browser, sliding in from the left over everything,
            // as wide as its edge is dragged (for long names), and kept so.
            val density = LocalDensity.current
            var browserWidth by remember { mutableStateOf(p.browserWidth.coerceAtLeast(300f)) }
            val widest = maxWidth.value * 0.97f
            AnimatedVisibility(
                visible = browserOpen,
                enter = slideInHorizontally { -it },
                exit = slideOutHorizontally { -it },
                modifier = Modifier.padding(top = 50.dp, bottom = 92.dp),
            ) {
                Row(Modifier.fillMaxHeight()) {
                    Box(
                        Modifier
                            .width(browserWidth.coerceIn(240f, widest).dp)
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(topEnd = 16.dp, bottomEnd = 16.dp))
                            .background(Popup),
                    ) {
                        BrowserPanel(model, host, onClose = { browserOpen = false }, modifier = Modifier.fillMaxSize())
                    }
                    Box(
                        Modifier
                            .width(18.dp)
                            .fillMaxHeight()
                            .draggable(
                                orientation = Orientation.Horizontal,
                                state = rememberDraggableState { d ->
                                    browserWidth = (browserWidth.coerceIn(240f, widest) + d / density.density).coerceIn(240f, widest)
                                },
                                onDragStopped = { model.act("browser-width", browserWidth.toInt()) },
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.width(4.dp).height(56.dp).clip(RoundedCornerShape(2.dp)).background(look.paintB.copy(alpha = 0.7f)))
                    }
                }
            }
        }

        model.toast?.let {
            Box(Modifier.fillMaxSize().padding(bottom = 110.dp), contentAlignment = Alignment.BottomCenter) {
                Box(
                    Modifier
                        .clip(RoundedCornerShape(22.dp))
                        .background(Popup)
                        .border(1.dp, BorderStrong, RoundedCornerShape(22.dp))
                        .clickable { model.toast = null }
                        .padding(horizontal = 20.dp, vertical = 12.dp),
                ) { Text(it, color = look.text, fontSize = 15.sp) }
            }
        }
        if (model.busy) {
            LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter), color = look.paintB)
        }
    }

    // Opening another song (or a new one) over changes: save them first?
    model.pending?.let { action ->
        AlertDialog(
            onDismissRequest = { model.pending = null },
            containerColor = Popup,
            title = { Text("Save the changes?", color = look.text) },
            text = { Text("${model.panel.title.removePrefix("• ")} has changes that aren't saved.", color = look.textDim) },
            confirmButton = {
                Row {
                    TextButton(onClick = { model.pending = null }) { Text("Cancel", color = look.textDim) }
                    TextButton(onClick = {
                        model.pending = null
                        action()
                    }) { Text("Don't save", color = look.textDim) }
                    TextButton(onClick = {
                        model.pending = null
                        host.save()
                    }) { Text("Save", color = look.accent) }
                }
            },
        )
    }
    if (settings) SettingsDialog(model, host) { settings = false }
    if (details) DetailsDialog(model) { details = false }
    if (saveAs) {
        AlertDialog(
            onDismissRequest = { saveAs = false },
            containerColor = Popup,
            title = { Text("Save as", color = look.text) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((label, ext) in listOf("Guitar Pro 5" to "gp5", "MusicXML" to "musicxml", "Compressed MusicXML" to "mxl", "MIDI file" to "mid", "Text tab" to "txt", "PDF (the pages, to print)" to "pdf")) {
                        ToolButton(label, modifier = Modifier.fillMaxWidth()) {
                            saveAs = false
                            host.saveAs(ext)
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { saveAs = false }) { Text("Cancel", color = look.textDim) } },
        )
    }
    if (tunes != null) {
        AlertDialog(
            onDismissRequest = { onTune(null) },
            containerColor = Popup,
            title = { Text("Import which tune?", color = look.text) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    tunes.forEachIndexed { i, t -> ToolButton(t, modifier = Modifier.fillMaxWidth()) { onTune(i) } }
                }
            },
            confirmButton = { TextButton(onClick = { onTune(null) }) { Text("Cancel", color = look.textDim) } },
        )
    }
}

@Composable
private fun TopBar(model: Model, host: Host, onSettings: () -> Unit, onSaveAs: () -> Unit, onPanel: () -> Unit, panelShown: Boolean, onFiles: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    Row(
        Modifier.fillMaxWidth().height(50.dp).background(Color(0x66000000)).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        IconButton(Icons.sidebarLine, active = panelShown, size = 40.dp, iconSize = 20.dp) { onPanel() }
        SvgIcon(Icons.tabbyLine, Icons.tabbySolid, tint = look.paintB, size = 22.dp, weight = 1.5f, modifier = Modifier.padding(start = 6.dp))
        Text("Tabby", color = look.text, fontSize = 17.sp, fontWeight = FontWeight.Normal, modifier = Modifier.padding(horizontal = 6.dp))
        Text(p.title, color = TextFaint, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            TopButton("Files") { onFiles() }
            TopButton("New") { model.guard { model.act("new") } }
            TopButton("Open") { host.openFile() }
            TopButton("Import") { host.importFile() }
            TopButton("Save") { host.save() }
            TopButton("Save as") { onSaveAs() }
            TopButton("⚙") { onSettings() }
        }
    }
}

@Composable
private fun TopButton(text: String, onClick: () -> Unit) {
    Box(
        Modifier.height(36.dp).clip(RoundedCornerShape(18.dp)).clickable(onClick = onClick).padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = LocalLook.current.text, fontSize = 14.sp) }
}

@Composable
private fun TrackBar(model: Model) {
    val look = LocalLook.current
    val p = model.panel
    var adding by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(10.dp).horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        p.tracks.forEachIndexed { i, t ->
            val shape = RoundedCornerShape(12.dp)
            Row(
                Modifier
                    .width(210.dp)
                    .height(46.dp)
                    .clip(shape)
                    .then(if (t.current) Modifier.background(look.paintHorizontal) else Modifier.background(Surface2).border(1.dp, Border, shape))
                    .alpha(if (t.audible) 1f else 0.55f)
                    .clickable { model.act("track", i) }
                    .padding(horizontal = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Text(t.name, color = if (t.current) Color.Black else look.text, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.detail, color = if (t.current) Color(0xB3000000) else look.textDim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                for ((label, on, action) in listOf(Triple("M", t.muted, "mute"), Triple("S", t.soloed, "solo"))) {
                    Box(
                        Modifier
                            .size(28.dp)
                            .clip(RoundedCornerShape(6.dp))
                            .background(if (on) (if (t.current) Color.Black else look.paintB) else Color.Transparent)
                            .border(1.dp, if (t.current) Color(0x66000000) else BorderStrong, RoundedCornerShape(6.dp))
                            .clickable { model.act(action, i) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(label, fontSize = 12.sp, color = if (on) (if (t.current) look.paintA else Color.Black) else if (t.current) Color.Black else look.textDim)
                    }
                }
            }
        }
        Box {
            RoundButton("+", size = 44.dp) { adding = true }
            androidx.compose.material3.DropdownMenu(expanded = adding, onDismissRequest = { adding = false }, modifier = Modifier.background(Popup)) {
                listOf("Guitar", "Bass", "Drums", "7-string guitar").forEachIndexed { k, name ->
                    androidx.compose.material3.DropdownMenuItem(text = { Text(name, color = look.text) }, onClick = {
                        adding = false
                        model.act("add-track", k)
                    })
                }
            }
        }
    }
}

/**
 * Playing: a seek bar across the width (letting go moves the playhead and
 * the cursor), the practice speed on the left (the speedometer back to
 * 100%), the transport in the middle with the play button at the centre,
 * and the sound on the right: the original game music or the SoundFont.
 * On a narrow screen the transport has a row of its own above the rest.
 */
@Composable
private fun Transport(model: Model) {
    val look = LocalLook.current
    val p = model.panel
    val f = model.frame
    var dragging by remember { mutableStateOf<Float?>(null) }
    Column(Modifier.fillMaxWidth().background(Color(0x66000000)).padding(horizontal = 12.dp, vertical = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(f.position, color = look.text, fontSize = 13.sp, modifier = Modifier.weight(1f))
            Text(f.time + if (p.speedText != "100%") " at ${p.speedText}" else "", color = look.textDim, fontSize = 13.sp)
        }
        Slider(
            value = dragging ?: f.progress,
            onValueChange = { dragging = it },
            onValueChangeFinished = {
                dragging?.let { model.seek(it) }
                dragging = null
            },
            colors = SliderDefaults.colors(thumbColor = look.paintB, activeTrackColor = look.paintB, inactiveTrackColor = Color(0x22FFFFFF)),
            modifier = Modifier.fillMaxWidth().height(28.dp),
        )
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val speed: @Composable () -> Unit = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                    IconButton(Icons.speedLine, active = p.speedText != "100%", size = 38.dp, iconSize = 20.dp) { model.act("speed-reset") }
                    IconButton(Icons.minus, size = 32.dp, iconSize = 14.dp) { model.act("speed-step", -1) }
                    Choice(model.speeds, p.speed, p.speedText, modifier = Modifier.width(84.dp)) { model.act("speed", it) }
                    IconButton(Icons.plus, size = 32.dp, iconSize = 14.dp) { model.act("speed-step", 1) }
                }
            }
            val transport: @Composable () -> Unit = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                    IconButton(Icons.metronomeLine, active = p.metronome, size = 40.dp) { model.act("metronome") }
                    IconButton(Icons.countLine, active = p.countIn, size = 40.dp) { model.act("count-in") }
                    IconButton(solid = Icons.stopSolid, size = 40.dp) { model.act("stop") }
                    IconButton(solid = Icons.prevSolid, size = 40.dp) {
                        model.act("prev-bar")
                        model.act("seek-cursor")
                    }
                    IconButton(solid = if (f.state.toInt() != 0) Icons.pauseSolid else Icons.playSolid, big = true, size = 52.dp, iconSize = 26.dp) { model.act("play-pause") }
                    IconButton(solid = Icons.nextSolid, size = 40.dp) {
                        model.act("next-bar")
                        model.act("seek-cursor")
                    }
                    IconButton(Icons.loopLine, active = p.looping, size = 40.dp) { model.act("loop") }
                    IconButton(Icons.eyeLine, Icons.eyeSolid, active = p.follow, size = 40.dp) { model.act("follow") }
                    // (One button more on its left than its right: this
                    // keeps the play button at the centre.)
                    Spacer(Modifier.width(42.dp))
                }
            }
            val sound: @Composable () -> Unit = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (p.hasOriginal) {
                        Choice(listOf("SoundFont", "Original", "Both"), p.sound, modifier = Modifier.width(110.dp)) { model.setSound(it) }
                    }
                    val fonts = remember(p.soundfont) { model.engine.soundfonts() }
                    if (fonts.isEmpty()) {
                        Text(p.soundfont, color = Warn, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.width(150.dp))
                    } else {
                        Choice(fonts, fonts.indexOf(p.soundfont), p.soundfont, modifier = Modifier.width(170.dp)) {
                            model.engine.pickSoundfont(it.toUInt())
                            model.refresh()
                        }
                    }
                }
            }
            if (maxWidth >= 900.dp) {
                Box(Modifier.fillMaxWidth().height(56.dp)) {
                    Box(Modifier.align(Alignment.CenterStart)) { speed() }
                    Box(Modifier.align(Alignment.Center)) { transport() }
                    Box(Modifier.align(Alignment.CenterEnd)) { sound() }
                }
            } else {
                Column {
                    Box(Modifier.fillMaxWidth().height(56.dp), contentAlignment = Alignment.Center) { transport() }
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        speed()
                        Spacer(Modifier.weight(1f))
                        Box(Modifier.horizontalScroll(rememberScrollState())) { sound() }
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsDialog(model: Model, host: Host, onClose: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    val fonts = remember(p.soundfont) { model.engine.soundfonts() }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Popup,
        title = { Text("Settings", color = look.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("SOUNDFONT", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
                Text(p.soundfont, color = if (p.hasSoundfont) look.text else Warn, fontSize = 14.sp)
                if (fonts.isNotEmpty()) {
                    Choice(fonts, fonts.indexOf(p.soundfont), modifier = Modifier.fillMaxWidth()) { model.engine.pickSoundfont(it.toUInt()); model.refresh() }
                }
                ToolButton("Add a SoundFont (SF2)…", modifier = Modifier.fillMaxWidth()) { host.chooseSoundfont() }
                ToolButton("Hear notes as they are typed", active = p.audition, modifier = Modifier.fillMaxWidth()) { model.act("audition") }
                Text("THEME", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
                for (row in Looks.chunked(3)) {
                    ButtonRow {
                        for (l in row) ToolButton(l.name, active = l.name == p.theme, modifier = Modifier.weight(1f)) { model.act("theme", 0, l.name) }
                    }
                }
                Text("TAB ZOOM", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
                Stepper("${p.tabScale}%") { model.act("tab-scale", (p.tabScale + it * 10).coerceIn(50, 250)) }
                ToolButton("Dark pages (printing stays white)", active = p.darkPages, modifier = Modifier.fillMaxWidth()) { model.act("dark-pages", if (p.darkPages) 0 else 1) }
                Text("PAPER (PAGE VIEW)", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
                ButtonRow {
                    ToolButton("A4", active = p.paper == 0, modifier = Modifier.weight(1f)) { model.act("paper", 0) }
                    ToolButton("Letter", active = p.paper == 1, modifier = Modifier.weight(1f)) { model.act("paper", 1) }
                }
                LibraryFolders(model, host)
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("Done", color = look.accent) } },
    )
}

/**
 * The folders the file browser switches between, in order (the arrows
 * move them); the one with the house is where it starts.
 */
@Composable
private fun LibraryFolders(model: Model, host: Host) {
    val look = LocalLook.current
    val engine = model.engine
    Text("FILE BROWSER FOLDERS", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
    Text(
        "Folders the file browser switches between, in this order (the arrows move them). The one with the house is where it starts.",
        color = TextFaint,
        fontSize = 12.sp,
    )
    model.library.forEachIndexed { i, d ->
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            IconButton(Icons.homeLine, active = d.home, size = 36.dp, iconSize = 18.dp) {
                engine.librarySetHome(i.toUInt())
                model.refreshLibrary()
            }
            Column(Modifier.weight(1f)) {
                Text(d.label, color = look.text, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(d.path, color = TextFaint, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            IconButton(Icons.chevronUp, enabled = i > 0, size = 32.dp, iconSize = 16.dp) {
                engine.libraryMove(i.toUInt(), -1)
                model.refreshLibrary()
            }
            IconButton(Icons.chevronDown, enabled = i < model.library.size - 1, size = 32.dp, iconSize = 16.dp) {
                engine.libraryMove(i.toUInt(), 1)
                model.refreshLibrary()
            }
            IconButton(Icons.close, size = 32.dp, iconSize = 16.dp) {
                engine.libraryRemove(i.toUInt())
                model.refreshLibrary()
            }
        }
    }
    if (model.library.isEmpty()) Text("None yet: the browser starts in your shared storage.", color = TextFaint, fontSize = 12.sp)
    Field("", "Add a folder: /storage/emulated/0/Tabs", Modifier.fillMaxWidth()) {
        if (it.isNotBlank()) {
            if (engine.libraryAdd(it.trim())) model.refreshLibrary() else model.toast = "${it.trim()} isn't a folder"
        }
    }
    ToolButton("Add a folder…", modifier = Modifier.fillMaxWidth()) { host.chooseLibraryFolder() }
}

@Composable
private fun DetailsDialog(model: Model, onClose: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Popup,
        title = { Text("The song", color = look.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for ((label, field, value) in listOf(
                    Triple("Title", "title", p.songTitle),
                    Triple("Artist", "artist", p.artist),
                    Triple("Album", "album", p.album),
                    Triple("Music by", "music", p.music),
                    Triple("Words by", "words", p.words),
                    Triple("Tab by", "tab-by", p.tabBy),
                    Triple("Copyright", "copyright", p.copyright),
                )) {
                    Label(label)
                    Field(value, modifier = Modifier.fillMaxWidth()) { model.act("info", 0, "$field=$it") }
                }
                if (p.format.isNotEmpty()) Text("Read from: ${p.format}", color = TextFaint, fontSize = 12.sp)
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("Done", color = look.accent) } },
    )
}
