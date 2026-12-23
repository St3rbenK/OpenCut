package app.opencut.android.timeline

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.opencut.android.Editor

/** How the timeline is being looked at. None of it is saved or undone. */
class TimelineState {
    /** Pixels a second takes; 0 until the timeline is first shown. */
    var scale by mutableFloatStateOf(0f)
        internal set

    /** Whether things dragged catch on edges, beats and the playhead. */
    var snapping by mutableStateOf(true)

    /** Whether a tap adds to the selection instead of replacing it. */
    var selecting by mutableStateOf(false)

    /** Pixels the tracks are scrolled down. */
    internal var scroll by mutableFloatStateOf(0f)

    /** The rows were brought to the middle once: from then on the user scrolls. */
    internal var placed = false

    /** During a drag, the time in the middle: the playhead shows other moments meanwhile. */
    internal var held by mutableStateOf<Double?>(null)

    /** The main-track clip whose start is being trimmed, and how long it was. */
    internal var trimmed by mutableStateOf<Pair<Long, Double>?>(null)

    /** What a drag adds to the picture. */
    internal var shown by mutableStateOf<Shown?>(null)

    /**
     * The time under the middle line. Everything after a clip on the main
     * track moves up when its start is cut off: looking back by as much
     * keeps that still, and the edge under the finger.
     */
    internal fun viewTime(editor: Editor): Double {
        val time = held ?: editor.playhead
        val (id, before) = trimmed ?: return time
        val now = editor.timeline.main.firstOrNull { it.id == id } ?: return time
        return time + now.duration - before
    }
}

/** What a drag adds to the picture. Times are in seconds, places in pixels of the view. */
internal data class Shown(
    /** Where it caught on something. */
    val guide: Double? = null,
    val note: String? = null,
    /** The finger, that the note keeps clear of. */
    val finger: Float = 0f,
    /** Clips on their way, faded where they were. */
    val carried: Set<Long> = emptySet(),
    val ghost: Ghost? = null,
    /** The cut on the main track where they go. */
    val insert: Double? = null,
    /** Where a new track opens, or a track moves to. */
    val line: Float? = null,
    /** The track being moved, and how far. */
    val head: Pair<Long, Float>? = null,
)

/** A clip in the hand. */
internal data class Ghost(
    val block: Block,
    val band: Band,
    val top: Float,
    val height: Float,
    /** On its way between main-track clips it is a small card under the finger, at this x. */
    val card: Float? = null,
)
