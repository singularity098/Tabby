package io.github.singularity098.tabby.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.singularity098.tabby.core.Engine
import io.github.singularity098.tabby.core.Frame
import io.github.singularity098.tabby.core.FretBoard
import io.github.singularity098.tabby.core.LibDirState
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
    /** Bumped when the cursor's row should be checked to be in view. */
    var reveal: Int by mutableStateOf(0)
        private set
    /** Taps pick notes out (and drags draw a box round them). */
    var picking: Boolean by mutableStateOf(false)
    /**
     * What waits on the question of saving the changes first (opening
     * another song, a new one): the dialog shows while it is set.
     */
    var pending: (() -> Unit)? by mutableStateOf(null)
    /** Bumped when the SoundFonts to choose from change (a new folder). */
    var soundfontTick: Int by mutableStateOf(0)
        private set
    /**
     * The fretboard under the edit banner (as Chippy has): shown (hidden
     * each time Tabby starts), and what it shows (null: the cursor's track
     * is drums, with no strings to show).
     */
    var fretShown: Boolean by mutableStateOf(false)
    var board: FretBoard? by mutableStateOf(null)
        private set
    /**
     * A file holding several tunes, opened: the file browser goes into it
     * (opening), listing them to import one. Taken by the browser.
     */
    var browseTo: String? by mutableStateOf(null)

    /**
     * The file last opened from the browser's search results: the browser
     * goes to its folder once the search is cleared.
     */
    var foundOpen: String? = null

    /** The folders the file browser has shown, and the one of them shown now. */
    private val history = mutableListOf<String>()
    var historyPos by mutableStateOf(0)
        private set
    private var historySize by mutableStateOf(0)
    val canGoForward: Boolean get() = historyPos + 1 < historySize

    /** A folder shown: what was ahead of the one before it goes. */
    fun visit(path: String) {
        if (history.getOrNull(historyPos) == path) return
        while (history.size > historyPos + 1) history.removeAt(history.lastIndex)
        history.add(path)
        historyPos = history.lastIndex
        historySize = history.size
    }

    /** Back (-1) or forward (1): the folder to show, or null at an end. */
    fun travel(step: Int): String? =
        history.getOrNull(historyPos + step)?.also { historyPos += step }
    /** The file browser's folders (set in Settings). */
    var library: List<LibDirState> by mutableStateOf(engine.library())
        private set

    val programs: List<String> = engine.programs()
    val tunings: List<String> = engine.tunings()
    val signatures: List<String> = engine.signatures()
    val keys: List<String> = engine.keys()
    val speeds: List<String> = engine.speeds()

    private var width = 0f
    private var lastCursor = Triple(-1, -1f, -1f)
    private var lastRow = -1
    // What the tab handed over was made for (see Engine.tabStamp).
    private var tabStamp: ULong? = null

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

    /**
     * Does `action` (which replaces the song), first asking about saving
     * the changes if there are any, as the desktop does.
     */
    fun guard(action: () -> Unit) {
        if (panel.dirty) pending = action else action()
    }

    /**
     * A box of text (named as its action is) is gone into: what is typed
     * there is for where the cursor is now, wherever it is by the time the
     * text is handed over.
     */
    fun typing(field: String) {
        engine.act("typing", 0, field)
    }

    /** Merges track `index` of the panel's merge list into the cursor's. */
    fun mergeTrack(index: Int) {
        toast = engine.mergeTrack(index.toUInt())
        refresh()
    }

    fun tap(x: Float, y: Float, select: Boolean) {
        if (picking && !select) engine.pickNote(x, y) else engine.tap(x, y, select)
        refresh()
    }

    fun dragSelect(x0: Float, y0: Float, x1: Float, y1: Float) {
        engine.dragSelect(x0, y0, x1, y1, true)
        refresh()
    }

    /** The seek bar let go at `fraction`: the playhead and the cursor go there. */
    fun seek(fraction: Float) {
        engine.seek(fraction)
        refresh()
    }

    fun setSound(i: Int) {
        act("sound", i)
        if (i != 0) engine.originalError()?.let { toast = "The original music can't be played: $it" }
    }

    fun soundfontsChanged() {
        soundfontTick++
        refresh()
    }

    fun refreshLibrary() {
        library = engine.library()
    }

    /**
     * Asks for everything again. Moved by hand, the cursor's row is
     * checked to be in view; moved by the playing (`following`), only when
     * it goes on to another row, so scrolling away is left alone till then.
     */
    fun refresh(following: Boolean = false) {
        panel = engine.view()
        // Following the playing moves only the cursor, which isn't part of
        // the tab drawn: it isn't laid out and handed over again each beat.
        // Moving the cursor (a tap) leaves the tab drawn as it was: it is
        // painted and handed over again only when it changed.
        if (width > 0 && (!following || tab == null)) {
            val stamp = engine.tabStamp(width)
            if (stamp != tabStamp || tab == null) {
                tab = engine.tab(width)
                tabStamp = stamp
            }
        }
        board = engine.fretboard()
        val c = Triple(panel.cursorRow, panel.cursorX, panel.cursorY)
        val row = panel.cursorRow
        if ((c != lastCursor && !following) || row != lastRow) reveal++
        lastCursor = c
        lastRow = row
    }

    /** Called on every display frame. */
    fun onFrame() {
        val f = engine.frame()
        frame = f
        if (f.moved) refresh(following = true)
        else if (fretShown) board = engine.fretboard()
    }
}
