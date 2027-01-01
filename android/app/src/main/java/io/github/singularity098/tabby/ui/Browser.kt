package io.github.singularity098.tabby.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.singularity098.tabby.core.FileEntry
import io.github.singularity098.tabby.core.FolderList
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** The most search results listed. */
private const val SEARCH_LIMIT = 2000u

/** Whether `name` holds every word of `query` (case aside). */
private fun matches(name: String, query: String): Boolean =
    query.split(' ').filter { it.isNotBlank() }.all { name.contains(it, ignoreCase = true) }

/** Ctrl+F on a keyboard: the browser is opened and its search box typed in. */
object Find {
    var wanted by mutableStateOf(false)
}

/**
 * The file browser, as on the desktop and in Chippy: the folders set in
 * Settings (one tap apart), the folder shown with its path, a filter, a
 * search through every folder below it, and what's there that Tabby reads.
 * A tab file opens; a MIDI file or chiptune is imported; an archive (zip,
 * 7z, RAR) is gone into like a folder, and so is a file holding several
 * tunes (an NSF), listing them: a tap imports one, and another tap
 * switches to another without asking (unless the song was changed).
 */
@Composable
fun BrowserPanel(model: Model, host: Host, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val engine = model.engine
    // Shut and opened again, the search is cleared: to the folder of what it
    // opened, and that file, once listed.
    var showFile by remember { mutableStateOf(model.foundOpen.also { model.foundOpen = null }) }
    var path by remember {
        mutableStateOf(model.browseTo ?: showFile?.substringBeforeLast('/') ?: engine.browserStart(host.storageRoot()))
    }
    // Sent into a file of tunes (opened): it is shown.
    LaunchedEffect(model.browseTo) {
        model.browseTo?.let {
            path = it
            model.browseTo = null
        }
    }
    // (A document opened is copied into the app's own files, which it can
    // read: a file of tunes opened that way is listed all the same.)
    if (!host.hasFileAccess() && !path.startsWith(host.privateRoot() + "/")) {
        // (Nothing to search yet.)
        LaunchedEffect(Find.wanted) { Find.wanted = false }
        Column(modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Header(onClose = onClose)
            Text(
                "To browse your folders, Tabby needs “All files access” (as Chippy does). " +
                    "Without it, Open and Import still pick files one at a time.",
                color = look.textDim,
                fontSize = 14.sp,
            )
            ToolButton("Allow all files access…", modifier = Modifier.fillMaxWidth()) { host.askFileAccess() }
        }
        return
    }
    var folder by remember { mutableStateOf<FolderList?>(null) }
    var serial by remember { mutableStateOf(0) }
    // The one box searches, or (by the button beside search's) narrows what
    // is listed.
    var filtering by remember { mutableStateOf(false) }
    var filter by remember { mutableStateOf("") }
    var search by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<FileEntry>?>(null) }
    var searching by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    // Ctrl+F: home, ready for a search of it (the search box takes it next).
    // What is typed while the folder is read stays.
    var finding by remember { mutableStateOf(false) }

    // Back (the system's, or a mouse's button) goes back through the folders
    // shown since the browser was opened, then closes it.
    val openedAt = remember { model.historyPos }
    LaunchedEffect(path) { model.visit(path) }
    BackHandler(enabled = model.historyPos > openedAt) { model.travel(-1)?.let { path = it } }
    LaunchedEffect(path, serial) {
        // (Another folder gone to: that is where one is now.)
        model.foundOpen = null
        folder = withContext(Dispatchers.IO) { engine.listFolder(path) }
        if (!finding) search = ""
        finding = false
        results = null
        filter = ""
        filtering = false
        val at = folder?.entries?.indexOfFirst { it.path == showFile } ?: -1
        showFile = null
        list.scrollToItem((at - 2).coerceAtLeast(0))
    }
    LaunchedEffect(Find.wanted) {
        if (!Find.wanted) return@LaunchedEffect
        model.foundOpen = null
        val home = engine.browserHome(host.storageRoot())
        search = ""
        filter = ""
        if (home != path) {
            finding = true
            path = home
        }
    }
    LaunchedEffect(search, path) {
        engine.stopSearch()
        val q = search.trim()
        if (q.isEmpty()) {
            results = null
            searching = false
            // Cleared: to the folder of the file it opened.
            model.foundOpen?.let { file ->
                model.foundOpen = null
                val dir = file.substringBeforeLast('/')
                showFile = file
                if (dir == path) serial++ else path = dir
            }
            return@LaunchedEffect
        }
        delay(300)
        searching = true
        results = emptyList()
        results = withContext(Dispatchers.IO) { engine.search(path, q, SEARCH_LIMIT) }
        searching = false
    }

    val all = results ?: folder?.entries.orEmpty()
    val shown = all.filter { filter.isBlank() || matches(it.name, filter) }
    Column(modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Header(
            onClose = onClose,
            onBack = if (model.historyPos > 0) ({ model.travel(-1)?.let { path = it } }) else null,
            onForward = if (model.canGoForward) ({ model.travel(1)?.let { path = it } }) else null,
            onUp = if (folder?.canUp == true) ({ folder?.crumbs?.dropLast(1)?.lastOrNull()?.let { path = it.path } }) else null,
            onRefresh = { serial++ },
            onHome = { path = engine.browserHome(host.storageRoot()) },
        )
        // The folders set in Settings.
        if (model.library.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (d in model.library) {
                    val here = path == d.path || path.startsWith(d.path + "/")
                    val shape = RoundedCornerShape(15.dp)
                    Box(
                        Modifier
                            .height(30.dp)
                            .clip(shape)
                            .then(if (here) Modifier.background(look.paintHorizontal) else Modifier.background(Surface2).border(1.dp, Border, shape))
                            .clickable { path = d.path }
                            .padding(horizontal = 12.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        // The one the browser starts in has the house.
                        val ink = if (here) Color.Black else look.text
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            if (d.home) SvgIcon(Icons.homeLine, tint = ink, size = 15.dp)
                            Text(d.label, color = ink, fontSize = 13.sp)
                        }
                    }
                }
            }
        }
        // The path, each level a tap away.
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(8.dp))
                .background(Surface2)
                .border(1.dp, BorderStrong, RoundedCornerShape(8.dp))
                .horizontalScroll(rememberScrollState(), reverseScrolling = true)
                .padding(horizontal = 8.dp, vertical = 6.dp),
        ) {
            // Below the shared storage, it is `~` (as home is in a shell).
            val all = folder?.crumbs.orEmpty()
            val root = host.storageRoot()
            val from = all.indexOfFirst { it.path == root }.coerceAtLeast(0)
            all.drop(from).forEachIndexed { i, c ->
                if (i > if (from > 0) 0 else 1) Text("/", color = TextFaint, fontSize = 13.sp)
                val last = i == all.size - from - 1
                Text(
                    if (from > 0 && i == 0) "~" else c.label,
                    color = if (last) look.text else look.textDim,
                    fontSize = 13.sp,
                    modifier = Modifier.clickable { path = c.path }.padding(horizontal = 4.dp),
                )
            }
        }
        // What a search looks through: the archive one is inside of, else the
        // folder set in Settings (none: below the one shown).
        val place = folder?.archive?.takeIf { it.isNotEmpty() }
            ?: model.library
                .filter { path == it.path || path.startsWith(it.path.trimEnd('/') + "/") }
                .maxByOrNull { it.path.length }
                ?.label
        SearchBox(
            value = if (filtering) filter else search,
            placeholder = when {
                filtering && results != null -> "Filter the results"
                filtering -> "Filter this folder"
                place == null -> "Search below this folder"
                else -> "Search $place"
            },
            filtering = filtering,
            onMode = {
                // (The filter doesn't stay on unseen.)
                if (!it) filter = ""
                filtering = it
            },
        ) { if (filtering) filter = it else search = it }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(state = list, modifier = Modifier.fillMaxSize()) {
                items(shown, key = { "${it.path}#${it.sub}" }) { e ->
                    val current = when (e.kind.toInt()) {
                        4 -> e.path == model.panel.imported && e.sub == model.panel.importedSub
                        else -> e.path == model.panel.opened
                    }
                    FileRow(e, current) {
                        // (Not a folder or an archive, which are gone into.)
                        if (results != null && e.kind.toInt() != 0 && e.kind.toInt() != 3) model.foundOpen = e.path
                        open(e, current, model, host) {
                            // (A search can find the folder shown: that only
                            // ends the search.)
                            if (it == path) search = "" else path = it
                        }
                    }
                }
            }
            if (shown.isEmpty()) {
                Text(
                    when {
                        results != null -> if (searching) "Searching…" else if (place == null) "Nothing found below this folder" else "Nothing found in $place"
                        filter.isNotBlank() -> "Nothing matches “$filter”"
                        else -> "No tab files, MIDI files, chiptunes or archives here"
                    },
                    color = TextFaint,
                    fontSize = 13.sp,
                    modifier = Modifier.align(Alignment.Center).padding(16.dp),
                )
            }
        }
        Text(
            if (results != null) "${if (searching) "Searching… " else ""}${all.size} found for “${search.trim()}”" else folder?.status.orEmpty(),
            color = TextFaint,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

private fun open(e: FileEntry, current: Boolean, model: Model, host: Host, go: (String) -> Unit) {
    when (e.kind.toInt()) {
        // A folder, or an archive gone into as one.
        0, 3 -> go(e.path)
        // One of a file's tunes: imported (unless it is the one open,
        // unchanged). Unchanged, the song open isn't asked about.
        4 -> if (model.panel.dirty || !current) model.guard { host.importTune(e.path, e.sub) }
        // A MIDI file or chiptune: imported, or (holding several tunes)
        // gone into; it asks about changes itself.
        2 -> host.openPath(e.path)
        else -> model.guard { host.openPath(e.path) }
    }
}

@Composable
private fun Header(
    onClose: () -> Unit,
    onBack: (() -> Unit)? = null,
    onForward: (() -> Unit)? = null,
    onUp: (() -> Unit)? = null,
    onRefresh: (() -> Unit)? = null,
    onHome: (() -> Unit)? = null,
) {
    val look = LocalLook.current
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        SvgIcon(Icons.folderLine, tint = look.paintB, size = 20.dp)
        Text("Files", color = look.text, fontSize = 16.sp, modifier = Modifier.padding(start = 6.dp).weight(1f))
        IconButton(Icons.chevronLeft, size = 36.dp, iconSize = 18.dp) { onClose() }
    }
    // (Nothing to go through without access to the files.)
    if (onRefresh == null) return
    Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        IconButton(Icons.backLine, size = 36.dp, iconSize = 18.dp, enabled = onBack != null) { onBack?.invoke() }
        IconButton(Icons.forwardLine, size = 36.dp, iconSize = 18.dp, enabled = onForward != null) { onForward?.invoke() }
        IconButton(Icons.upLine, size = 36.dp, iconSize = 18.dp, enabled = onUp != null) { onUp?.invoke() }
        IconButton(Icons.refreshLine, size = 36.dp, iconSize = 18.dp) { onRefresh() }
        if (onHome != null) IconButton(Icons.homeLine, size = 36.dp, iconSize = 18.dp) { onHome() }
    }
}

