package app.opencut.android.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.opencut.android.R
import kotlin.math.abs
import kotlin.math.roundToInt

/** 0.5 as "50%". */
fun percent(value: Float): String = "${(value * 100).roundToInt()}%"

/**
 * A named value with its slider. Dragging anywhere on it moves the value by
 * as much as the finger moves, so touching it never makes it jump. It
 * catches on [default] with a tick, and a double tap goes back there.
 *
 * [onChange] runs while the finger moves, for the live preview;
 * [onFinished] runs once after a drag or a reset.
 */
@Composable
fun ValueSlider(
    label: String,
    value: Float,
    onChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    range: ClosedFloatingPointRange<Float> = 0f..1f,
    default: Float? = null,
    format: (Float) -> String = ::percent,
    enabled: Boolean = true,
    track: Brush? = null,
    onFinished: () -> Unit = {},
) {
    val span = (range.endInclusive - range.start).coerceAtLeast(1e-6f)
    val tick = rememberTick()
    val now by rememberUpdatedState(value)
    val change by rememberUpdatedState(onChange)
    val finished by rememberUpdatedState(onFinished)
    var width by remember { mutableIntStateOf(1) }
    // Where the finger is, before catching on the default.
    var raw by remember { mutableFloatStateOf(value) }
    var sent by remember { mutableFloatStateOf(value) }
    // The engine answers a little later: under the finger, what was sent is shown.
    var dragging by remember { mutableStateOf(false) }
    val shown = if (dragging) sent else value

    fun move(to: Float) {
        val next = if (default != null && abs(to - default) < span * 0.015f) default else to
        if (next == sent) return
        if (next == default) tick()
        sent = next
        change(next)
    }

    fun reset() {
        if (default == null || default == now) return
        tick()
        change(default)
        finished()
    }

    val resetLabel = stringResource(R.string.shell_reset)
    Column(
        modifier
            .fillMaxWidth()
            .heightIn(min = Space.touch)
            .alpha(if (enabled) 1f else 0.4f)
            // At the screen's edges the drag is ours, not the Back gesture's.
            .systemGestureExclusion()
            .clearAndSetSemantics {
                contentDescription = label
                stateDescription = format(shown)
                progressBarRangeInfo = ProgressBarRangeInfo(shown.coerceIn(range), range)
                if (enabled) {
                    setProgress { target ->
                        change(target.coerceIn(range))
                        finished()
                        true
                    }
                    if (default != null) {
                        customActions = listOf(CustomAccessibilityAction(resetLabel) { reset(); true })
                    }
                } else {
                    disabled()
                }
            }
            .pointerInput(enabled, default) {
                if (enabled && default != null) detectTapGestures(onDoubleTap = { reset() })
            }
            .draggable(
                rememberDraggableState { pixels ->
                    raw = (raw + pixels / width * span).coerceIn(range)
                    move(raw)
                },
                Orientation.Horizontal,
                enabled,
                onDragStarted = {
                    raw = now
                    sent = now
                    dragging = true
                },
                onDragStopped = {
                    finished()
                    dragging = false
                },
            ),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                label,
                Modifier.weight(1f),
                color = Palette.MutedForeground,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                format(shown),
                Modifier.padding(start = Space.sm),
                color = if (default != null && shown != default) Palette.Primary else Palette.Foreground,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
        Canvas(Modifier.fillMaxWidth().height(28.dp).onSizeChanged { width = it.width.coerceAtLeast(1) }) {
            val thumb = 9.dp.toPx()
            val line = if (track == null) 4.dp.toPx() else 12.dp.toPx()
            val top = (size.height - line) / 2
            val radius = CornerRadius(line / 2)
            fun x(at: Float) = thumb + (at.coerceIn(range) - range.start) / span * (size.width - 2 * thumb)
            if (track != null) {
                drawRoundRect(track, Offset(0f, top), Size(size.width, line), radius)
            } else {
                drawRoundRect(Palette.Accent, Offset(0f, top), Size(size.width, line), radius)
                // Filled from the default, so a value that goes both ways reads as more or less.
                val from = if (default != null && default > range.start) x(default) else 0f
                val to = x(shown)
                drawRoundRect(Palette.Primary, Offset(minOf(from, to), top), Size(abs(to - from), line), radius)
                if (from > 0f && default!! < range.endInclusive) {
                    drawCircle(Palette.MutedForeground, 2.5.dp.toPx(), Offset(from, center.y))
                }
            }
            drawCircle(Color.Black.copy(alpha = 0.35f), thumb + 1.dp.toPx(), Offset(x(shown), center.y))
            drawCircle(Palette.Foreground, thumb, Offset(x(shown), center.y))
        }
    }
}
