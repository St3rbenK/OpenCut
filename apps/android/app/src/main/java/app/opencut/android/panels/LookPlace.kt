package app.opencut.android.panels

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import app.opencut.android.Clip
import app.opencut.android.Crop
import app.opencut.android.Editor
import app.opencut.android.Look
import app.opencut.android.Mask
import app.opencut.android.R
import app.opencut.android.Timeline
import app.opencut.android.patch
import app.opencut.android.ui.ChipRow
import app.opencut.android.ui.Hint
import app.opencut.android.ui.IconAction
import app.opencut.android.ui.Palette
import app.opencut.android.ui.SectionLabel
import app.opencut.android.ui.SegmentedTabs
import app.opencut.android.ui.SwitchRow
import app.opencut.android.ui.ValueSlider
import app.opencut.android.ui.percent
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/** Position, scale, rotation, flip and crop. */
@Composable
fun TransformPanel(editor: Editor, onClose: () -> Unit) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    LookPanel(
        editor, R.string.look_transform, onClose,
        tabs = listOf(stringResource(R.string.look_place), stringResource(R.string.look_crop)),
        tab = tab,
        onTab = { tab = it },
        onReset = { chosen ->
            val rest = Look()
            chosen.look { _, _ ->
                if (tab == 1) {
                    cropPatch(Crop())
                } else {
                    patch(
                        "zoom" to rest.zoom, "offset" to rest.offset, "rotation" to rest.rotation,
                        "flip_h" to rest.flipH, "flip_v" to rest.flipV,
                    )
                }
            }
        },
    ) { chosen -> if (tab == 1) CropSettings(chosen) else PlaceSettings(chosen) }
}

