package app.opencut.android.timeline

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import app.opencut.android.Editor
import app.opencut.android.R
import app.opencut.android.ui.Palette
import app.opencut.android.ui.Radius
import app.opencut.android.ui.TextDialog
import app.opencut.android.ui.ValueSlider
import kotlin.math.roundToInt

/**
 * What stands at the left of each row: what it holds, and whether it is
 * hidden, silent or locked. A tap opens its settings; the timeline itself
 * sees the long press that moves it.
 */
@Composable
internal fun Heads(editor: Editor, state: TimelineState, rows: Rows, viewHeight: Float) {
    val metrics = rows.metrics
    val density = LocalDensity.current
    val ruler = with(density) { metrics.ruler.toDp() }
    val width = with(density) { metrics.head.toDp() }
    Box(Modifier.padding(top = ruler).width(width).fillMaxHeight().clipToBounds()) {
        for (row in rows.list) key(row.key) {
            Box(
                Modifier
                    .zIndex(if (row === rows.main) 1f else 0f)
                    // Read while placing: scrolling lays out nothing again.
                    .offset {
                        val moved = state.shown?.head?.takeIf { it.first == row.lane?.id }?.second ?: 0f
                        IntOffset(0, (rows.top(row, viewHeight, state.scroll) - metrics.ruler + moved).roundToInt())
                    }
                    .size(width, with(density) { row.height.toDp() }),
            ) {
                if (row === rows.main) {
                    // Those that go by underneath don't show around it.
                    Box(Modifier.fillMaxSize().background(Palette.Background))
                }
                Head(editor, rows, row)
            }
        }
    }
}

@Composable
private fun Head(editor: Editor, rows: Rows, row: Row) {
    var open by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    val own = row.lane?.name ?: rows.timeline.mainTrack.name.takeIf { row.band == Band.Main }.orEmpty()
    val usual = usualName(row.band)
    val name = own.ifEmpty { usual }
    val track = row.track
    val states = listOfNotNull(
        (R.drawable.ic_eye_off to R.string.timeline_hidden).takeIf { row.hidden },
        (R.drawable.ic_volume_x to R.string.timeline_muted).takeIf { row.muted },
        (R.drawable.ic_lock to R.string.timeline_locked).takeIf { row.locked },
        (R.drawable.ic_audio_waveform to R.string.timeline_ducked).takeIf { row.lane?.duck == true },
    )
    val told = states.map { stringResource(it.second) }.joinToString()
    val settings = stringResource(R.string.timeline_track_settings)
    Column(
        Modifier
            .fillMaxSize()
            .padding(horizontal = 4.dp)
            .clip(Radius.sm)
            .background(Palette.Card.copy(alpha = 0.94f))
            .then(if (track == null) Modifier else Modifier.clickable(onClickLabel = settings, role = Role.Button) { open = true })
            .semantics {
                contentDescription = name
                stateDescription = told
            },
        verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(painterResource(icon(row.band)), null, Modifier.size(18.dp), tint = Palette.Foreground)
        if (states.isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                // Room for three; the menu has them all.
                states.take(3).forEach { Icon(painterResource(it.first), null, Modifier.size(11.dp), tint = Palette.Primary) }
            }
        }
    }
    if (track != null) {
        DropdownMenu(open, { open = false }, shape = Radius.md, containerColor = Palette.Popover) {
            TrackMenu(editor, rows, row, track, name, onRename = {
                open = false
                renaming = true
            }, onClose = { open = false })
        }
    }
    if (renaming && track != null) {
        TextDialog(
            stringResource(R.string.timeline_rename_track), own, stringResource(R.string.timeline_rename),
            onConfirm = { editor.renameTrack(track, it) },
            onDismiss = { renaming = false },
            blank = usual,
        )
    }
}

