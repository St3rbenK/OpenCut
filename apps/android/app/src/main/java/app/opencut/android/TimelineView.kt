package app.opencut.android

import android.graphics.Paint
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.roundToInt

val Accent = Color(0xFF2FE6DC)
private val ClipColor = Color(0xFF2B6CB0)
private val AudioColor = Color(0xFF2F855A)
private val OverlayColor = Color(0xFF6B46C1)
private val CaptionColor = Color(0xFFB7791F)
private val TextColor = Color(0xFFD53F8C)

/** Something on the timeline that can be tapped. */
private sealed interface Hit {
    data class OnClip(val clip: Clip) : Hit
    data class OnCaption(val item: Item) : Hit
    data class OnText(val item: Item) : Hit
    data class OnCut(val clip: Clip) : Hit
    data object Add : Hit
    data object Empty : Hit
}

/**
 * CapCut's mobile timeline: the playhead stays in the middle and the tracks
 * slide under it. Drag to scrub, pinch to zoom, tap to select, drag the
 * edges of the selected clip to trim it.
 */
@Composable
fun TimelineView(editor: Editor, onAdd: () -> Unit, onCut: (Clip) -> Unit, modifier: Modifier = Modifier) {
    val timeline = editor.timeline
    val density = LocalDensity.current
    var pixelsPerSecond by remember { mutableFloatStateOf(with(density) { 64.dp.toPx() }) }
    var trimPreview by remember { mutableStateOf<Pair<Clip, Pair<Boolean, Double>>?>(null) }

    val ruler = with(density) { 22.dp.toPx() }
    val textRow = with(density) { 24.dp.toPx() }
    val laneRow = with(density) { 34.dp.toPx() }
    val mainRow = with(density) { 56.dp.toPx() }
    val gap = with(density) { 6.dp.toPx() }
    val handle = with(density) { 14.dp.toPx() }
    val overlays = timeline.lanes.filter { it.kind == "overlay" }.reversed()
    val audios = timeline.lanes.filter { it.kind == "audio" }

    // Rows top to bottom: texts, overlays, main, audio lanes, captions.
    data class Row(val top: Float, val height: Float)
    val rows = remember(timeline, density) {
        var y = ruler + gap
        val texts = Row(y, textRow).also { y += textRow + gap }
        val overlayRows = overlays.map { Row(y, laneRow).also { y += laneRow + gap } }
        val main = Row(y, mainRow).also { y += mainRow + gap }
        val audioRows = audios.map { Row(y, laneRow).also { y += laneRow + gap } }
        val captions = Row(y, textRow).also { y += textRow + gap }
        listOf(texts, main, captions) + overlayRows + audioRows to y
    }
    val (rowList, totalHeight) = rows
    val textsRow = rowList[0]
    val mainR = rowList[1]
    val captionsRow = rowList[2]
    val overlayRows = rowList.subList(3, 3 + overlays.size)
    val audioRows = rowList.subList(3 + overlays.size, rowList.size)

    fun x(time: Double, width: Float) = width / 2f + ((time - editor.playhead) * pixelsPerSecond).toFloat()
    fun time(x: Float, width: Float) = editor.playhead + (x - width / 2f) / pixelsPerSecond

    fun hit(position: Offset, width: Float): Hit {
        val inRow = { row: Row -> position.y in row.top..(row.top + row.height) }
        val at = time(position.x, width)
        if (inRow(mainR)) {
            val end = timeline.main.lastOrNull()?.end ?: 0.0
            val addLeft = x(end, width) + gap
            if (position.x in addLeft..(addLeft + mainRow)) return Hit.Add
            timeline.main.zipWithNext().forEach { (a, _) ->
                if (abs(position.x - x(a.end, width)) < handle * 0.8f) return Hit.OnCut(a)
            }
            timeline.main.firstOrNull { at >= it.start && at < it.end }?.let { return Hit.OnClip(it) }
        }
        overlays.zip(overlayRows).plus(audios.zip(audioRows)).forEach { (lane, row) ->
            if (inRow(row)) lane.clips.firstOrNull { at >= it.start && at < it.end }?.let { return Hit.OnClip(it) }
        }
        if (inRow(textsRow)) timeline.texts.firstOrNull { at >= it.start && at < it.end }?.let { return Hit.OnText(it) }
        if (inRow(captionsRow)) timeline.captions.firstOrNull { at >= it.start && at < it.end }?.let { return Hit.OnCaption(it) }
        return Hit.Empty
    }

    val labelPaint = remember {
        Paint().apply {
            color = android.graphics.Color.WHITE
            isAntiAlias = true
        }
    }
    val rulerPaint = remember {
        Paint().apply {
            color = android.graphics.Color.argb(150, 255, 255, 255)
            isAntiAlias = true
        }
    }

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(with(density) { totalHeight.toDp() })
            .pointerInput(timeline) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val width = size.width.toFloat()
                    val selected = timeline.selectedClip
                    // Grabbing an edge of the selected clip trims it.
                    val edge = selected?.let { clip ->
                        val row = if (timeline.main.any { it.id == clip.id }) mainR else {
                            val lane = timeline.laneOf(clip)
                            val index = overlays.indexOf(lane)
                            if (index >= 0) overlayRows[index] else audioRows.getOrNull(audios.indexOf(lane))
                        }
                        val inRow = row != null && down.position.y in row.top..(row.top + row.height)
                        when {
                            !inRow -> null
                            abs(down.position.x - x(clip.start, width)) < handle -> true
                            abs(down.position.x - x(clip.end, width)) < handle -> false
                            else -> null
                        }
                    }
                    var moved = 0f
                    if (selected != null && edge != null) {
                        var dragged = 0f
                        while (true) {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull() ?: break
                            if (!change.pressed) break
                            dragged += change.positionChange().x
                            change.consume()
                            trimPreview = selected to (edge to (dragged / pixelsPerSecond).toDouble())
                        }
                        trimPreview = null
                        val delta = (dragged / pixelsPerSecond).toDouble()
                        if (abs(delta) > 0.01) {
                            editor.op("trim", "id" to selected.id, "edge" to if (edge) "start" else "end", "delta" to delta)
                        }
                        return@awaitEachGesture
                    }
                    // Otherwise: scrub with one finger, zoom with two.
                    while (true) {
                        val event = awaitPointerEvent()
                        if (event.changes.none { it.pressed }) break
                        val zoom = event.calculateZoom()
                        val pan = event.calculatePan()
                        moved += abs(pan.x)
                        if (zoom != 1f) {
                            pixelsPerSecond = (pixelsPerSecond * zoom).coerceIn(4f, 2000f)
                        }
                        if (pan.x != 0f) {
                            if (editor.playing) editor.pause()
                            editor.seek(editor.playhead - pan.x / pixelsPerSecond)
                        }
                        event.changes.forEach { it.consume() }
                    }
                    if (moved < 10f) {
                        when (val target = hit(down.position, width)) {
                            is Hit.OnClip -> editor.op("select", "kind" to "clip", "id" to target.clip.id)
                            is Hit.OnCaption -> editor.op("select", "kind" to "caption", "id" to target.item.id)
                            is Hit.OnText -> editor.op("select", "kind" to "text", "id" to target.item.id)
                            is Hit.OnCut -> onCut(target.clip)
                            Hit.Add -> onAdd()
                            Hit.Empty -> editor.op("select", "kind" to "none")
                        }
                    }
                }
            },
    ) {
        val width = size.width
        // Ruler.
        val step = listOf(0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0)
            .firstOrNull { it * pixelsPerSecond >= 70f } ?: 600.0
        rulerPaint.textSize = 10.dp.toPx()
        // Labels every other tick (whole seconds at the finest zoom), dots
        // in between, like CapCut.
        val first = (time(0f, width) / step).toLong().coerceAtLeast(0)
        var n = first
        while (x(n * step, width) < width) {
            val tick = n * step
            val tx = x(tick, width)
            if (n % 2 == 0L) {
                drawLine(Color.White.copy(alpha = 0.3f), Offset(tx, ruler - 6.dp.toPx()), Offset(tx, ruler), 1.dp.toPx())
                drawContext.canvas.nativeCanvas.drawText(formatTime(tick).substringBefore('.'), tx + 3.dp.toPx(), ruler - 8.dp.toPx(), rulerPaint)
            } else {
                drawCircle(Color.White.copy(alpha = 0.4f), 1.5.dp.toPx(), Offset(tx, ruler - 3.dp.toPx()))
            }
            n++
        }
        labelPaint.textSize = 11.dp.toPx()

        fun DrawScope.block(start: Double, end: Double, row: Row, color: Color, label: String, selected: Boolean, picture: android.graphics.Bitmap? = null) {
            val left = x(start, width)
            val right = x(end, width)
            if (right < 0 || left > width) return
            val rect = Rect(left + 1f, row.top, right - 1f, row.top + row.height)
            val radius = CornerRadius(6.dp.toPx())
            drawRoundRect(color, rect.topLeft, rect.size, radius)
            if (picture != null) {
                // Thumbnails tiled along the clip, like CapCut's film strip.
                val tile = row.height * picture.width / picture.height.coerceAtLeast(1)
                val image = picture.asImageBitmap()
                clipRect(rect.left, rect.top, rect.right, rect.bottom) {
                    var tx = rect.left
                    while (tx < rect.right) {
                        drawImage(image, IntOffset.Zero, IntSize(picture.width, picture.height), IntOffset(tx.roundToInt(), rect.top.roundToInt()), IntSize(tile.roundToInt(), row.height.roundToInt()))
                        tx += tile
                    }
                }
            }
            clipRect(rect.left, rect.top, rect.right, rect.bottom) {
                drawContext.canvas.nativeCanvas.drawText(label, rect.left + 6.dp.toPx(), rect.top + row.height / 2 + 4.dp.toPx(), labelPaint)
            }
            if (selected) {
                drawRoundRect(Color.White, rect.topLeft, rect.size, radius, style = Stroke(2.dp.toPx()))
                drawRoundRect(Color.White, Offset(rect.left, rect.top), Size(handle * 0.6f, rect.height), radius)
                drawRoundRect(Color.White, Offset(rect.right - handle * 0.6f, rect.top), Size(handle * 0.6f, rect.height), radius)
            }
        }

        fun shown(clip: Clip): Pair<Double, Double> {
            val preview = trimPreview
            if (preview == null || preview.first.id != clip.id) return clip.start to clip.end
            val (isStart, delta) = preview.second
            return if (isStart) (clip.start + delta) to clip.end else clip.start to (clip.end + delta)
        }

        timeline.texts.forEach { block(it.start, it.end, textsRow, TextColor, it.text, it.selected) }
        overlays.zip(overlayRows).forEach { (lane, row) ->
            lane.clips.forEach { clip ->
                val (s, e) = shown(clip)
                block(s, e, row, OverlayColor.copy(alpha = if (lane.muted) 0.5f else 1f), speedLabel(clip), timeline.selected == clip.id, editor.thumbnail(clip.media))
            }
        }
        timeline.main.forEach { clip ->
            val (s, e) = shown(clip)
            block(s, e, mainR, ClipColor, speedLabel(clip), timeline.selected == clip.id, if (clip.hasVideo) editor.thumbnail(clip.media) else null)
        }
        // Transition marks on cuts.
        timeline.main.zipWithNext().forEach { (a, _) ->
            val cx = x(a.end, width)
            val side = 16.dp.toPx()
            drawRoundRect(
                if (a.transition != null) Accent else Color.White,
                Offset(cx - side / 2, mainR.top + mainR.height / 2 - side / 2),
                Size(side, side),
                CornerRadius(3.dp.toPx()),
            )
        }
        // CapCut's "+" at the end of the main track.
        val end = timeline.main.lastOrNull()?.end ?: 0.0
        val addLeft = x(end, width) + gap
        drawRoundRect(Color.White, Offset(addLeft, mainR.top + (mainR.height - mainRow * 0.8f) / 2), Size(mainRow * 0.8f, mainRow * 0.8f), CornerRadius(6.dp.toPx()))
        drawLine(Color.Black, Offset(addLeft + mainRow * 0.25f, mainR.top + mainR.height / 2), Offset(addLeft + mainRow * 0.55f, mainR.top + mainR.height / 2), 3.dp.toPx())
        drawLine(Color.Black, Offset(addLeft + mainRow * 0.4f, mainR.top + mainR.height / 2 - mainRow * 0.15f), Offset(addLeft + mainRow * 0.4f, mainR.top + mainR.height / 2 + mainRow * 0.15f), 3.dp.toPx())

        audios.zip(audioRows).forEach { (lane, row) ->
            lane.clips.forEach { clip ->
                val (s, e) = shown(clip)
                block(s, e, row, AudioColor.copy(alpha = if (lane.muted) 0.5f else 1f), speedLabel(clip), timeline.selected == clip.id)
                drawWaveform(editor.waveform(clip.media), clip, s, e, row.top, row.height, width) { t -> x(t, width) }
            }
        }
        timeline.captions.forEach { block(it.start, it.end, captionsRow, CaptionColor, it.text, it.selected) }

        // The playhead, fixed in the middle.
        drawLine(Color.White, Offset(width / 2, 0f), Offset(width / 2, size.height), 2.dp.toPx())
    }
}

private fun speedLabel(clip: Clip): String {
    if (abs(clip.speed - 1.0) < 1e-6) return clip.name
    val speed = "%.2f".format(java.util.Locale.ROOT, clip.speed).trimEnd('0').trimEnd('.')
    return "${speed}× ${clip.name}"
}

private fun DrawScope.drawWaveform(
    peaks: FloatArray,
    clip: Clip,
    start: Double,
    end: Double,
    top: Float,
    height: Float,
    width: Float,
    x: (Double) -> Float,
) {
    if (peaks.isEmpty()) return
    val left = x(start).coerceAtLeast(0f)
    val right = x(end).coerceAtMost(width)
    var px = left
    val step = 3.dp.toPx()
    while (px < right) {
        val t = start + (px - x(start)) / (x(end) - x(start)) * (end - start)
        val source = clip.sourceStart + (t - clip.start) * clip.speed
        val index = (source * 50).toInt().coerceIn(0, peaks.size - 1)
        val bar = peaks[index] * height * 0.8f
        drawLine(Color.White.copy(alpha = 0.5f), Offset(px, top + height / 2 - bar / 2), Offset(px, top + height / 2 + bar / 2), 1.5.dp.toPx())
        px += step
    }
}
