package app.opencut.android.timeline

import androidx.compose.ui.geometry.Offset
import app.opencut.android.Clip
import app.opencut.android.Edge
import app.opencut.android.Editor
import app.opencut.android.ItemKind
import app.opencut.android.Media
import app.opencut.android.Place
import app.opencut.android.Timeline
import app.opencut.android.formatTime
import java.util.Locale
import kotlin.math.abs

/** The shortest clip or text the engine leaves. */
private const val SHORTEST = 0.1
/** Keyframes closer than this are one. */
private const val SAME_KEY = 0.011
/** How close an edge must come to something to catch on it, in dp. */
private const val REACH = 8

/** What drags need from the view. */
internal interface Stage {
    val editor: Editor
    val state: TimelineState
    fun sight(): Sight
    /** A haptic tick. */
    fun tick()
}

/** Finds what an edge being dragged catches on, with a tick each time it does. */
internal class Snapper(points: List<Double>, private val stage: Stage) {
    private val points = points.sorted().toDoubleArray()
    /** What it is caught on now. */
    var at: Double? = null
        private set

    /** How far to go for the nearest of [edges] to meet a point; 0 when none is near. */
    fun shift(vararg edges: Double): Double {
        val reach = if (stage.state.snapping) REACH * stage.sight().rows.metrics.dp / stage.state.scale else -1f
        var best: Double? = null
        var point: Double? = null
        for (edge in edges) {
            val next = points.binarySearch(edge).let { if (it < 0) -it - 1 else it }
            for (index in next - 1..next) {
                val away = (points.getOrNull(index) ?: continue) - edge
                if (abs(away) <= reach && (best == null || abs(away) < abs(best))) {
                    best = away
                    point = points[index]
                }
            }
        }
        if (point != at && point != null) stage.tick()
        at = point
        return best ?: 0.0
    }

    /** It couldn't go all the way there. */
    fun missed() {
        at = null
    }
}

/**
 * Where things may catch: the start, the playhead, the beats, and the edges
 * of everything that stays. With [closing], the main track closes up behind
 * the clips that leave. The main clips after [last] don't count: they move
 * along with its end.
 */
internal fun snapPoints(
    timeline: Timeline,
    playhead: Double,
    clips: Set<Long> = emptySet(),
    item: (ItemKind, Long, Boolean) -> Boolean = { _, _, _ -> false },
    closing: Boolean = false,
    last: Long? = null,
): List<Double> {
    val points = mutableListOf(0.0, playhead)
    points += timeline.beatTimes
    var start = 0.0
    for (clip in timeline.main) {
        if (closing && clip.id in clips) continue
        points += start
        if (clip.id == last) break
        start += clip.duration
        points += start
    }
    for (lane in timeline.lanes) {
        for (clip in lane.clips) if (clip.id !in clips) points += listOf(clip.start, clip.end)
    }
    for ((kind, items) in listOf(ItemKind.Caption to timeline.captions, ItemKind.Text to timeline.texts)) {
        for (one in items) if (!item(kind, one.id, one.selected)) points += listOf(one.start, one.end)
    }
    return points
}

/**
 * Something held by a finger. Each move works out the whole result from
 * where the drag began, so limits and snaps never make it drift away.
 */
internal abstract class Drag(protected val stage: Stage, private val from: Offset) {
    protected val editor = stage.editor
    protected val state = stage.state
    protected val dp = stage.sight().rows.metrics.dp
    private val began = state.viewTime(editor)

    /** Where the finger is, in the view. */
    var at: Offset = from

    /** Whether it also scrolls the rows at the top and bottom edges. */
    open val vertical = false

    init {
        state.held = began
    }

    /** Seconds the finger went, those the view scrolled included. */
    protected fun moved(): Double = (at.x - from.x) / state.scale + (state.held ?: began) - began

    abstract fun move()

    /** The finger is up: what waits for that. */
    protected open fun land() {}

    fun finish() {
        land()
        editor.endLive()
        // What is in the middle stays there.
        val time = state.viewTime(editor)
        state.held = null
        state.trimmed = null
        state.shown = null
        editor.moving = false
        editor.seek(time)
    }

    protected fun seconds(value: Double) = "%.1f s".format(Locale.getDefault(), value)
}

/** One edge of a clip, text or caption. The preview shows the picture at that edge. */
internal class TrimDrag(stage: Stage, from: Offset, private val hit: Hit.OnHandle) : Drag(stage, from) {
    private val block = hit.block
    private val edge = if (hit.start) Edge.Start else Edge.End
    private val onMain = hit.row.band == Band.Main
    private val frame = 1 / editor.timeline.frameRate.coerceAtLeast(1.0)
    private val room = room()
    private val snapper: Snapper
    private var sent = 0.0
    private var full = false

