package app.opencut.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.opencut.android.R
import kotlin.math.roundToInt

/** Colours to start from, as 0xRRGGBB like the engine's. */
val DefaultSwatches = listOf(
    0xFFFFFFL, 0x000000L, 0xFB794AL, 0xFF453AL, 0xFFD60AL, 0x32D74BL, 0x40C8E0L, 0x0A84FFL, 0x7D5CFFL, 0xFF6FB5L,
)

fun hex(color: Long): String = "%06X".format(color and 0xFFFFFF)

/** 0xRRGGBB from the engine as a colour to draw with. */
fun rgb(color: Long): Color = Color(0xFF000000 or (color and 0xFFFFFF))

/** Round colours to tap, with a ring on the chosen one. */
@Composable
fun SwatchRow(
    color: Long?,
    onPick: (Long) -> Unit,
    modifier: Modifier = Modifier,
    swatches: List<Long> = DefaultSwatches,
) {
    Row(modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).selectableGroup()) {
        swatches.forEach { swatch ->
            val on = swatch == color
            Box(
                Modifier
                    .size(Space.touch)
                    .clip(CircleShape)
                    .selectable(on, role = Role.RadioButton) { onPick(swatch) }
                    .semantics { contentDescription = "#${hex(swatch)}" }
                    .padding(6.dp)
                    .border(2.dp, if (on) Palette.Primary else Color.Transparent, CircleShape)
                    .padding(Space.xs)
                    .clip(CircleShape)
                    .background(rgb(swatch))
                    .border(1.dp, Palette.Input, CircleShape),
            )
        }
    }
}

/**
 * Any colour: swatches, then hue, saturation, brightness and the hex code.
 * [onChange] runs live; [onFinished] once per tap, drag or typed code.
 */
@Composable
fun ColorPicker(
    color: Long,
    onChange: (Long) -> Unit,
    modifier: Modifier = Modifier,
    swatches: List<Long> = DefaultSwatches,
    onFinished: () -> Unit = {},
) {
    // Kept as hue, saturation and value: a grey has no hue to read back.
    var hsv by remember { mutableStateOf(toHsv(color)) }
    var seen by remember { mutableStateOf(color) }
    if (color != seen) {
        seen = color
        if (fromHsv(hsv) != color and 0xFFFFFF) hsv = toHsv(color)
    }

    fun set(next: Triple<Float, Float, Float>) {
        hsv = next
        onChange(fromHsv(next))
    }
    fun pick(next: Long) {
        onChange(next)
        onFinished()
    }
    val (hue, saturation, brightness) = hsv
    fun shade(h: Float, s: Float, v: Float) = Color.hsv(h.coerceIn(0f, 360f), s, v)

    Column(modifier.fillMaxWidth()) {
        SwatchRow(color, ::pick, swatches = swatches)
        ValueSlider(
            stringResource(R.string.shell_hue), hue, { set(hsv.copy(first = it)) },
            range = 0f..360f,
            format = { "${it.roundToInt()}°" },
            track = Brush.horizontalGradient((0..6).map { shade(it * 60f, 1f, 1f) }),
            onFinished = onFinished,
        )
        ValueSlider(
            stringResource(R.string.shell_saturation), saturation, { set(hsv.copy(second = it)) },
            track = Brush.horizontalGradient(listOf(shade(hue, 0f, brightness), shade(hue, 1f, brightness))),
            onFinished = onFinished,
        )
        ValueSlider(
            stringResource(R.string.shell_brightness), brightness, { set(hsv.copy(third = it)) },
            track = Brush.horizontalGradient(listOf(Color.Black, shade(hue, saturation, 1f))),
            onFinished = onFinished,
        )
        HexField(color, ::pick)
    }
}

@Composable
private fun HexField(color: Long, onPick: (Long) -> Unit) {
    val focus = LocalFocusManager.current
    var typed by remember { mutableStateOf(hex(color)) }
    var focused by remember { mutableStateOf(false) }
    // Follows the colour, except under the person's fingers.
    LaunchedEffect(color, focused) { if (!focused) typed = hex(color) }
    val name = stringResource(R.string.shell_hex)
    Row(
        Modifier
            .padding(top = Space.sm)
            .heightIn(min = Space.touch)
            .clip(Radius.md)
            .background(Palette.Secondary)
            .padding(horizontal = Space.md),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp).clip(Radius.sm).background(rgb(color)).border(1.dp, Palette.Input, Radius.sm))
        Hint("#", Modifier.padding(start = Space.sm, end = 2.dp))
        BasicTextField(
            typed,
            { text ->
                typed = text.uppercase().filter { it in "0123456789ABCDEF" }.take(6)
                if (typed.length == 6) onPick(typed.toLong(16))
            },
            Modifier
                .widthIn(min = 96.dp)
                .padding(vertical = Space.md)
                .semantics { contentDescription = name }
                .onFocusChanged { focused = it.isFocused },
            singleLine = true,
            textStyle = MaterialTheme.typography.bodyMedium.copy(color = Palette.Foreground),
            cursorBrush = SolidColor(Palette.Primary),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Characters,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions { focus.clearFocus() },
        )
    }
}

private fun toHsv(color: Long): Triple<Float, Float, Float> {
    val out = FloatArray(3)
    android.graphics.Color.colorToHSV((0xFF000000 or color).toInt(), out)
    return Triple(out[0], out[1], out[2])
}

private fun fromHsv(hsv: Triple<Float, Float, Float>): Long =
    android.graphics.Color.HSVToColor(floatArrayOf(hsv.first, hsv.second, hsv.third)).toLong() and 0xFFFFFF
