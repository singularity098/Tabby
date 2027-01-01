package io.github.singularity098.tabby

import android.content.Intent
import android.net.Uri
import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.provider.OpenableColumns
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import io.github.singularity098.tabby.ui.Find
import io.github.singularity098.tabby.ui.Host
import io.github.singularity098.tabby.ui.Model
import io.github.singularity098.tabby.ui.TabbyRoot
import io.github.singularity098.tabby.ui.TabbyTheme
import io.github.singularity098.tabby.ui.lookNamed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Tabby's one activity: the Compose UI over the engine (which lives in
 * [TabbyApplication]), and what needs an activity: picking documents to
 * open, import and save to, and SoundFonts.
 *
 * Android hands out documents, not paths: a file opened is copied into
 * the cache under its own name and opened from there, and saving writes
 * the song's bytes back to the document (and to that copy). Which document
 * the last song's copy is of is kept, to reopen it at the next start.
 *
 * Changes not saved when Android ends the app are the engine's to keep (as
 * the app goes to the background, and as they are made) and bring back.
 */
class MainActivity : ComponentActivity(), Host {
    private val app get() = application as TabbyApplication
    private val engine get() = app.engine
    private lateinit var model: Model

    private var saveExt = "gp5"
    /** What waits for the song to be saved somewhere (see [save]). */
    private var afterSave: () -> Unit = {}
    /** Counts what was asked to be opened: the last asked for is the one opened. */
    private var asked = 0