    init {
        val timeline = editor.timeline
        val here = state.viewTime(editor)
        val points = when {
            // Everything else slides along on screen meanwhile.
            onMain && hit.start -> listOf(here) + block.clip!!.beats.map { block.start + it }
            onMain -> snapPoints(timeline, here, last = block.id)
            else -> snapPoints(timeline, here, setOfNotNull(block.clip?.id), { kind, id, _ -> kind == block.kind && id == block.id })
        }
        snapper = Snapper(points, stage)
        if (onMain && hit.start) state.trimmed = block.id to block.duration
        editor.moving = true
    }

    /** Seconds it can still grow that way, as the engine limits it. */
    private fun room(): Double {
        val clip = block.clip ?: return if (hit.start) block.start else Double.MAX_VALUE
        val timeline = editor.timeline
        val beside = if (onMain) {
            Double.MAX_VALUE
        } else if (hit.start) {
            block.start - (hit.row.blocks.filter { it.end <= block.start + 1e-6 }.maxOfOrNull { it.end } ?: 0.0)
        } else {
            (hit.row.blocks.filter { it.start >= block.end - 1e-6 }.minOfOrNull { it.start } ?: Double.MAX_VALUE) - block.end
        }
        val file = if (clip.held) Double.MAX_VALUE else fileRoom(clip, timeline.mediaOf(clip))
        return minOf(beside, file).coerceAtLeast(0.0)
    }

    private fun fileRoom(clip: Clip, media: Media?): Double {
        val before = clip.sourceStart / clip.speed
        val after = ((media?.duration ?: return Double.MAX_VALUE) - clip.sourceStart) / clip.speed - clip.duration
        return if (hit.start != clip.reversed) before else after
    }

    override fun move() {
        val start = if (hit.start) block.start else block.end
        val wanted = moved().let { it + snapper.shift(start + it) }
        val most = (block.duration - SHORTEST).coerceAtLeast(0.0)
        val delta = if (hit.start) wanted.coerceIn(-room, most) else wanted.coerceIn(-most, room)
        val stopped = abs(delta - wanted) > 1e-6
        if (stopped) snapper.missed()
        // The end of the file can be felt too.
        val end = stopped && delta != (if (hit.start) most else -most)
        if (end && !full) stage.tick()
        full = end
        if (delta != sent) {
            sent = delta
            if (block.kind != null) {
                editor.trimItem(block.kind, block.id, edge, delta, live = true)
            } else {
                editor.trim(block.id, edge, delta, live = true)
            }
            editor.seek(
                when {
                    !hit.start -> (block.end + delta - frame).coerceAtLeast(block.start)
                    // On the main track it is the rest that moves.
                    onMain -> block.start
                    else -> block.start + delta
                },
            )
        }
        val long = block.duration + if (hit.start) -delta else delta
        // The edge held is always there on screen.
        val guide = snapper.at?.let { if (onMain && hit.start) block.start else it }
        state.shown = Shown(guide, seconds(long), at.x)
    }
}

/** Everything selected but main-track clips, along the timeline. */
internal class SlideDrag(stage: Stage, from: Offset) : Drag(stage, from) {
    private val first: Double
    private val last: Double
    private val snapper: Snapper
    private var sent = 0.0

    init {
        val timeline = editor.timeline
        val clips = timeline.lanes.filter { !it.locked }.flatMap { it.clips }.filter { it.id in timeline.selection }
        val spans = clips.map { it.start to it.end } + timeline.selectedItems.map { it.start to it.end }
        first = spans.minOfOrNull { it.first } ?: 0.0
        last = spans.maxOfOrNull { it.second } ?: 0.0
        val points = snapPoints(timeline, state.viewTime(editor), timeline.selection.toSet(), { _, _, selected -> selected })
        snapper = Snapper(points, stage)
    }

    override fun move() {
        val wanted = moved().coerceAtLeast(-first)
        val delta = (wanted + snapper.shift(first + wanted, last + wanted)).coerceAtLeast(-first)
        if (delta != sent) {
            sent = delta
            editor.moveSelection(delta, live = true)
        }
        state.shown = Shown(snapper.at, formatTime(first + delta), at.x)
    }
}

/**
 * A clip lifted off its track: between the others of the main track, along
 * its lane, or to another. Nothing changes until the finger is up. Several
 * clips of the main track go together, and stay on it.
 */
internal class CarryDrag(stage: Stage, from: Offset, private val row: Row, private val block: Block) : Drag(stage, from) {
    override val vertical = true
    private val clip = block.clip!!
    private val sound = row.band == Band.Audio
    private val onMain = row.band == Band.Main
    private val carried: Set<Long>
    private val snapper: Snapper
    private var place: Place? = null
    private var start = block.start
    private var index = -1

    init {
        val timeline = editor.timeline
        val together = timeline.main.map { it.id }.filter { it in timeline.selection }
        carried = if (onMain && block.id in together) together.toSet() else setOf(block.id)
        val points = snapPoints(timeline, state.viewTime(editor), carried, closing = true)
        snapper = Snapper(points, stage)
    }

    override fun move() {
        val sight = stage.sight()
        val target = if (carried.size > 1) Target.ToMain else sight.targetAt(at.y, sound)
        if (target == Target.ToMain) toMain(sight) else toLane(sight, target)
    }

