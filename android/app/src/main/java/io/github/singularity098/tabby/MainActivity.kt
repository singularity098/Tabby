package io.github.singularity098.tabby

import android.content.Intent
import android.net.Uri
import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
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
 * the song's bytes back to the document.
 */
class MainActivity : ComponentActivity(), Host {
    private val engine get() = (application as TabbyApplication).engine
    private lateinit var model: Model

    /** The document the song came from (or was last saved to), and its name. */
    private var document: Uri? = null
    private var documentName: String? = null
    private var saveExt = "gp5"

    private val openDoc = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) open(uri, import = false)
    }
    private val importDoc = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) open(uri, import = true)
    }
    private val createDoc = registerForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) writeTo(uri, nameOf(uri) ?: engine.suggestedName(saveExt))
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
            val name = nameOf(uri) ?: "SoundFont.sf2"
            val dir = File(filesDir, "soundfonts").apply { mkdirs() }
            val dest = File(dir, name)
            model.busy = true
            val ok = withContext(Dispatchers.IO) {
                runCatching { contentResolver.openInputStream(uri)!!.use { i -> dest.outputStream().use { i.copyTo(it) } } }.isSuccess
            }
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

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        model = Model(engine)
        setContent {
            TabbyTheme(lookNamed(model.panel.theme)) {
                TabbyRoot(model, this)
            }
        }
        if (savedInstanceState == null) {
            val data = intent?.data
            if (data != null) open(data, import = false) else reopenLast()
        }
    }

    /** The song open last time, back (if the setting says so). */
    private fun reopenLast() {
        lifecycleScope.launch {
            model.busy = true
            val path = withContext(Dispatchers.IO) { runCatching { engine.reopenLast() }.getOrDefault("") }
            model.busy = false
            if (path.isNotEmpty()) {
                val file = File(path)
                // Saved back to the file itself, as when opened from the file
                // browser (not a copy of a document handed over, nor a file
                // in an archive or one Tabby can't write).
                if (engine.kindOf(file.name).toInt() == 0 && !engine.inArchive(path) && !path.startsWith(cacheDir.absolutePath)) {
                    document = Uri.fromFile(file)
                    documentName = file.name
                }
            }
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
                    model.guard { importTune(file, -1L) }
                }
            }
            3 -> model.toast = "Tabby can't open $name"
            else -> lifecycleScope.launch {
                model.busy = true
                val result = withContext(Dispatchers.IO) { runCatching { engine.openFile(path) } }
                val error = result.exceptionOrNull()
                model.busy = false
                if (error != null) {
                    model.toast = why(error) ?: "Couldn't open $name"
                } else if (engine.inArchive(path)) {
                    // Read from a copy: there's no writing back into an archive.
                    document = null
                    documentName = null
                    model.toast = "Opened from an archive: Save as to keep changes"
                } else if (engine.kindOf(name).toInt() == 0) {
                    // Saved back to the file itself.
                    document = Uri.fromFile(file)
                    documentName = name
                } else {
                    document = null
                    documentName = null
                    model.toast = "Will save as Guitar Pro 5 (Tabby can't write this format back)"
                }
                // A misnamed file: more worth knowing than the above.
                result.getOrNull()?.let { model.toast = it }
                model.refresh()
            }
        }
    }

    override fun save() {
        val uri = document
        val name = documentName
        if (uri != null && name != null && engine.kindOf(name).toInt() == 0) {
            writeTo(uri, name)
        } else {
            saveAs("gp5")
        }
    }

    override fun saveAs(ext: String) {
        saveExt = ext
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

    private fun open(uri: Uri, import: Boolean) {
        lifecycleScope.launch {
            val name = nameOf(uri) ?: "song"
            val kind = engine.kindOf(name).toInt()
            if (kind == 3) {
                model.toast = "Tabby can't open $name"
                return@launch
            }
            val dir = File(cacheDir, "open").apply { deleteRecursively(); mkdirs() }
            val copy = File(dir, name)
            model.busy = true
            val ok = withContext(Dispatchers.IO) {
                runCatching { contentResolver.openInputStream(uri)!!.use { i -> copy.outputStream().use { i.copyTo(it) } } }.isSuccess
            }
            if (!ok) {
                model.busy = false
                model.toast = "Couldn't read $name"
                return@launch
            }
            if (kind == 2 || import) {
                if (kind != 2) {
                    model.busy = false
                    model.toast = "$name is a tab file: open it instead"
                    return@launch
                }
                val list = withContext(Dispatchers.IO) { runCatching { engine.tunes(copy.absolutePath) }.getOrDefault(emptyList()) }
                model.busy = false
                if (list.size > 1) {
                    showTunes(copy, list.size)
                } else {
                    importTune(copy, -1L)
                }
                return@launch
            }
            val result = withContext(Dispatchers.IO) { runCatching { engine.openFile(copy.absolutePath) } }
            val error = result.exceptionOrNull()
            model.busy = false
            if (error != null) {
                model.toast = why(error) ?: "Couldn't open $name"
            } else {
                document = if (kind == 0) uri else null
                documentName = if (kind == 0) name else null
                if (kind == 0) {
                    runCatching {
                        contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    }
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

    override fun importTune(path: String, sub: Long) = importTune(File(path), sub)
    override fun privateRoot(): String = cacheDir.absolutePath

    /** Imports tune `sub` (-1: the file's own) of a MIDI file or chiptune. */
    private fun importTune(file: File, sub: Long) {
        lifecycleScope.launch {
            model.busy = true
            model.toast = "Importing ${file.name}…"
            val error = withContext(Dispatchers.IO) { runCatching { engine.importFile(file.absolutePath, sub) }.exceptionOrNull() }
            model.busy = false
            if (error != null) {
                model.toast = why(error) ?: "Couldn't import ${file.name}"
            } else {
                document = null
                documentName = null
                model.toast = "Imported as tab"
            }
            model.refresh()
        }
    }

    private fun writeTo(uri: Uri, name: String) {
        lifecycleScope.launch {
            val error = withContext(Dispatchers.IO) {
                runCatching {
                    val bytes = engine.documentBytes(name)
                    contentResolver.openOutputStream(uri, "wt")!!.use { it.write(bytes) }
                }.exceptionOrNull()
            }
            if (error != null) {
                model.toast = why(error) ?: "Couldn't save $name"
            } else {
                engine.saved(name)
                if (engine.kindOf(name).toInt() == 0) {
                    document = uri
                    documentName = name
                    model.toast = when (engine.keepsOriginal(name)) {
                        true -> "Saved, with the original game music in it"
                        false -> "Saved (the original game music is kept only in GP5 and compressed MusicXML)"
                        null -> "Saved"
                    }
                } else {
                    model.toast = "Exported $name"
                }
            }
            model.refresh()
        }
    }
}
