package app.opencut.android.timeline

import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import app.opencut.android.Clip
import app.opencut.android.Editor
import app.opencut.android.Select
import app.opencut.android.Timeline
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs

/** From here on dragging scrolls along, in dp from the edge. */
private const val EDGE = 56
/** The least a flick has to have to go on by itself, in dp a second. */
private const val FLING = 120

/**
 * The timeline under the fingers. It reads the newest state at every turn:
 * the edit changes in the middle of a drag, and the drag must go on.
 */
internal class Hands(
    override val editor: Editor,
    override val state: TimelineState,
    private val scope: CoroutineScope,
    private val click: () -> Unit,
    /** Something was lifted. */
    private val thump: () -> Unit,
) : Stage {
    var metrics: Metrics? = null
    var width = 0f
    var height = 0f
    var onAdd: () -> Unit = {}
    var onCut: (Clip) -> Unit = {}
    var onLocked: () -> Unit = {}

    private var made: Rows? = null
    private var fling: Job? = null

    /** The rows of the newest state, made once. */
    fun rows(timeline: Timeline = editor.timeline): Rows {
        val metrics = metrics!!
        val catalog = editor.catalog
        return made?.takeIf { it.timeline === timeline && it.metrics === metrics && it.catalog === catalog }
            ?: Rows(timeline, metrics, catalog).also { made = it }
    }

    override fun sight() = Sight(rows(), width, height, state.viewTime(editor), state.scale, state.scroll)

    override fun tick() = click()

    // --- Zoom and scroll ---------------------------------------------------

    /** Around the middle line, that stays where it is. */
    fun zoom(by: Float) {
        val dp = metrics?.dp ?: return
        // Far enough out for everything to fit in half the view.
        val all = (width / 2 / editor.timeline.duration.coerceAtLeast(1.0)).toFloat()
        state.scale = (state.scale * by).coerceIn(minOf(all, 8 * dp), 480 * dp)
    }

    fun scrollBy(pixels: Float) {
        state.scroll = (state.scroll + pixels).coerceIn(0f, rows().mostScroll(height))
    }

    fun stop() {
        fling?.cancel()
        fling = null
    }

    /** The cuts of the main track, start and end included. */
    fun cuts(): List<Double> = listOf(0.0) + editor.timeline.main.map { it.end }

    // --- Gestures -------------------------------------------------------------

    suspend fun follow(scope: PointerInputScope) = scope.awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        stop()
        if (metrics == null || width == 0f) return@awaitEachGesture
        // Buttons on top take their own taps; drags that begin on them are still ours.
        val ours = !down.isConsumed
        val at = down.position
        // Null when the finger held still.
        when (withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { settle(down) }) {
            null -> hold(down)
            Settled.Up -> if (ours) tap(at)
            Settled.Pinch -> pinch()
            Settled.Across -> {
                val handle = sight().handleAt(at.x, at.y)
                if (handle != null) drag(down.id) { TrimDrag(this@Hands, at, handle) } else scrub(down)
            }
            Settled.Down -> if (rows().mostScroll(height) > 0) scroll(down) else scrub(down)
            Settled.Lost -> {}
        }
    }

    private enum class Settled { Up, Across, Down, Pinch, Lost }

    /** Waits until it is clear what the finger is up to. */
    private suspend fun AwaitPointerEventScope.settle(down: PointerInputChange): Settled {
        while (true) {
            val event = awaitPointerEvent()
            if (event.changes.count { it.pressed } > 1) return Settled.Pinch
            val change = event.changes.firstOrNull { it.id == down.id } ?: return Settled.Lost
            if (!change.pressed) return Settled.Up
            val gone = change.position - down.position
            if (gone.getDistance() > viewConfiguration.touchSlop) {
                change.consume()
                return if (abs(gone.x) >= abs(gone.y)) Settled.Across else Settled.Down
            }
        }
    }

    private fun tap(at: Offset) {
        val timeline = editor.timeline
        when (val hit = sight().hit(at.x, at.y)) {
            is Hit.OnBlock -> select(hit.block)
            is Hit.OnKey -> {
                editor.pause()
                editor.seek(hit.time)
                click()
            }
            is Hit.OnCut -> onCut(hit.clip)
            Hit.Add -> onAdd()
            Hit.Nothing -> if (timeline.selectionSize > 0 && !state.selecting) editor.selectNone()
            is Hit.OnHead, is Hit.OnHandle -> {}
        }
    }

    private fun select(block: Block) {
        val mode = if (state.selecting) Select.Toggle else Select.Only
        if (block.kind != null) editor.selectItem(block.kind, block.id, mode) else editor.selectClip(block.id, mode)
    }

    /** The finger held still: lifts what is under it. */
    private suspend fun AwaitPointerEventScope.hold(down: PointerInputChange) {
        val at = down.position
        val hit = sight().held(at.x, at.y)
        val handle = sight().handleAt(at.x, at.y)
        when {
            hit is Hit.OnHead -> if (hit.row.lane != null) {
                thump()
                drag(down.id) { HeadDrag(this@Hands, at, hit.row) }
            }
            handle != null -> drag(down.id) { TrimDrag(this@Hands, at, handle) }
            hit is Hit.OnKey && rows().single?.first?.locked == false -> {
                thump()
                drag(down.id) { KeyDrag(this@Hands, at, hit.block, hit.time) }
            }
            hit is Hit.OnBlock && hit.row.locked -> onLocked()
            hit is Hit.OnBlock -> {
                thump()
                lift(down.id, at, hit.block)
            }
            else -> scrub(down)
        }
    }

    private suspend fun AwaitPointerEventScope.lift(pointer: PointerId, at: Offset, block: Block) {
        editor.pause()
        if (!block.selected) select(block)
        // As it is after selecting.
        val row = rows().list.firstOrNull { row -> row.blocks.any { it.id == block.id && it.kind == block.kind } } ?: return
        val now = row.blocks.first { it.id == block.id && it.kind == block.kind }
        val alone = editor.timeline.selectionSize == 1
        drag(pointer) {
            if (now.clip != null && (row.band == Band.Main || alone)) CarryDrag(this@Hands, at, row, now) else SlideDrag(this@Hands, at)
        }
    }

    private suspend fun AwaitPointerEventScope.drag(pointer: PointerId, begin: () -> Drag) {
        editor.pause()
        val drag = begin()
        // Ended from elsewhere, by a button under another finger for one, it
        // is over: the rest of it would start from what it already did.
        val turn = editor.drag
        val scrolling = scope.launch {
            while (isActive && editor.drag == turn) {
                withFrameNanos {}
                if (scrollAlong(drag) && editor.drag == turn) drag.move()
            }
        }
        try {
            while (true) {
                val event = awaitPointerEvent()
                event.changes.forEach { it.consume() }
                val change = event.changes.firstOrNull { it.id == pointer } ?: break
                if (!change.pressed || editor.drag != turn) break
                drag.at = change.position
                drag.move()
            }
        } finally {
            // Also when the timeline goes away under the finger.
            scrolling.cancel()
            drag.finish()
        }
    }

    /** Scrolls while something is held at the edge, faster further out. True if it did. */
    private fun scrollAlong(drag: Drag): Boolean {
        val dp = metrics?.dp ?: return false
        fun beyond(at: Float, from: Float, to: Float) = when {
            at < from -> at - from
            at > to -> at - to
            else -> 0f
        }
        val across = beyond(drag.at.x, EDGE * dp, width - EDGE * dp).coerceIn(-EDGE * dp, EDGE * dp) * 0.2f
        val before = state.held ?: return false
        val most = editor.timeline.duration + width / 2 / state.scale
        val after = (before + across / state.scale).coerceIn(0.0, maxOf(most, before))
        val scroll = state.scroll
        if (drag.vertical) scrollBy(beyond(drag.at.y, metrics!!.ruler + 20 * dp, height - 20 * dp).coerceIn(-40 * dp, 40 * dp) * 0.15f)
        if (after == before && state.scroll == scroll) return false
        state.held = after
        return true
    }

    private suspend fun AwaitPointerEventScope.pinch() {
        while (true) {
            val event = awaitPointerEvent()
            event.changes.forEach { it.consume() }
            if (event.changes.count { it.pressed } < 2) {
                // The other finger leaves too, without scrubbing.
                if (event.changes.none { it.pressed }) return
                continue
            }
            val by = event.calculateZoom()
            if (by != 1f) zoom(by)
        }
    }

    /** Drags the time under the middle line. It catches lightly on the cuts. */
    private suspend fun AwaitPointerEventScope.scrub(down: PointerInputChange) {
        editor.pause()
        editor.moving = true
        val speed = VelocityTracker().apply { addPointerInputChange(down) }
        val cuts = Snapper(cuts(), this@Hands)
        var time = editor.playhead
        var x = Float.NaN
        try {
            while (true) {
                val event = awaitPointerEvent()
                event.changes.forEach { it.consume() }
                if (event.changes.count { it.pressed } > 1) return pinch()
                val change = event.changes.firstOrNull { it.id == down.id } ?: return
                speed.addPointerInputChange(change)
                // From where it became a drag, or it would jump by the slop.
                if (!x.isNaN()) time = (time - (change.position.x - x) / state.scale).coerceIn(0.0, editor.timeline.duration)
                x = change.position.x
                if (!change.pressed) break
                editor.seek(time + cuts.shift(time))
            }
        } finally {
            editor.moving = false
        }
        val left = -speed.calculateVelocity().x
        if (abs(left) > FLING * metrics!!.dp && cuts.at == null) goOn(left)
    }

    /** Goes on after a flick, slower and slower. */
    private fun goOn(velocity: Float) {
        val from = editor.playhead
        fling = scope.launch {
            editor.moving = true
            try {
                AnimationState(0f, velocity).animateDecay(exponentialDecay(frictionMultiplier = 1.4f)) {
                    val to = from + value / state.scale
                    editor.seek(to)
                    if (to < 0 || to > editor.timeline.duration || editor.playing) cancelAnimation()
                }
            } finally {
                editor.moving = false
            }
        }
    }

    private suspend fun AwaitPointerEventScope.scroll(down: PointerInputChange) {
        var y = Float.NaN
        while (true) {
            val event = awaitPointerEvent()
            event.changes.forEach { it.consume() }
            if (event.changes.count { it.pressed } > 1) return pinch()
            val change = event.changes.firstOrNull { it.id == down.id } ?: return
            if (!y.isNaN()) scrollBy(y - change.position.y)
            y = change.position.y
            if (!change.pressed) return
        }
    }
}
