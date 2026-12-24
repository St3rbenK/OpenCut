package app.opencut.android.panels

import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.opencut.android.Editor
import app.opencut.android.LocalEditorUi
import app.opencut.android.Panel
import app.opencut.android.R
import app.opencut.android.Shape
import app.opencut.android.patch
import app.opencut.android.ui.Hint
import app.opencut.android.ui.PanelFrame
import app.opencut.android.ui.PickGrid
import app.opencut.android.ui.SecondaryButton
import app.opencut.android.ui.Space
import app.opencut.android.ui.SwitchRow
import app.opencut.android.ui.ValueSlider
import app.opencut.android.ui.percent
import app.opencut.android.ui.rgb
import kotlin.math.roundToInt

private enum class ShapeTab(val label: Int) {
    Kind(R.string.text_tab_kind),
    Colors(R.string.text_tab_colors),
    Size(R.string.text_tab_size),
    Shadow(R.string.text_tab_shadow),
    Place(R.string.text_tab_place),
    Words(R.string.text_tab_words),
}

@DrawableRes
private fun shapeIcon(kind: String): Int = when (kind) {
    "Rectangle" -> R.drawable.ic_rectangle_horizontal
    "Rounded" -> R.drawable.ic_square
    "Circle" -> R.drawable.ic_circle
    "Line" -> R.drawable.ic_minus
    "Arrow" -> R.drawable.ic_arrow_right
    "Star" -> R.drawable.ic_star
    "SpeechBubble" -> R.drawable.ic_message_square
    else -> R.drawable.ic_shapes
}

/** Adds a shape at the playhead; with shapes selected, changes them. */
@Composable
fun ShapesPanel(editor: Editor, onClose: () -> Unit) {
    val ui = LocalEditorUi.current
    val items = editor.timeline.selectedItems.filter { it.shape != null }
    val shapes = items.mapNotNull { it.shape }
    KeepInSight(editor, items.firstOrNull())
    var tab by remember { mutableStateOf(ShapeTab.Kind) }
    val shown = if (shapes.isEmpty()) ShapeTab.Kind else tab
    val styling = Styling(editor, items)
    PanelFrame(
        stringResource(R.string.text_shapes),
        onClose,
        tabs = if (shapes.isEmpty()) emptyList() else ShapeTab.entries.map { stringResource(it.label) },
        tab = shown.ordinal,
        onTab = { tab = ShapeTab.entries[it] },
        onReset = if (shown == ShapeTab.Place) styling::resetPlace else null,
        scroll = shown != ShapeTab.Kind,
    ) {
        when (shown) {
            ShapeTab.Kind -> {
                val kinds = editor.catalog.shapes
                val now = shapes.map { it.kind }.distinct().singleOrNull()
                val color = items.firstOrNull()?.shape?.fill ?: 0xFFD60A
                if (shapes.isEmpty()) Hint(stringResource(R.string.text_shapes_hint))
                PickGrid(
                    kinds,
                    kinds.firstOrNull { it.value == now },
                    { if (shapes.isEmpty()) editor.addShape(it.value) else editor.setShape(patch("kind" to it.value)) },
                    { it.label },
                    Modifier.weight(1f),
                ) { Icon(painterResource(shapeIcon(it.value)), null, Modifier.size(32.dp), tint = rgb(color.toLong())) }
            }
            ShapeTab.Colors -> ShapeColors(editor, shapes)
            ShapeTab.Size -> ShapeSize(editor, shapes)
            ShapeTab.Shadow -> styling.ShadowTab()
            ShapeTab.Place -> styling.PlaceTab()
            ShapeTab.Words -> {
                Hint(stringResource(R.string.text_shape_words_hint))
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                    SecondaryButton(
                        stringResource(R.string.text_write), { ui.open(Panel.TextEdit) }, Modifier.weight(1f),
                        enabled = items.size == 1, icon = R.drawable.ic_pencil,
                    )
                    SecondaryButton(
                        stringResource(R.string.text_style), { ui.open(Panel.TextStyle) }, Modifier.weight(1f),
                        enabled = items.any { it.text.isNotBlank() }, icon = R.drawable.ic_palette,
                    )
                }
            }
        }
    }
}

@Composable
private fun ShapeColors(editor: Editor, shapes: List<Shape>) {
    val fills = shapes.map { it.fill }.distinct()
    val strokes = shapes.map { it.strokeWidth }.distinct()
    val filled = fills.all { it != null }
    SwitchRow(stringResource(R.string.text_filled), filled, { on ->
        when {
            on -> editor.setShape(patch("fill" to 0xFFD60A))
            // Without a fill or an outline there would be nothing left to see.
            strokes.any { it == 0.0 } -> editor.setShape(patch("fill" to null, "stroke_width" to 0.01))
            else -> editor.setShape(patch("fill" to null))
        }
    })
    if (filled) {
        ColorField(
            stringResource(R.string.text_color),
            fills.singleOrNull()?.toLong(),
            { color, live -> editor.setShape(patch("fill" to color), live) },
            editor::endLive,
        )
    }
    ShapeSlider(editor, stringResource(R.string.text_tab_outline), "stroke_width", strokes, editor.catalog.limits.shapeStroke, 0.0) {
        "%.1f%%".format(it * 100)
    }
    if (strokes != listOf(0.0)) {
        ColorField(
            stringResource(R.string.text_outline_color),
            shapes.map { it.strokeColor }.distinct().singleOrNull()?.toLong(),
            { color, live -> editor.setShape(patch("stroke_color" to color), live) },
            editor::endLive,
        )
    }
}

@Composable
private fun ShapeSize(editor: Editor, shapes: List<Shape>) {
    val line = shapes.all { it.kind == "Line" }
    ShapeSlider(
        editor, stringResource(if (line) R.string.text_length else R.string.text_width), "width",
        shapes.map { it.width }.distinct(), 0.02..2.0, null,
    ) { "${(it * 100).roundToInt()}%" }
    if (line) {
        ShapeSlider(
            editor, stringResource(R.string.text_thickness), "height", shapes.map { it.height }.distinct(), 0.005..0.1, 0.012,
        ) { "%.1f%%".format(it * 100) }
    } else {
        ShapeSlider(
            editor, stringResource(R.string.text_height), "height", shapes.map { it.height }.distinct(), 0.02..1.5, null, ::percent,
        )
    }
}

/** For one number of every selected shape; [values] are the different ones they have. */
@Composable
private fun ShapeSlider(
    editor: Editor,
    label: String,
    name: String,
    values: List<Double>,
    range: ClosedFloatingPointRange<Double>,
    default: Double?,
    format: (Float) -> String,
) {
    val now = values.first().toFloat()
    val mixed = stringResource(R.string.text_mixed)
    ValueSlider(
        label,
        now,
        { editor.setShape(patch(name to it), live = true) },
        range = range.start.toFloat()..range.endInclusive.toFloat(),
        default = default?.toFloat(),
        format = { if (values.size > 1 && it == now) mixed else format(it) },
        onFinished = editor::endLive,
    )
}