    private val openDoc = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) open(uri, import = false)
    }
    private val importDoc = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) open(uri, import = true)
    }
    private val createDoc = registerForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val then = afterSave
        afterSave = {}
        if (uri != null) saveIn(uri, then)
    }
    private val libraryTree = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri == null) return@registerForActivityResult
        val path = Folders.pathFor(uri)
        if (path != null && engine.libraryAdd(path)) {
            model.refreshLibrary()
        } else {
            model.toast = "That folder isn't on the device's storage: choose one there"
        }
    }
    private val soundfontTree = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri == null) return@registerForActivityResult
        val path = Folders.pathFor(uri)
        if (path != null) {
            setSoundfontFolder(path)
        } else {
            model.toast = "That folder isn't on the device's storage: choose one there"
        }
    }
    private val readPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { model.refresh() }
    private val soundfontDoc = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch {
            val name = fileName(nameOf(uri), "SoundFont.sf2")
            val dir = File(filesDir, "soundfonts").apply { mkdirs() }
            val dest = File(dir, name)
            model.busy = true
            val ok = withContext(Dispatchers.IO) { copyOf(uri, dest) }
            if (ok) {
                withContext(Dispatchers.IO) { engine.setSoundfont(dest.absolutePath) }
                model.soundfontsChanged()
            } else {
                model.toast = "Couldn't read the SoundFont"
            }
            model.busy = false
            model.refresh()
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_F && event.isCtrlPressed && event.action == KeyEvent.ACTION_DOWN) {
            Find.wanted = true
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        model = Model(engine)
        setContent {
            TabbyTheme(lookNamed(model.panel.theme)) {
                TabbyRoot(model, this)
            }
        }
        // (Started again after Android took the app away, the last song
        // comes back; with the app still there, its song is as it was.)
        val fresh = !app.started
        app.started = true
        // Changes that weren't saved come first; a file to open then asks
        // about them, as ever.
        val back = engine.broughtBack()
        if (back != null) {
            model.toast = back
            app.document = documentFor(engine.songPath())
        }
        val data = intent?.data.takeIf { savedInstanceState == null }
        if (data != null) model.guard { open(data, import = false) } else if (fresh && back == null) reopenLast()
    }

    /** The song open last time, back (if the setting says so). */
    private fun reopenLast() {
        val mine = ++asked
        lifecycleScope.launch {
            model.busy = true
            val last = lastDocument()
            val path = withContext(Dispatchers.IO) {
                // The document as it is now, in place of the copy (which may
                // have been cleared away with the cache).
                if (last != null && model.panel.reopenLast) copyOf(last.uri, File(last.path))
                if (mine == asked) runCatching { engine.reopenLast() }.getOrDefault("") else ""
            }
            model.busy = false
            if (path.isNotEmpty()) documentFor(engine.songPath())?.let { app.document = it }
            model.refresh()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.data?.let { uri -> model.guard { open(uri, import = false) } }
    }

    override fun onStop() {
        super.onStop()
        engine.pause()
    }

    // ------------------------------------------------------------- Host

    override fun newSong() = model.guard {
        asked++
        model.act("new")
    }

    override fun openFile() = model.guard { openDoc.launch(arrayOf("*/*")) }
    override fun importFile() = model.guard { importDoc.launch(arrayOf("*/*")) }
    override fun chooseSoundfont() = soundfontDoc.launch(arrayOf("*/*"))
    override fun chooseSoundfontFolder() = soundfontTree.launch(Folders.documentUriFor(engine.soundfontDir().ifEmpty { storageRoot() }))

    override fun setSoundfontFolder(path: String) {
        lifecycleScope.launch {
            model.busy = true
            // (Loading the SoundFont can take a moment.)
            val ok = withContext(Dispatchers.IO) { engine.setSoundfontDir(path) }
            model.busy = false
            if (!ok) {
                model.toast = "${io.github.singularity098.tabby.ui.tilde(path, storageRoot())} isn't a folder"
            } else if (engine.soundfonts().size <= 1) {
                // (Only the built-in one.)
                model.toast = "There are no SF2 files in that folder"
            }
            model.soundfontsChanged()
        }
    }

    override fun chooseLibraryFolder() = libraryTree.launch(Folders.documentUriFor(storageRoot()))
    override fun storageRoot(): String = Environment.getExternalStorageDirectory().absolutePath

    override fun hasFileAccess(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
        }

    override fun askFileAccess() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val i = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName"))
            runCatching { startActivity(i) }.onFailure {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            readPermission.launch(Manifest.permission.READ_EXTERNAL_STORAGE)
        }
    }

    /** Back from the system's settings (all files access): the browser asks again. */
    override fun onResume() {
        super.onResume()
        if (::model.isInitialized) model.refresh()
    }

    override fun openPath(path: String) {
        val file = File(path)
        val name = file.name
        when (engine.kindOf(name).toInt()) {
            2 -> lifecycleScope.launch {
                model.busy = true
                val list = withContext(Dispatchers.IO) { runCatching { engine.tunes(path) }.getOrDefault(emptyList()) }
                model.busy = false
                if (list.size > 1) {
                    showTunes(file, list.size)
                } else {
                    model.guard { importTune(file, -1L, engine.view().generation) }
                }
            }
            3 -> model.toast = "Tabby can't open $name"
            else -> lifecycleScope.launch {
                asked++
                model.busy = true
                val result = withContext(Dispatchers.IO) { runCatching { engine.openFile(path) } }
                val error = result.exceptionOrNull()
                model.busy = false
                if (error != null) {
                    model.toast = why(error) ?: "Couldn't open $name"
                } else if (engine.inArchive(path)) {
                    // Read from a copy: there's no writing back into an archive.
                    model.toast = "Opened from an archive: Save as to keep changes"
                } else if (engine.kindOf(name).toInt() == 0) {
                    // Saved back to the file itself.
                    app.document = SongDocument(Uri.fromFile(file), name, path)
                } else {
                    model.toast = "Will save as Guitar Pro 5 (Tabby can't write this format back)"
                }
                // A misnamed file: more worth knowing than the above.
                result.getOrNull()?.let { model.toast = it }
                model.refresh()
            }
        }
    }

    override fun save(then: () -> Unit) {
        // (The document of a song open before isn't this one's: a new song
        // must not go over it.)
        val to = app.document?.takeIf { it.path == engine.songPath() }
        if (to != null) {
            writeTo(to.uri, to.name, then)
        } else {
            pickDocument("gp5", then)
        }
    }

    override fun saveAs(ext: String) = pickDocument(ext) {}

    private fun pickDocument(ext: String, then: () -> Unit) {
        saveExt = ext
        afterSave = then
        createDoc.launch(engine.suggestedName(ext))
    }

    // ------------------------------------------------------------ files

    /** What went wrong, as the engine put it. */
    private fun why(e: Throwable): String? =
        (e as? io.github.singularity098.tabby.core.TabbyException.Failed)?.reason ?: e.message

    private fun nameOf(uri: Uri): String? {
        if (uri.scheme == "file") return uri.lastPathSegment
        return runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull()
    }

    /** A document's name as a file's: it is another app's word, so never a way out of the folder. */
    private fun fileName(name: String?, otherwise: String): String =
        File(name ?: "").name.takeIf { it.isNotBlank() && it != "." && it != ".." } ?: otherwise

    /** Copies a document to `file` (whole, or not at all). */
    private fun copyOf(uri: Uri, file: File): Boolean = runCatching {
        file.parentFile?.mkdirs()
        val part = File(file.path + ".part")
        try {
            contentResolver.openInputStream(uri)!!.use { i -> part.outputStream().use { i.copyTo(it) } }
            check(part.renameTo(file))
        } finally {
            part.delete()
        }
    }.isSuccess

    /** Where a copy of a document named `name` goes: a folder of its own, so the open song's stays. */
    private fun copyFor(name: String): File {
        var n = System.currentTimeMillis()
        while (File(cacheDir, "open/$n").exists()) n++
        return File(cacheDir, "open/$n/$name")
    }

    /** Clears away the copies of documents but `file`'s (the song's now). */
    private fun keepOnly(file: File) {
        File(cacheDir, "open").listFiles()?.filter { it != file.parentFile }?.forEach { it.deleteRecursively() }
    }

    /** The document the last song's copy is of. */
    private fun lastDocument(): SongDocument? {
        val p = getSharedPreferences("document", MODE_PRIVATE)
        val uri = p.getString("uri", null) ?: return null
        return SongDocument(Uri.parse(uri), p.getString("name", null) ?: return null, p.getString("path", null) ?: return null)
    }

    /**
     * Where the song reopened from the file `path` is saved: back to the
     * document it's a copy of, or to the file itself, as when opened from
     * the file browser. Null: nowhere yet (Save asks).
     */
    private fun documentFor(path: String): SongDocument? {
        val last = lastDocument()
        return when {
            path.isEmpty() -> null
            path == last?.path -> last.takeIf { canWrite(it.uri) }
            path.startsWith(cacheDir.absolutePath) -> null
            else -> SongDocument(Uri.fromFile(File(path)), File(path).name, path)
        }
    }

    /** The song is in this document now: saved to it, and reopened from it at the next start. */
    private fun songIsIn(d: SongDocument) {
        app.document = d
        if (d.uri.scheme != "file") {
            runCatching {
                contentResolver.takePersistableUriPermission(d.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            }
            getSharedPreferences("document", MODE_PRIVATE).edit()
                .putString("uri", d.uri.toString()).putString("name", d.name).putString("path", d.path).apply()
        }
    }

    private fun canWrite(uri: Uri): Boolean =
        uri.scheme == "file" || contentResolver.persistedUriPermissions.any { it.uri == uri && it.isWritePermission }

    /**
     * Does `action`, which replaces the song, unless something else has
     * been asked for since (`mine`); asking first if the song has been
     * changed since `was` (reading a document can take a while).
     */
    private fun replace(mine: Int, was: ULong, action: () -> Unit) {
        if (mine != asked) return
        if (engine.view().generation == was) action() else {
            model.refresh()
            model.guard(action)
        }
    }

    private fun open(uri: Uri, import: Boolean) {
        val mine = ++asked
        val was = engine.view().generation
        lifecycleScope.launch {
            val name = fileName(withContext(Dispatchers.IO) { nameOf(uri) }, "song")
            val kind = engine.kindOf(name).toInt()
            if (kind == 3) {
                model.toast = "Tabby can't open $name"
                return@launch
            }
            if (kind != 2 && import) {
                model.toast = "$name is a tab file: open it instead"
                return@launch
            }
            val copy = copyFor(name)
            model.busy = true
            val ok = withContext(Dispatchers.IO) { copyOf(uri, copy) }
            model.busy = false
            if (!ok) {
                model.toast = "Couldn't read $name"
                return@launch
            }
            if (kind == 2) {
                model.busy = true
                val list = withContext(Dispatchers.IO) { runCatching { engine.tunes(copy.absolutePath) }.getOrDefault(emptyList()) }
                model.busy = false
                if (mine != asked) return@launch
                if (list.size > 1) {
                    showTunes(copy, list.size)
                } else {
                    importTune(copy, -1L, was)
                }
                return@launch
            }
            replace(mine, was) { openCopy(uri, copy, kind) }
        }
    }

    /** Opens the copy of the document `uri` (0 a format Tabby saves back, 1 one it doesn't). */
    private fun openCopy(uri: Uri, copy: File, kind: Int) {
        lifecycleScope.launch {
            model.busy = true
            val result = withContext(Dispatchers.IO) { runCatching { engine.openFile(copy.absolutePath) } }
            val error = result.exceptionOrNull()
            model.busy = false
            if (error != null) {
                copy.parentFile?.deleteRecursively()
                model.toast = why(error) ?: "Couldn't open ${copy.name}"
            } else {
                keepOnly(copy)
                if (kind == 0) {
                    songIsIn(SongDocument(uri, copy.name, copy.absolutePath))
                } else {
                    model.toast = "Will save as Guitar Pro 5 (Tabby can't write this format back)"
                }
                result.getOrNull()?.let { model.toast = it }
            }
            model.refresh()
        }
    }

    /** A file holding several tunes: the file browser lists them, to pick one. */
    private fun showTunes(file: File, count: Int) {
        model.browseTo = file.absolutePath
        model.toast = "${file.name} holds $count tunes: tap one to import it"
    }

    override fun importTune(path: String, sub: Long) = importTune(File(path), sub, engine.view().generation)
    override fun privateRoot(): String = cacheDir.absolutePath

    /**
     * Imports tune `sub` (-1: the file's own) of a MIDI file or chiptune, in
     * place of the song as it was at `was` (changed since, that's asked
     * about first).
     */
    private fun importTune(file: File, sub: Long, was: ULong) {
        val mine = ++asked
        lifecycleScope.launch {
            model.busy = true
            model.toast = "Importing ${file.name}…"
            val result = withContext(Dispatchers.IO) { runCatching { engine.importFile(file.absolutePath, sub, was) } }
            val error = result.exceptionOrNull()
            model.busy = false
            model.refresh()
            if (error != null) {
                model.toast = why(error) ?: "Couldn't import ${file.name}"
            } else if (result.getOrNull() == true) {
                model.toast = "Imported as tab"
            } else if (mine != asked) {
                // Something else opened since: it stays.
                engine.dropImport()
            } else {
                model.toast = null
                model.guard {
                    engine.takeImport()
                    model.toast = "Imported as tab"
                    model.refresh()
                }
            }
        }
    }

    /** Saves in a document just made, giving it its extension back if that was left out. */
    private fun saveIn(uri: Uri, then: () -> Unit) {
        lifecycleScope.launch {
            val (to, name) = withContext(Dispatchers.IO) {
                val chosen = fileName(nameOf(uri), engine.suggestedName(saveExt))
                val name = engine.nameToSave(chosen, saveExt)
                val renamed = if (name == chosen) null else runCatching { DocumentsContract.renameDocument(contentResolver, uri, name) }.getOrNull()
                (renamed ?: uri) to name
            }
            writeTo(to, name, then)
        }
    }

    private fun writeTo(uri: Uri, name: String, then: () -> Unit) {
        val was = engine.view().generation
        val isTab = engine.kindOf(name).toInt() == 0
        lifecycleScope.launch {
            // A document's copy in the cache is kept as it is saved.
            val file = if (uri.scheme == "file") File(uri.path!!) else copyFor(name)
            val error = withContext(Dispatchers.IO) {
                runCatching {
                    val bytes = engine.documentBytes(name)
                    if (uri.scheme == "file") {
                        engine.writeFile(file.absolutePath, bytes)
                    } else {
                        contentResolver.openOutputStream(uri, "wt")!!.use { it.write(bytes) }
                        // (Without the copy, it's copied again when reopened.)
                        if (isTab) runCatching {
                            file.parentFile?.mkdirs()
                            engine.writeFile(file.absolutePath, bytes)
                        }
                    }
                }.exceptionOrNull()
            }
            if (error != null) {
                model.toast = why(error) ?: "Couldn't save $name"
            } else if (isTab) {
                engine.saved(file.absolutePath, was)
                if (uri.scheme != "file") keepOnly(file)
                songIsIn(SongDocument(uri, name, file.absolutePath))
                model.toast = when (engine.keepsOriginal(name)) {
                    true -> "Saved, with the original game music in it"
                    false -> "Saved (the original game music is kept only in GP5 and compressed MusicXML)"
                    null -> "Saved"
                }
            } else {
                model.toast = "Exported $name"
            }
            model.refresh()
            if (error == null && isTab && !model.panel.dirty) then()
        }
    }
}
