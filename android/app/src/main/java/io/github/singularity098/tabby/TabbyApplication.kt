package io.github.singularity098.tabby

import android.app.Application
import android.net.Uri
import io.github.singularity098.tabby.core.Engine

/** A document the song is saved to, and the file the engine knows it by (the app's copy of it, or itself). */
class SongDocument(val uri: Uri, val name: String, val path: String)

/** The process: the engine lives here, so a recreated activity finds the song as it was. */
class TabbyApplication : Application() {
    lateinit var engine: Engine
        private set

    /** The document last opened or saved to (the song's, while the engine's song is in its file). */
    var document: SongDocument? = null

    /** The last song has been reopened (or another opened): not again for a recreated activity. */
    var started = false

    override fun onCreate() {
        super.onCreate()
        NativeContext.ensure(this)
        engine = Engine(filesDir.absolutePath)
    }
}