@Composable
private fun PlaceSettings(chosen: Chosen) {
    val editor = chosen.editor
    val timeline = editor.timeline
    val clip = chosen.clip
    val look = chosen.lookNow()
    if (timeline.isOnMain(clip)) {
        val fill = chosen.shared { it.fill }
        SegmentedTabs(
            listOf(stringResource(R.string.look_fit), stringResource(R.string.look_fill)),
            fill?.let { if (it) 1 else 0 } ?: -1,
            { editor.setFit(clip.id, it == 1, together = chosen.all.size > 1) },
        )
    }

    // A log scale: twice as large is as far from normal as half. An overlay
    // has a size of its own, on top of which the look zooms.
    val zooms = editor.catalog.limits.zoom
    fun log(scale: Double) = (ln(scale) / ln(2.0)).toFloat()
    fun scale(position: Float) = 2.0.pow(position.toDouble())
    SliderRow {
        ValueSlider(
            stringResource(R.string.look_scale),
            log(look.zoom * clip.scale),
            { at -> chosen.look(live = true) { each, _ -> patch("zoom" to scale(at) / each.scale) } },
            Modifier.weight(1f),
            range = log(zooms.start * clip.scale)..log(zooms.endInclusive * clip.scale),
            default = log(clip.scale),
            format = { percent(scale(it).toFloat()) },
            onFinished = editor::endLive,
        )
        KeyButton(chosen, "Zoom")
    }
    SliderRow {
        ValueSlider(
            stringResource(R.string.look_position_x),
            look.offset.first.toFloat(),
            { x -> chosen.look(live = true) { _, now -> patch("offset" to now.offset.copy(first = x.toDouble())) } },
            Modifier.weight(1f),
            range = -1.5f..1.5f,
            default = 0f,
            onFinished = editor::endLive,
        )
        KeyButton(chosen, "Offset")
    }
    SliderRow {
        ValueSlider(
            stringResource(R.string.look_position_y),
            look.offset.second.toFloat(),
            { y -> chosen.look(live = true) { _, now -> patch("offset" to now.offset.copy(second = y.toDouble())) } },
            Modifier.weight(1f),
            range = -1.5f..1.5f,
            default = 0f,
            onFinished = editor::endLive,
        )
        KeyButton(chosen, "Offset")
    }
    SliderRow {
        // With keyframes it may go past half a turn, to spin.
        val keyed = clip.isKeyframed("Rotation")
        val most = if (keyed) max(2f, ceil(abs(look.rotation).toFloat() / 360f)) * 360f else 180f
        ValueSlider(
            stringResource(R.string.look_rotation),
            look.rotation.toFloat(),
            { angle ->
                // The far right is -180 too: stop just short of jumping there.
                val value = if (keyed) angle else min(angle, 179.9f)
                chosen.look(live = true) { _, _ -> patch("rotation" to value) }
            },
            Modifier.weight(1f),
            range = -most..most,
            default = 0f,
            format = ::degrees,
            onFinished = editor::endLive,
        )
        KeyButton(chosen, "Rotation")
    }
    Easing(chosen)

    SectionLabel(stringResource(R.string.look_turn_flip))
    ActionRow {
        fun turn(by: Double) = chosen.look { _, now -> patch("rotation" to now.rotation + by) }
        IconAction(R.drawable.ic_rotate_ccw, stringResource(R.string.look_turn_left), { turn(-90.0) })
        IconAction(R.drawable.ic_rotate_cw, stringResource(R.string.look_turn_right), { turn(90.0) })
        val (mirrored, flipped) = look.flipH to look.flipV
        ToggleIcon(R.drawable.ic_flip_horizontal_2, R.string.look_mirror, mirrored) {
            chosen.look { _, _ -> patch("flip_h" to !mirrored) }
        }
        ToggleIcon(R.drawable.ic_flip_vertical_2, R.string.look_flip, flipped) {
            chosen.look { _, _ -> patch("flip_v" to !flipped) }
        }
    }

    SectionLabel(stringResource(R.string.look_align))
    ActionRow {
        fun align(x: Double?, y: Double?) = chosen.look { each, now -> aligned(timeline, each, now, x, y)?.let { patch("offset" to it) } }
        IconAction(R.drawable.ic_arrow_left_to_line, stringResource(R.string.look_align_left), { align(0.0, null) })
        IconAction(R.drawable.ic_fold_horizontal, stringResource(R.string.look_align_across), { align(0.5, null) })
        IconAction(R.drawable.ic_arrow_right_to_line, stringResource(R.string.look_align_right), { align(1.0, null) })
        IconAction(R.drawable.ic_arrow_up_to_line, stringResource(R.string.look_align_top), { align(null, 0.0) })
        IconAction(R.drawable.ic_chevrons_down_up, stringResource(R.string.look_align_middle), { align(null, 0.5) })
        IconAction(R.drawable.ic_arrow_down_to_line, stringResource(R.string.look_align_bottom), { align(null, 1.0) })
    }
}

/** Icon buttons side by side; on a narrow phone they scroll. */
@Composable
private fun ActionRow(content: @Composable RowScope.() -> Unit) =
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), content = content)

@Composable
private fun ToggleIcon(@DrawableRes icon: Int, @StringRes name: Int, on: Boolean, onClick: () -> Unit) = IconAction(
    icon, stringResource(name), onClick, Modifier.semantics { selected = on },
    tint = if (on) Palette.Primary else Palette.Foreground,
)

/**
 * The offset that puts a clip's picture against an edge of the frame (0 or
 * 1) or in the middle (0.5), each way; null leaves that way alone. The same
 * sums as `aligned` in the desktop's inspector/picture.rs.
 */