/**
 * The one-line box to search or filter by: a button for each side by side at
 * its left (the one in use lit), and one that empties it. A tap in a box left
 * empty searches.
 */
@Composable
private fun SearchBox(
    value: String,
    placeholder: String,
    filtering: Boolean,
    onMode: (filter: Boolean) -> Unit,
    onChange: (String) -> Unit,
) {
    val look = LocalLook.current
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val field = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    // Ctrl+F: to searching, and typing.
    LaunchedEffect(Find.wanted) {
        if (!Find.wanted) return@LaunchedEffect
        onMode(false)
        // (Once the box is searching again, and laid out.)
        withFrameNanos { }
        field.requestFocus()
        keyboard?.show()
        Find.wanted = false
    }
    // Left empty (also by going to another folder), it searches again.
    LaunchedEffect(focused, value) {
        if (!focused && filtering && value.isEmpty()) onMode(false)
    }

    @Composable
    fun ModeButton(filter: Boolean) {
        Box(
            Modifier
                .size(36.dp)
                .clip(RoundedCornerShape(8.dp))
                .clickable(onClickLabel = if (filter) "Filter what is listed" else "Search") {
                    onMode(filter)
                    field.requestFocus()
                    keyboard?.show()
                },
            contentAlignment = Alignment.Center,
        ) {
            SvgIcon(
                if (filter) Icons.filterLine else Icons.searchLine,
                tint = if (filter == filtering) look.paintB else look.textDim,
                size = 18.dp,
            )
        }
    }

    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        singleLine = true,
        leadingIcon = {
            Row(Modifier.padding(start = 4.dp)) {
                ModeButton(filter = false)
                ModeButton(filter = true)
            }
        },
        trailingIcon = if (value.isNotEmpty()) ({ IconButton(Icons.close, size = 32.dp, iconSize = 16.dp) { onChange("") } }) else null,
        placeholder = { Text(placeholder, color = TextFaint, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        textStyle = TextStyle(color = look.text, fontSize = 14.sp),
        keyboardOptions = KeyboardOptions(imeAction = if (filtering) ImeAction.Done else ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }, onDone = { focus.clearFocus() }),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = look.paintB,
            unfocusedBorderColor = BorderStrong,
            cursorColor = look.paintB,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .focusRequester(field)
            .onFocusChanged { focused = it.isFocused },
    )
}

@Composable
private fun FileRow(e: FileEntry, current: Boolean, onClick: () -> Unit) {
    val look = LocalLook.current
    val kind = e.kind.toInt()
    Row(
        Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(RoundedCornerShape(8.dp))
            .then(if (current) Modifier.background(Color(0x1CFFFFFF)) else Modifier)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        SvgIcon(
            line = when (kind) {
                0 -> Icons.folderLine
                3 -> Icons.archiveLine
                1 -> Icons.guitarLine
                4 -> Icons.noteLine
                else -> Icons.chipLine
            },
            solid = when (kind) {
                2 -> Icons.chipSolid
                4 -> Icons.noteSolid
                else -> ""
            },
            tint = when (kind) {
                0, 3 -> look.paintA
                1 -> look.paintB
                else -> look.paintC
            },
            size = 20.dp,
            weight = 1.6f,
        )
        Text(e.name, color = if (current) look.paintA else look.text, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (e.detail.isNotEmpty()) {
            Text(e.detail, color = TextFaint, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(0.6f, fill = false))
        }
    }
}
