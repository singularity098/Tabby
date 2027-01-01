package io.github.singularity098.tabby.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** What only the activity can do: pick and write documents, and files. */
interface Host {
    fun newSong()
    fun openFile()
    fun importFile()
    /** Saves (asking where, if it isn't in a file yet), and once saved does `then`. */
    fun save(then: () -> Unit = {})
    fun saveAs(ext: String)
    /** Adds one SoundFont file (copied into the app's own folder). */
    fun chooseSoundfont()
    /** Picks the folder the SoundFonts are taken from (in the system's picker). */
    fun chooseSoundfontFolder()
    /** Takes the SoundFonts from the folder at `path`. */
    fun setSoundfontFolder(path: String)
    /**
     * Opens (a tab file) or imports (anything else) a file by its path,
     * asking first about the song's changes; a file holding several tunes
     * is gone into in the file browser instead, to pick one.
     */
    fun openPath(path: String)
    /** Imports tune `sub` (a browser entry's) of the file at `path`. */
    fun importTune(path: String, sub: Long)
    /** The app's own files (copies of documents opened): readable without "All files access". */
    fun privateRoot(): String
    /** Whether the file browser may read folders ("All files access"). */
    fun hasFileAccess(): Boolean
    fun askFileAccess()
    /** The device's shared storage, where browsing starts. */
    fun storageRoot(): String
    /** Picks a folder to add to the browser's (in the system's picker). */
    fun chooseLibraryFolder()
}

/**
 * Tabby's screen, in Chippy's style: the title bar (the file browser's
 * button at its left, Settings' at its right: each panel swipes in from its
 * edge), the tracks, the edit banner that scrolls sideways, the tab, and
 * the transport along the bottom.
 */
@Composable
fun TabbyRoot(model: Model, host: Host) {
    val look = LocalLook.current
    var settings by remember { mutableStateOf(false) }
    var details by remember { mutableStateOf(false) }
    var trackDialog by remember { mutableStateOf(false) }
    var saveAs by remember { mutableStateOf(false) }
    var browserOpen by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        while (true) {
            withFrameNanos { }
            model.onFrame()
            delay(30)
        }
    }
    // A file of tunes opened: the browser opens in it, to pick one.
    LaunchedEffect(model.browseTo) {
        if (model.browseTo != null) {
            browserOpen = true
            settings = false
        }
    }
    // Ctrl+F: the browser's search box takes it from there.
    LaunchedEffect(Find.wanted) {
        if (Find.wanted) {
            browserOpen = true
            settings = false
        }
    }
    LaunchedEffect(model.toast) {
        if (model.toast != null) {
            delay(3000)
            model.toast = null
        }
    }

    Box(Modifier.fillMaxSize().leavesTyping().background(TabbyBackground).safeDrawingPadding()) {
        Column(Modifier.fillMaxSize()) {
            TopBar(
                model,
                host,
                browserOpen = browserOpen,
                onSaveAs = { saveAs = true },
                onFiles = { browserOpen = !browserOpen; if (browserOpen) settings = false },
                onSettings = { settings = !settings; if (settings) browserOpen = false },
            )
            // The panels slide in over everything below the title bar, the
            // transport too, nearly as wide as the screen.
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                Column(Modifier.fillMaxSize()) {
                    TrackBar(model)
                    EditBanner(
                        model,
                        onTrack = { trackDialog = true },
                        onSong = { details = true },
                        modifier = Modifier.padding(horizontal = 10.dp),
                    )
                    // The fretboard (hidden at first), over the tab.
                    val board = model.board
                    if (model.fretShown && board != null) {
                        FretboardView(board, Modifier.padding(start = 10.dp, end = 10.dp, top = 8.dp))
                    }
                    Box(
                        Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .padding(10.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Surface)
                            .border(1.dp, Border, RoundedCornerShape(12.dp)),
                    ) {
                        TabCanvas(model, Modifier.fillMaxSize())
                    }
                    Transport(model)
                }
                val panelWidth = maxOf(maxWidth - 36.dp, minOf(maxWidth, 280.dp))
                // The file browser, from the left edge.
                SideDrawer(
                    open = browserOpen,
                    onOpenChange = { browserOpen = it; if (it) settings = false },
                    right = false,
                    width = panelWidth,
                ) {
                    Box(
                        Modifier
                            .fillMaxSize()
                            .clip(RoundedCornerShape(topEnd = 16.dp, bottomEnd = 16.dp))
                            .background(Popup),
                    ) {
                        BrowserPanel(model, host, modifier = Modifier.fillMaxSize())
                    }
                }
                // Settings, from the right edge.
                SideDrawer(
                    open = settings,
                    onOpenChange = { settings = it; if (it) browserOpen = false },
                    right = true,
                    width = panelWidth,
                ) {
                    Box(
                        Modifier
                            .fillMaxSize()
                            .clip(RoundedCornerShape(topStart = 16.dp, bottomStart = 16.dp))
                            .background(Popup)
                            .padding(14.dp),
                    ) {
                        SettingsPanel(model, host, onClose = { settings = false })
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
                        // Then on with what was asked for, once it is saved.
                        model.pending = null
                        host.save(action)
                    }) { Text("Save", color = look.accent) }
                }
            },
        )
    }
    if (trackDialog) TrackDialog(model) { trackDialog = false }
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
}