internal fun aligned(timeline: Timeline, clip: Clip, look: Look, x: Double?, y: Double?): Pair<Double, Double>? {
    val media = timeline.mediaOf(clip)?.takeIf { it.width > 0 && it.height > 0 } ?: return null
    val (frameWidth, frameHeight) = timeline.width.toDouble() to timeline.height.toDouble()
    val across = media.width * (1 - look.crop.left - look.crop.right) / frameWidth
    val down = media.height * (1 - look.crop.top - look.crop.bottom) / frameHeight
    val onMain = timeline.isOnMain(clip)
    val scale = clip.scale / if (onMain && clip.fill) min(across, down) else max(across, down)
    val size = across * scale to down * scale
    // Where it sits without an offset: overlays are kept inside the frame.
    fun home(size: Double, at: Double) = at.coerceIn(min(size / 2, 0.5), max(1 - size / 2, 0.5))
    val home = if (onMain) 0.5 to 0.5 else home(size.first, clip.position.first) to home(size.second, clip.position.second)
    // The box around it once zoomed and turned.
    val width = size.first * look.zoom * frameWidth
    val height = size.second * look.zoom * frameHeight
    val turn = Math.toRadians(look.rotation)
    val (sin, cos) = abs(sin(turn)) to abs(cos(turn))
    fun place(to: Double?, size: Double, home: Double, now: Double) = if (to == null) now else size / 2 + (1 - size) * to - home
    return Pair(
        place(x, (width * cos + height * sin) / frameWidth, home.first, look.offset.first),
        place(y, (width * sin + height * cos) / frameHeight, home.second, look.offset.second),
    )
}

// --- Crop ------------------------------------------------------------------

private val cropShapes = listOf(null, "16:9" to 16 / 9.0, "9:16" to 9 / 16.0, "1:1" to 1.0, "4:5" to 0.8, "4:3" to 4 / 3.0)

/** The least of a picture's width or height that stays. */
private const val MIN_LEFT = 0.05

private fun cropPatch(crop: Crop) =
    patch("crop" to patch("left" to crop.left, "right" to crop.right, "top" to crop.top, "bottom" to crop.bottom))

/** The largest crop in a [ratio], around the middle of a picture [shape] wide for its height. */
internal fun cropTo(shape: Double, ratio: Double?): Crop {
    if (ratio == null) return Crop()
    val across = (1 - min(ratio / shape, 1.0)) / 2
    val down = (1 - min(shape / ratio, 1.0)) / 2
    return Crop(left = across, right = across, top = down, bottom = down)
}

@Composable
private fun CropSettings(chosen: Chosen) {
    val editor = chosen.editor
    fun shapeOf(clip: Clip) =
        editor.timeline.mediaOf(clip)?.takeIf { it.width > 0 && it.height > 0 }?.let { it.width.toDouble() / it.height }

    fun ready(clip: Clip, choice: Int) = shapeOf(clip)?.let { cropTo(it, cropShapes[choice]?.second) }

    val shape = chosen.shared { clip ->
        val crop = clip.look.crop
        cropShapes.indices.firstOrNull { choice ->
            val ready = ready(clip, choice)
            ready != null && listOf(
                crop.left - ready.left, crop.right - ready.right, crop.top - ready.top, crop.bottom - ready.bottom,
            ).all { abs(it) < 1e-3 }
        }
    }
    val whole = stringResource(R.string.look_crop_original)
    ChipRow(
        cropShapes.mapIndexed { index, choice -> (choice?.first ?: whole) to index },
        shape,
        { choice -> chosen.look { clip, _ -> ready(clip, choice)?.let(::cropPatch) } },
    )

    val crop = chosen.clip.look.crop
    @Composable
    fun Side(@StringRes label: Int, name: String, value: Double, opposite: Double) = ValueSlider(
        stringResource(label),
        value.toFloat(),
        { cut -> chosen.look(live = true) { _, _ -> patch("crop" to patch(name to cut)) } },
        range = 0f..(1 - MIN_LEFT - opposite).toFloat().coerceAtLeast(0f),
        default = 0f,
        onFinished = editor::endLive,
    )
    Side(R.string.look_crop_left, "left", crop.left, crop.right)
    Side(R.string.look_crop_right, "right", crop.right, crop.left)
    Side(R.string.look_crop_top, "top", crop.top, crop.bottom)
    Side(R.string.look_crop_bottom, "bottom", crop.bottom, crop.top)
}