@Composable
private fun TrackMenu(
    editor: Editor, rows: Rows, row: Row, track: Long, name: String, onRename: () -> Unit, onClose: () -> Unit,
) {
    val lane = row.lane
    Text(
        name,
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).widthIn(max = 240.dp),
        color = Palette.Foreground,
        style = MaterialTheme.typography.titleSmall,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
    ValueSlider(
        stringResource(R.string.timeline_track_volume),
        (lane?.volume ?: rows.timeline.mainTrack.volume).toFloat(),
        { editor.setTrackVolume(track, it.toDouble(), live = true) },
        Modifier.padding(horizontal = 16.dp).width(240.dp),
        range = editor.catalog.limits.volume.let { it.start.toFloat()..it.endInclusive.toFloat() },
        default = 1f,
        onFinished = editor::endLive,
    )
    HorizontalDivider(Modifier.padding(vertical = 4.dp), color = Palette.Border)

    @Composable
    fun item(icon: Int, label: Int, enabled: Boolean = true, action: () -> Unit) = DropdownMenuItem(
        { Text(stringResource(label), style = MaterialTheme.typography.bodyMedium) },
        {
            onClose()
            action()
        },
        leadingIcon = { Icon(painterResource(icon), null, Modifier.size(20.dp)) },
        enabled = enabled,
        colors = MenuDefaults.itemColors(
            textColor = Palette.Foreground,
            leadingIconColor = Palette.Foreground,
            disabledTextColor = Palette.MutedForeground.copy(alpha = 0.5f),
            disabledLeadingIconColor = Palette.MutedForeground.copy(alpha = 0.5f),
        ),
    )

    if (row.muted) item(R.drawable.ic_volume_2, R.string.timeline_unmute) { editor.setTrackMuted(track, false) }
    else item(R.drawable.ic_volume_x, R.string.timeline_mute) { editor.setTrackMuted(track, true) }
    if (row.band != Band.Audio) {
        if (row.hidden) item(R.drawable.ic_eye, R.string.timeline_show) { editor.setTrackHidden(track, false) }
        else item(R.drawable.ic_eye_off, R.string.timeline_hide) { editor.setTrackHidden(track, true) }
    }
    if (row.locked) item(R.drawable.ic_lock_open, R.string.timeline_unlock) { editor.setTrackLocked(track, false) }
    else item(R.drawable.ic_lock, R.string.timeline_lock) { editor.setTrackLocked(track, true) }
    if (lane != null) {
        item(R.drawable.ic_audio_waveform, if (lane.duck) R.string.timeline_no_duck else R.string.timeline_duck) {
            editor.setDuck(track, !lane.duck)
        }
    }
    item(R.drawable.ic_pencil, R.string.timeline_rename, action = onRename)
    if (lane == null) return
    if (lane.clips.zipWithNext().any { (a, b) -> b.start - a.end > 1e-3 } || lane.clips.first().start > 1e-3) {
        item(R.drawable.ic_arrow_left_right, R.string.timeline_close_gaps, !row.locked) { editor.closeGaps(track) }
    }
    // Overlays are listed bottom first, sounds top first.
    val same = rows.timeline.lanes.filter { it.kind == lane.kind }
    if (same.size > 1) {
        val at = same.indexOfFirst { it.id == lane.id }
        val up = if (row.band == Band.Overlay) at + 1 else at - 1
        val down = if (row.band == Band.Overlay) at - 1 else at + 1
        item(R.drawable.ic_arrow_up, R.string.timeline_move_up, up in same.indices) { editor.moveTrack(track, up) }
        item(R.drawable.ic_arrow_down, R.string.timeline_move_down, down in same.indices) { editor.moveTrack(track, down) }
    }
}

private fun icon(band: Band): Int = when (band) {
    Band.Captions -> R.drawable.ic_captions
    Band.Texts -> R.drawable.ic_type
    Band.Overlay -> R.drawable.ic_layers
    Band.Main -> R.drawable.ic_film
    Band.Audio -> R.drawable.ic_music
}

@Composable
private fun usualName(band: Band): String = stringResource(
    when (band) {
        Band.Captions -> R.string.timeline_captions
        Band.Texts -> R.string.timeline_texts
        Band.Overlay -> R.string.timeline_overlay
        Band.Main -> R.string.timeline_main
        Band.Audio -> R.string.timeline_audio
    },
)
