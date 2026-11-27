package io.github.singularity098.tabby

import android.app.Application
import io.github.singularity098.tabby.core.Engine

/** The process: the engine lives here, so a recreated activity finds the song as it was. */
class TabbyApplication : Application() {
    lateinit var engine: Engine
        private set

    override fun onCreate() {
        super.onCreate()
        NativeContext.ensure(this)
        engine = Engine(filesDir.absolutePath)
    }
}