// --- Mask ------------------------------------------------------------------------

@DrawableRes
private fun maskIcon(shape: String): Int = when (shape) {
    "Linear" -> R.drawable.ic_minus
    "Mirror" -> R.drawable.ic_align_center
    "Circle" -> R.drawable.ic_circle
    "Rectangle" -> R.drawable.ic_square
    "Heart" -> R.drawable.ic_heart
    "Star" -> R.drawable.ic_star
    else -> R.drawable.ic_square_dashed
}

@Composable
fun MaskPanel(editor: Editor, onClose: () -> Unit) {
    // Only masks there are: a slider doesn't put one on the other clips.
    fun Chosen.mask(live: Boolean = false, vararg fields: Pair<String, Any?>) =
        look(live) { _, look -> look.mask?.let { patch("mask" to patch(*fields)) } }

    LookPanel(
        editor, R.string.look_mask, onClose,
        onReset = { chosen ->
            val rest = Mask()
            chosen.mask(
                false, "center" to rest.center, "size" to rest.size, "rotation" to rest.rotation,
                "feather" to rest.feather, "invert" to rest.invert, "corner" to rest.corner,
            )
        },
    ) { chosen ->
        IconChoices(
            listOf(IconChoice(NONE, stringResource(R.string.look_no_mask), R.drawable.ic_x)) +
                editor.catalog.masks.map { IconChoice(it.value, it.label, maskIcon(it.value)) },
            chosen.shared { it.look.mask?.shape ?: NONE },
            { shape -> chosen.look { _, _ -> patch("mask" to if (shape == NONE) null else patch("shape" to shape)) } },
        )
        val mask = chosen.clip.look.mask
        if (mask == null) {
            Hint(stringResource(R.string.look_mask_hint))
            return@LookPanel
        }

        @Composable
        fun Slider(
            @StringRes label: Int,
            value: Double,
            range: ClosedFloatingPointRange<Float>,
            default: Float,
            format: (Float) -> String = ::percent,
            change: (Mask, Double) -> Pair<String, Any?>,
        ) = ValueSlider(
            stringResource(label),
            value.toFloat(),
            { to -> chosen.look(live = true) { _, look -> look.mask?.let { patch("mask" to patch(change(it, to.toDouble()))) } } },
            range = range,
            default = default,
            format = format,
            onFinished = editor::endLive,
        )

        val sized = mask.shape != "Linear"
        if (sized && mask.shape != "Mirror") {
            Slider(R.string.look_width, mask.size.first, 0.02f..2f, 0.6f) { now, to -> "size" to now.size.copy(first = to) }
        }
        if (sized) Slider(R.string.look_height, mask.size.second, 0.02f..2f, 0.6f) { now, to -> "size" to now.size.copy(second = to) }
        Slider(R.string.look_feather, mask.feather, 0f..1f, 0f) { _, to -> "feather" to to }
        if (mask.shape == "Rectangle") Slider(R.string.look_corners, mask.corner, 0f..1f, 0f) { _, to -> "corner" to to }
        // From the middle of the picture, as for the clip itself.
        Slider(R.string.look_position_x, mask.center.first - 0.5, -1f..1f, 0f) { now, to -> "center" to now.center.copy(first = to + 0.5) }
        Slider(R.string.look_position_y, mask.center.second - 0.5, -1f..1f, 0f) { now, to -> "center" to now.center.copy(second = to + 0.5) }
        Slider(R.string.look_rotation, mask.rotation, -180f..180f, 0f, ::degrees) { _, to -> "rotation" to min(to, 179.9) }
        SwitchRow(
            stringResource(R.string.look_mask_invert),
            mask.invert,
            { on -> chosen.mask(false, "invert" to on) },
        )
    }
}
