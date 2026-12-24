package app.opencut.android.ui

import android.view.HapticFeedbackConstants
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** One line that gets smaller rather than lose its end: long words, large fonts. Past [SMALLEST] it takes a second line. */
@Composable
fun FitText(text: String, color: Color, style: TextStyle, modifier: Modifier = Modifier) {
    val density = LocalDensity.current
    var size by remember(text, style, density) { mutableFloatStateOf(1f) }
    val smallest = size <= SMALLEST
    Text(
        text, modifier,
        color = color,
        style = style.copy(fontSize = style.fontSize * size),
        textAlign = if (smallest) TextAlign.Center else null,
        maxLines = if (smallest) 2 else 1,
        overflow = TextOverflow.Ellipsis,
        onTextLayout = { if (!smallest && it.isLineEllipsized(0)) size -= 0.05f },
    )
}

private const val SMALLEST = 0.76f

/** A short tick under the finger: a snap, a value back at its default. */
@Composable
fun rememberTick(): () -> Unit {
    val view = LocalView.current
    return remember(view) { { view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK) } }
}

/** An icon alone in a 48dp touch target; [description] is what a screen reader says. */
@Composable
fun IconAction(
    @DrawableRes icon: Int,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    tint: Color = Palette.Foreground,
    iconSize: Dp = 22.dp,
) {
    IconButton(onClick, modifier.size(Space.touch), enabled) {
        Icon(
            painterResource(icon),
            description,
            Modifier.size(iconSize),
            tint = if (enabled) tint else Palette.MutedForeground.copy(alpha = 0.4f),
        )
    }
}

/** A tool of the bottom toolbar: icon over label. [active] marks one that is on. */
@Composable
fun ToolButton(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    active: Boolean = false,
    tint: Color = Palette.Foreground,
) {
    val color = if (active) Palette.Primary else tint
    Column(
        modifier
            .widthIn(min = 64.dp, max = 96.dp)
            .heightIn(min = 56.dp)
            .clip(Radius.md)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .semantics { if (active) selected = true }
            .alpha(if (enabled) 1f else 0.4f)
            .padding(horizontal = 6.dp, vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterVertically),
    ) {
        Icon(painterResource(icon), null, Modifier.size(22.dp), tint = color)
        FitText(label, color, MaterialTheme.typography.labelSmall)
    }
}

/** The row the tools sit in; it scrolls sideways. Wrap it in `key(…)` so each set of tools starts at its first one. */
@Composable
fun ToolStrip(modifier: Modifier = Modifier, scroll: ScrollState = rememberScrollState(), content: @Composable RowScope.() -> Unit) {
    Row(
        modifier
            .fillMaxWidth()
            .horizontalScroll(scroll)
            .padding(horizontal = Space.sm, vertical = Space.xs),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        content = content,
    )
}

@Composable
fun PrimaryButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    @DrawableRes icon: Int? = null,
) = FilledButton(label, onClick, modifier, enabled, icon, Palette.Primary, Palette.OnPrimary)

@Composable
fun SecondaryButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    @DrawableRes icon: Int? = null,
) = FilledButton(label, onClick, modifier, enabled, icon, Palette.Secondary, Palette.Foreground)

@Composable
private fun FilledButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
    @DrawableRes icon: Int?,
    container: Color,
    content: Color,
) {
    Button(
        onClick,
        modifier.heightIn(min = Space.touch),
        enabled,
        shape = Radius.md,
        colors = ButtonDefaults.buttonColors(containerColor = container, contentColor = content),
        contentPadding = PaddingValues(horizontal = Space.lg, vertical = Space.sm),
    ) {
        if (icon != null) Icon(painterResource(icon), null, Modifier.padding(end = Space.sm).size(20.dp))
        Text(label, textAlign = TextAlign.Center)
    }
}

