package io.github.singularity098.tabby

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
    private var tunes by mutableStateOf<List<String>?>(null)
    private var tunesFile: File? = null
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
                TabbyRoot(model, this, tunes) { pick ->
                    val f = tunesFile
                    tunes = null
                    if (pick != null && f != null) importTune(f, pick)
                }
            }
        }
        if (savedInstanceState == null) intent?.data?.let { open(it, import = false) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.data?.let { open(it, import = false) }
    }

    override fun onStop() {
        super.onStop()
        engine.pause()
    }

    // ------------------------------------------------------------- Host

    override fun openFile() = openDoc.launch(arrayOf("*/*"))
    override fun importFile() = importDoc.launch(arrayOf("*/*"))
    override fun chooseSoundfont() = soundfontDoc.launch(arrayOf("*/*"))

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
                    tunesFile = copy
                    tunes = list
                } else {
                    importTune(copy, -1)
                }
                return@launch
            }
            val error = withContext(Dispatchers.IO) { runCatching { engine.openFile(copy.absolutePath) }.exceptionOrNull() }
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
                    model.toast = "Saved as Guitar Pro 5 (Tabby can't write this format back)"
                }
            }
            model.refresh()
        }
    }

    private fun importTune(file: File, index: Int) {
        lifecycleScope.launch {
            model.busy = true
            model.toast = "Importing ${file.name}…"
            val error = withContext(Dispatchers.IO) { runCatching { engine.importFile(file.absolutePath, index) }.exceptionOrNull() }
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
                    model.toast = "Saved"
                } else {
                    model.toast = "Exported $name"
                }
            }
            model.refresh()
        }
    }
}