@Composable
private fun TopBar(model: Model, host: Host, browserOpen: Boolean, onSaveAs: () -> Unit, onFiles: () -> Unit, onSettings: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    Row(
        Modifier.fillMaxWidth().height(50.dp).background(Color(0x66000000)).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        // The file browser, from the left.
        IconButton(
            if (browserOpen) Icons.panelCloseLine else Icons.panelLine,
            Icons.panelSolid,
            size = 40.dp,
            iconSize = 22.dp,
        ) { onFiles() }
        Text(
            p.title,
            color = look.textDim,
            fontSize = 14.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(horizontal = 6.dp),
        )
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            TopButton("New") { host.newSong() }
            TopButton("Open") { host.openFile() }
            TopButton("Import") { host.importFile() }
            TopButton("Save") { host.save() }
            TopButton("Save as") { onSaveAs() }
        }
        // Settings, from the right.
        IconButton(Icons.slidersLine, size = 40.dp, iconSize = 22.dp) { onSettings() }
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
        Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 6.dp).horizontalScroll(rememberScrollState()),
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
 * the cursor), the transport in the middle with the play button at the
 * centre, and, along the bottom, the metronome and the practice speed (the
 * speedometer back to 100%, the list to set it) on the left and the sound
 * on the right: the original game music or the SoundFont. On a narrow
 * screen the transport has a row of its own above the rest.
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
                    IconButton(Icons.fretboardLine, Icons.fretboardSolid, active = model.fretShown, enabled = model.board != null, size = 40.dp) { model.fretShown = !model.fretShown }
                    IconButton(Icons.metronomeLine, active = p.metronome, size = 40.dp) { model.act("metronome") }
                    IconButton(Icons.speedLine, active = p.speedText != "100%", size = 38.dp, iconSize = 20.dp) { model.act("speed-reset") }
                    Choice(model.speeds, p.speed, p.speedText, modifier = Modifier.width(68.dp)) { model.act("speed", it) }
                }
            }
            // Three buttons each side of play, so it is at the centre.
            val transport: @Composable () -> Unit = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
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
                    IconButton(Icons.followLine, Icons.followSolid, active = p.follow, size = 40.dp) { model.act("follow") }
                }
            }
            val sound: @Composable () -> Unit = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (p.hasOriginal) {
                        Choice(listOf("SoundFont", "Original", "Both"), p.sound, modifier = Modifier.width(110.dp)) { model.setSound(it) }
                    }
                    val fonts = remember(p.soundfont, model.soundfontTick) { model.engine.soundfonts() }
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
            if (maxWidth >= 780.dp) {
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

/**
 * `path` for showing, with the device's shared storage (where the file
 * browser starts: the user's own files) written `~`, as a shell writes home.
 */
fun tilde(path: String, home: String): String = when {
    home.isEmpty() -> path
    path == home -> "~"
    path.startsWith("$home/") -> "~" + path.substring(home.length)
    else -> path
}

/** A path typed with `~` (see [tilde]) made whole. */
fun untilde(text: String, home: String): String {
    val t = text.trim()
    return when {
        t == "~" -> home
        t.startsWith("~/") -> home + t.substring(1)
        else -> t
    }
}

/** Settings, in the panel from the right edge. */
@Composable
private fun SettingsPanel(model: Model, host: Host, onClose: () -> Unit) {
    val look = LocalLook.current
    val p = model.panel
    val engine = model.engine
    val fonts = remember(p.soundfont, model.soundfontTick) { engine.soundfonts() }
    val folder = remember(model.soundfontTick) { engine.soundfontDir() }
    Column(Modifier.fillMaxSize()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Settings", color = look.text, fontSize = 20.sp, modifier = Modifier.weight(1f))
            IconButton(Icons.close, size = 36.dp, iconSize = 18.dp) { onClose() }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("SOUNDFONT", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
            Text(p.soundfont, color = if (p.hasSoundfont) look.text else Warn, fontSize = 14.sp)
            if (fonts.isNotEmpty()) {
                Choice(fonts, fonts.indexOf(p.soundfont), modifier = Modifier.fillMaxWidth()) { engine.pickSoundfont(it.toUInt()); model.refresh() }
            }
            Text(
                "Every SF2 file in this folder can be chosen above:",
                color = TextFaint,
                fontSize = 12.sp,
            )
            val root = host.storageRoot()
            Field(tilde(folder, root), "Folder: ~/SoundFonts", Modifier.fillMaxWidth()) {
                val dir = untilde(it, root)
                if (dir.isNotBlank() && dir != folder) host.setSoundfontFolder(dir)
            }
            ToolButton("Choose the SoundFont folder…", modifier = Modifier.fillMaxWidth()) { host.chooseSoundfontFolder() }
            if (!host.hasFileAccess()) {
                Text("Reading a folder needs “All files access” (the file browser asks for it).", color = Warn, fontSize = 12.sp)
            }
            ToolButton("Add one SoundFont file (SF2)…", modifier = Modifier.fillMaxWidth()) { host.chooseSoundfont() }
            ToolButton("Hear notes as they are typed", active = p.audition, modifier = Modifier.fillMaxWidth()) { model.act("audition") }
            ToolButton("Reopen the last song at start-up", active = p.reopenLast, modifier = Modifier.fillMaxWidth()) { model.act("reopen-last") }
            Text("THEME", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
            for (row in Looks.chunked(3)) {
                ButtonRow {
                    for (l in row) ToolButton(l.name, active = l.name == p.theme, modifier = Modifier.weight(1f)) { model.act("theme", 0, l.name) }
                }
            }
            Text("VIEW", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
            ButtonRow {
                ToolButton("Screen", active = p.viewMode == 0, modifier = Modifier.weight(1f)) { model.act("view-mode", 0) }
                ToolButton("Pages", active = p.viewMode == 1, modifier = Modifier.weight(1f)) { model.act("view-mode", 1) }
            }
            Text("Screen: rows as wide as the screen. Pages: the song on pages, with its title, as it prints.", color = TextFaint, fontSize = 12.sp)
            ButtonRow {
                for ((i, name) in listOf("Staff and tab", "Tab only", "Staff only").withIndex()) {
                    ToolButton(name, active = p.notation == i, modifier = Modifier.weight(1f)) { model.act("notation", i) }
                }
            }
            ToolButton("Dark pages (printing stays white)", active = p.darkPages, modifier = Modifier.fillMaxWidth()) { model.act("dark-pages", if (p.darkPages) 0 else 1) }
            Text("TAB ZOOM", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
            Stepper("${p.tabScale}%") { model.act("tab-scale", (p.tabScale + it * 10).coerceIn(50, 250)) }
            Text("PAPER (PAGE VIEW)", color = look.textDim, fontSize = 13.sp, letterSpacing = 1.5.sp)
            ButtonRow {
                ToolButton("A4", active = p.paper == 0, modifier = Modifier.weight(1f)) { model.act("paper", 0) }
                ToolButton("Letter", active = p.paper == 1, modifier = Modifier.weight(1f)) { model.act("paper", 1) }
            }
            LibraryFolders(model, host)
            var about by remember { mutableStateOf(false) }
            ToolButton("About Tabby", modifier = Modifier.align(Alignment.CenterHorizontally)) { about = true }
            if (about) AboutDialog { about = false }
        }
    }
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
                Text(tilde(d.path, host.storageRoot()), color = TextFaint, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
    // (One that isn't a folder stays typed, to put right.)
    var adding by remember { mutableStateOf("") }
    Field(adding, "Add a folder: ~/Tabs", Modifier.fillMaxWidth()) {
        adding = it
        if (it.isNotBlank()) {
            if (engine.libraryAdd(untilde(it, host.storageRoot()))) {
                adding = ""
                model.refreshLibrary()
            } else {
                model.toast = "${it.trim()} isn't a folder"
            }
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
                    Field(value, modifier = Modifier.fillMaxWidth()) { if (it != value) model.act("info", 0, "$field=$it") }
                }
                if (p.format.isNotEmpty()) Text("Read from: ${p.format}", color = TextFaint, fontSize = 12.sp)
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("Done", color = look.accent) } },
    )
}