/** One choice out of a few, in a row that scrolls sideways. Nothing is lit when [selected] is null. */
@Composable
fun <T> ChipRow(
    options: List<Pair<String, T>>,
    selected: T?,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        options.forEach { (label, value) ->
            val on = value == selected
            // The chip is drawn 36dp high in a 48dp target.
            Box(
                Modifier
                    .heightIn(min = Space.touch)
                    .clip(Radius.md)
                    .selectable(on, role = Role.RadioButton) { onSelect(value) },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .heightIn(min = 36.dp)
                        .clip(Radius.md)
                        .background(if (on) Palette.Primary else Palette.Secondary)
                        .padding(horizontal = 14.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label,
                        color = if (on) Palette.OnPrimary else Palette.Foreground,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** The parts of a panel. Few tabs share the width; many scroll. */
@Composable
fun SegmentedTabs(labels: List<String>, selected: Int, onSelect: (Int) -> Unit, modifier: Modifier = Modifier) {
    val share = labels.size <= 3
    Row(
        modifier
            .fillMaxWidth()
            .then(if (share) Modifier else Modifier.horizontalScroll(rememberScrollState()))
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        labels.forEachIndexed { index, label ->
            val on = index == selected
            Box(
                Modifier
                    .then(if (share) Modifier.weight(1f) else Modifier)
                    .heightIn(min = Space.touch)
                    .clip(Radius.md)
                    .selectable(on, role = Role.Tab) { onSelect(index) }
                    .padding(vertical = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .then(if (share) Modifier.fillMaxWidth() else Modifier)
                        .heightIn(min = 36.dp)
                        .clip(Radius.md)
                        .background(if (on) Palette.Accent else Color.Transparent)
                        .padding(horizontal = Space.md),
                    contentAlignment = Alignment.Center,
                ) {
                    FitText(label, if (on) Palette.Foreground else Palette.MutedForeground, MaterialTheme.typography.labelLarge)
                }
            }
        }
    }
}

/**
 * Looks to pick from, as picture cards with a ring on the chosen one, or
 * with [isOn] on several. It scrolls by itself: use it in a
 * `PanelFrame(scroll = false)`.
 */
@Composable
fun <T> PickGrid(
    items: List<T>,
    selected: T?,
    onPick: (T) -> Unit,
    label: @Composable (T) -> String,
    modifier: Modifier = Modifier,
    cellWidth: Dp = 76.dp,
    pictureRatio: Float = 1f,
    isOn: ((T) -> Boolean)? = null,
    picture: @Composable (T) -> Unit,
) {
    LazyVerticalGrid(
        GridCells.Adaptive(cellWidth),
        modifier.fillMaxSize().selectableGroup(),
        contentPadding = PaddingValues(bottom = Space.lg),
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
        verticalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        items(items) { item ->
            val on = isOn?.invoke(item) ?: (item == selected)
            val role = if (isOn == null) Role.RadioButton else Role.Checkbox
            Column(
                Modifier
                    .clip(Radius.md)
                    .selectable(on, role = role) { onPick(item) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .aspectRatio(pictureRatio)
                        .clip(Radius.md)
                        .background(Palette.Secondary)
                        .border(2.dp, if (on) Palette.Primary else Color.Transparent, Radius.md),
                    contentAlignment = Alignment.Center,
                ) { picture(item) }
                FitText(
                    label(item),
                    if (on) Palette.Primary else Palette.MutedForeground,
                    MaterialTheme.typography.labelSmall,
                    Modifier.padding(horizontal = 2.dp, vertical = Space.xs),
                )
            }
        }
    }
}

/** An on/off setting; the whole row is the target. */
@Composable
fun SwitchRow(
    label: String,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    hint: String? = null,
    enabled: Boolean = true,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .toggleable(checked, enabled, Role.Switch, onChange)
            .alpha(if (enabled) 1f else 0.4f),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, color = Palette.Foreground, style = MaterialTheme.typography.bodyMedium)
            if (hint != null) Hint(hint)
        }
        Switch(
            checked,
            onCheckedChange = null,
            enabled = enabled,
            colors = SwitchDefaults.colors(
                checkedTrackColor = Palette.Primary,
                checkedThumbColor = Palette.OnPrimary,
                uncheckedTrackColor = Palette.Secondary,
                uncheckedThumbColor = Palette.MutedForeground,
                uncheckedBorderColor = Color.Transparent,
            ),
        )
    }
}

/** The name of a group of controls. */
@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.padding(top = Space.sm).semantics { heading() },
    color = Palette.MutedForeground,
    style = MaterialTheme.typography.labelMedium,
)

/** A line that explains, in small quiet letters. */
@Composable
fun Hint(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier, color = Palette.MutedForeground, style = MaterialTheme.typography.bodySmall)

/** What a list shows while there is nothing in it. */
@Composable
fun EmptyState(
    @DrawableRes icon: Int,
    title: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
    action: (@Composable () -> Unit)? = null,
) {
    Column(
        modifier.fillMaxWidth().padding(Space.xl),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        Icon(painterResource(icon), null, Modifier.size(32.dp), tint = Palette.MutedForeground)
        Text(title, color = Palette.Foreground, style = MaterialTheme.typography.titleSmall, textAlign = TextAlign.Center)
        if (hint != null) {
            Text(hint, color = Palette.MutedForeground, style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center)
        }
        action?.invoke()
    }
}
