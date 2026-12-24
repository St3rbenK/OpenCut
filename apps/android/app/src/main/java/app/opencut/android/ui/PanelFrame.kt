package app.opencut.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import app.opencut.android.R

/**
 * The frame every tool panel sits in: title, reset (only when [onReset] is
 * given), a check that closes it, and tabs. It fills the panel area the
 * editor gives it, which leaves the preview in sight.
 *
 * The content scrolls down by default; pass `scroll = false` for content
 * that scrolls by itself, such as [PickGrid] or a lazy list.
 */
@Composable
fun PanelFrame(
    title: String,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    tabs: List<String> = emptyList(),
    tab: Int = 0,
    onTab: (Int) -> Unit = {},
    onReset: (() -> Unit)? = null,
    scroll: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.fillMaxSize().background(Palette.Card)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = Space.touch).padding(start = Space.lg, end = Space.xs),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                Modifier.weight(1f).semantics { heading() },
                color = Palette.Foreground,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (onReset != null) {
                IconAction(R.drawable.ic_rotate_ccw, stringResource(R.string.shell_reset), onReset, tint = Palette.MutedForeground)
            }
            IconAction(R.drawable.ic_check, stringResource(R.string.shell_done), onClose, tint = Palette.Primary)
        }
        if (tabs.isNotEmpty()) SegmentedTabs(tabs, tab, onTab, Modifier.padding(horizontal = Space.md))
        // Each tab starts at its top.
        key(tab) {
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .then(if (scroll) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                    .padding(horizontal = Space.lg)
                    .padding(bottom = if (scroll) Space.lg else Space.xs),
                verticalArrangement = Arrangement.spacedBy(Space.sm),
                content = content,
            )
        }
    }
}
