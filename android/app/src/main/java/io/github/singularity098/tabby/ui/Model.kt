package io.github.singularity098.tabby.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.singularity098.tabby.core.Engine
import io.github.singularity098.tabby.core.Frame
import io.github.singularity098.tabby.core.Panel
import io.github.singularity098.tabby.core.TabDraw

/**
 * What the screen shows, kept from the engine: the panels, the tab laid
 * out across the width there is, and what moves while playing. Every
 * action goes to the engine by name and the screen is asked for again.
 */
class Model(val engine: Engine) {
    var panel: Panel by mutableStateOf(engine.view())
        private set
    var tab: TabDraw? by mutableStateOf(null)
        private set
    var frame: Frame by mutableStateOf(engine.frame())
        private set
    var toast: String? by mutableStateOf(null)
    var busy: Boolean by mutableStateOf(false)
    /** Bumped when the cursor should be brought into view. */
    var reveal: Int by mutableStateOf(0)
        private set

    val programs: List<String> = engine.programs()
    val tunings: List<String> = engine.tunings()
    val signatures: List<String> = engine.signatures()
    val keys: List<String> = engine.keys()
    val speeds: List<String> = engine.speeds()

    private var width = 0f
    private var lastCursor = Triple(-1, -1f, -1f)

    fun setWidth(w: Float) {
        if (w > 0 && kotlin.math.abs(w - width) > 0.5f) {
            width = w
            refresh()
        }
    }

    fun act(name: String, arg: Int = 0, text: String = "") {
        engine.act(name, arg, text)?.let { toast = it }
        refresh()
    }

    fun tap(x: Float, y: Float, select: Boolean) {
        engine.tap(x, y, select)
        refresh()
    }

    fun refresh() {
        panel = engine.view()
        if (width > 0) tab = engine.tab(width)
        val c = Triple(panel.cursorRow, panel.cursorX, panel.cursorY)
        if (c != lastCursor) {
            lastCursor = c
            reveal++
        }
    }

    /** Called on every display frame. */
    fun onFrame() {
        val f = engine.frame()
        frame = f
        if (f.moved) refresh()
    }
}