    private fun toMain(sight: Sight) {
        val leaving = if (onMain) carried else emptySet()
        val next = sight.indexAt(at.x, leaving)
        if (next != index) {
            if (index >= 0) stage.tick()
            index = next
        }
        snapper.missed()
        val same = onMain && stays(next)
        place = if (same) null else Place.At(next)
        val height = 48 * dp
        val top = (at.y - height * 0.8f).coerceIn(0f, (sight.height - height).coerceAtLeast(0f))
        state.shown = Shown(
            finger = at.x,
            note = if (carried.size > 1) carried.size.toString() else null,
            carried = carried,
            ghost = Ghost(block, Band.Main, top, height, card = at.x),
            insert = if (same) null else sight.cutAt(next, leaving),
        )
    }

    /** Whether the clips would land where they are. */
    private fun stays(index: Int): Boolean {
        val now = editor.timeline.main.map { it.id }
        val (moving, staying) = now.partition { it in carried }
        return staying.take(index) + moving + staying.drop(index) == now
    }

    private fun toLane(sight: Sight, target: Target) {
        index = -1
        val moved = (block.start + moved()).coerceAtLeast(0.0)
        start = (moved + snapper.shift(moved, moved + block.duration)).coerceAtLeast(0.0)
        // With another clip in the way, a new track opens beside it.
        val taken = target is Target.ToLane && target.row.blocks.any {
            it.id != block.id && it.end > start + 1e-6 && it.start < start + block.duration - 1e-6
        }
        // The engine opens it above that one in its list.
        val to = if (taken) sight.beside((target as Target.ToLane).row, above = !sound) else target
        val height = sight.rows.metrics.lane
        val (top, line) = when (to) {
            is Target.ToLane -> sight.top(to.row) to null
            is Target.ToNew -> to.line - height / 2 to to.line
            Target.ToMain -> return
        }
        val still = to is Target.ToLane && to.lane.id == row.lane?.id && abs(start - block.start) < 1e-6
        place = when {
            still -> null
            to is Target.ToLane -> Place.Lane(to.lane.id)
            to is Target.ToNew -> Place.NewLane(to.index)
            else -> null
        }
        state.shown = Shown(
            guide = snapper.at,
            note = formatTime(start),
            finger = at.x,
            carried = carried,
            ghost = Ghost(block.moved(start), if (sound) Band.Audio else Band.Overlay, top, height),
            line = line,
        )
    }

    override fun land() {
        val to = place ?: return
        if (to is Place.At && carried.size > 1) editor.dropSelectionAt(block.id, to.index) else editor.moveClipTo(clip.id, to, start)
    }
}

/** The keyframes of a clip at one moment. The preview shows that moment. */
internal class KeyDrag(stage: Stage, from: Offset, private val block: Block, private val time: Double) : Drag(stage, from) {
    private val clip = block.clip!!
    private val snapper = Snapper(listOf(state.viewTime(editor), block.start, block.end) + clip.beats.map { block.start + it }, stage)
    private val others = clip.keyframeTimes.map { block.start + it }.filter { abs(it - time) > SAME_KEY }
    private var sent = time

    init {
        editor.moving = true
    }

    override fun move() {
        val wanted = time + moved()
        val to = (wanted + snapper.shift(wanted)).coerceIn(block.start, block.end)
        // It doesn't swallow those of another moment.
        if (to != sent && others.none { abs(it - to) < SAME_KEY }) {
            sent = to
            editor.moveKeyframe(clip.id, time, to, live = true)
            editor.seek(to)
        }
        state.shown = Shown(snapper.at, seconds(sent - block.start), at.x)
    }
}

/** A whole track, by its head, among those of its kind. */
internal class HeadDrag(stage: Stage, private val from: Offset, private val row: Row) : Drag(stage, from) {
    override val vertical = true
    private val lane = row.lane!!
    private val scrolled = state.scroll
    private var to: Int? = null

    override fun move() {
        val sight = stage.sight()
        val same = sight.rows.list.filter { it.band == row.band && it.lane?.id != lane.id }
        val own = sight.top(row)
        val middle = own + row.height / 2 + at.y - from.y + state.scroll - scrolled
        // From the top: how many it is under now.
        val above = same.count { sight.top(it) + it.height / 2 < middle }
        val before = same.count { sight.top(it) < own }
        val index = if (row.band == Band.Overlay) same.size - above else above
        if (index != to && (to != null || above != before)) stage.tick()
        to = index.takeIf { above != before }
        val gap = sight.rows.metrics.gap / 2
        val line = when {
            above == before -> null
            above == 0 -> sight.top(same.first()) - gap
            else -> sight.top(same[above - 1]).let { it + same[above - 1].height + gap }
        }
        state.shown = Shown(line = line, head = lane.id to at.y - from.y + state.scroll - scrolled)
    }

    override fun land() {
        editor.moveTrack(lane.id, to ?: return)
    }
}
