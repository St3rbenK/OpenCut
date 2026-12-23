package app.opencut.android

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import app.opencut.android.panels.*
import app.opencut.android.timeline.ScrubBar
import app.opencut.android.ui.ConfirmDialog
import app.opencut.android.ui.IconAction
import app.opencut.android.ui.MessageBar
import app.opencut.android.ui.Palette
import app.opencut.android.ui.Radius
import app.opencut.android.ui.Space
import app.opencut.android.ui.ToolButton
import app.opencut.android.ui.ToolStrip
import app.opencut.android.ui.percent
import java.io.File

/** Under this height a panel leaves no room for the timeline: it hides until the panel closes. */
private val RoomForTimeline = 620.dp
/** And under this one, with the keyboard up, there is no room to scrub either. */
private val RoomForScrubbing = 420.dp
/** The ruler, the main track that never leaves, and one more row. */
private val TwoRows = 148.dp

/** The panels that work. Tools of the others stay out of the toolbar. */
private val ready: Set<Panel> = textPanelsReady + lookPanelsReady + soundPanelsReady + exportPanelsReady + mediaPanelsReady

/** What there is to say before the project closes. */
private enum class Leaving { Importing, Captions, Model, NotSaved }

/**
 * The editor: preview on top, transport, timeline, and at the bottom the
 * tools for whatever is selected, or the panel of the tool in use.
 * [onSaved] tells which file the project is in, once it has one.
 */
@Composable
fun EditorScreen(project: File?, onSaved: (File) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val editor = remember { Editor(context, scope).also { if (project != null) it.open(project) } }
    val ui = remember { EditorUi() }
    DisposableEffect(Unit) { onDispose { editor.close() } }

    fun save(): Boolean = editor.save().also { editor.file?.let(onSaved) }
    // It also saves by itself.
    LaunchedEffect(editor.file) { editor.file?.let(onSaved) }
    // Leaving the app may be the last thing that happens to it.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) {
        // Saves again once the take is in.
        if (editor.voiceOver != null) editor.stopVoiceOver()
        editor.pause()
        save()
    }

    PlaybackClock(editor)
    ClosePanelWithoutSelection(editor, ui)

    val pickers = rememberPickers(editor, ui)
    val pick = { target: ImportTarget -> pickers.pictures(target.key) }
    // Nothing yet: ask for the first video right away, once.
    var asked by rememberSaveable { mutableStateOf(project != null) }
    LaunchedEffect(Unit) {
        if (!asked) pick(ImportTarget.Main)
        asked = true
    }

    var leaving by remember { mutableStateOf<Leaving?>(null) }
    fun leave() {
        if (save()) onClose() else leaving = Leaving.NotSaved
    }
    fun close() {
        // Closing would throw the take away: this ends it, and a second tap closes.
        if (editor.voiceOver != null) return editor.stopVoiceOver()
        if (editor.placingVoice) return
        leaving = when {
            editor.importing -> Leaving.Importing
            editor.jobs.captions?.done == false -> Leaving.Captions
            editor.jobs.model?.done == false -> Leaving.Model
            else -> return leave()
        }
    }
    leaving?.let { why -> LeaveDialog(why, onDismiss = { leaving = null }, onLeave = ::leave, onDrop = onClose) }
    BackHandler {
        when {
            ui.fullScreen -> ui.fullScreen = false
            ui.panel != null -> ui.closePanel()
            editor.timeline.selectionSize > 0 -> editor.selectNone()
            ui.group != null -> ui.group = null
            else -> close()
        }
    }

    CompositionLocalProvider(LocalEditorUi provides ui, LocalPickers provides pickers) {
        val bars = WindowInsets.safeDrawing
        Column(
            Modifier
                .fillMaxSize()
                .background(Palette.Gutter)
                .windowInsetsPadding(bars.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)),
        ) {
            if (!ui.fullScreen) TopBar(editor, ui, ::close)
            BoxWithConstraints(
                Modifier
                    .weight(1f)
                    // The toolbar's colour goes on under the system's bar.
                    .background(if (ui.fullScreen) Palette.Gutter else Palette.Card)
                    // The keyboard too: a text being typed stays in sight.
                    .windowInsetsPadding(bars.only(WindowInsetsSides.Bottom)),
            ) {
                Body(editor, ui, maxHeight, pick)
            }
        }
    }
}

/** Asks before closing ends work under way, or loses what couldn't be saved. */
@Composable
private fun LeaveDialog(why: Leaving, onDismiss: () -> Unit, onLeave: () -> Unit, onDrop: () -> Unit) {
    val drop = stringResource(R.string.shell_close_unsaved)
    if (why == Leaving.NotSaved) {
        ConfirmDialog(
            stringResource(R.string.shell_not_saved), stringResource(R.string.shell_not_saved_text),
            stringResource(R.string.shell_try_again), onLeave, onDismiss, other = drop to onDrop,
        )
        return
    }
    val text = when (why) {
        Leaving.Importing -> R.string.shell_close_importing
        Leaving.Captions -> R.string.shell_close_captions
        else -> R.string.shell_close_model
    }
    ConfirmDialog(
        stringResource(R.string.shell_close_title), stringResource(text), stringResource(R.string.shell_close_now),
        onLeave, onDismiss, destructive = true,
    )
}

/** Moves the playhead with the screen while playing. */
@Composable
private fun PlaybackClock(editor: Editor) {
    LaunchedEffect(editor.playing) {
        var last = withFrameNanos { it }
        while (editor.playing) {
            val now = withFrameNanos { it }
            editor.advance((now - last) / 1e9)
            last = now
        }
    }
}

/** A panel for a clip has nothing to say once the clip is gone. */
@Composable
private fun ClosePanelWithoutSelection(editor: Editor, ui: EditorUi) {
    val timeline = editor.timeline
    val met = when (ui.panel?.need) {
        Need.Clip -> timeline.selectedClip != null
        Need.Item -> timeline.selectedItems.isNotEmpty()
        else -> true
    }
    LaunchedEffect(met) { if (!met) ui.closePanel() }
}

@Composable
private fun Body(editor: Editor, ui: EditorUi, height: Dp, pick: (ImportTarget) -> Unit) {
    val panel = ui.panel
    // Touching these would part the voice from the picture.
    val recording by remember(editor) { derivedStateOf { editor.voiceOver != null } }
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxWidth().weight(1f).background(Palette.Gutter)) {
            PreviewArea(editor, Modifier.fillMaxSize().clipToBounds())
            if (recording) HandsOff(0f)
            Column(Modifier.align(Alignment.TopCenter), horizontalAlignment = Alignment.CenterHorizontally) {
                if (editor.importing) Working(stringResource(R.string.shell_importing), editor.importProgress, editor::cancelImport)
                val captions = editor.jobs.captions
                if (captions?.done == false && panel != Panel.AutoCaptions) {
                    // Nobody knows how long the other stages take.
                    val progress = captions.progress.takeIf { captions.stage == "downloading" || captions.stage == "listening" }
                    Working(stringResource(R.string.shell_captioning), progress, { editor.cancel("captions") }) { ui.open(Panel.AutoCaptions) }
                }
                MessageBar(editor.message, { editor.message = null })
            }
        }
        Transport(editor, ui)
        if (ui.fullScreen) return@Column

        if (panel == null || height >= RoomForTimeline) {
            // The timeline gets shorter to keep the preview in sight above an open panel,
            // but the row being worked on isn't left half under the main track.
            val most = when {
                panel == null -> height * 0.38f
                editor.timeline.hasSelectionOffMain -> maxOf(height * 0.17f, TwoRows)
                else -> height * 0.17f
            }
            Box(Modifier.fillMaxWidth().heightIn(max = most).background(Palette.Background).clipToBounds()) {
                TimelineView(
                    editor,
                    onAdd = { ui.openImport(ImportTarget.Main) },
                    onCut = { clip -> ui.openTransitions(clip.id) },
                )
                if (recording) HandsOff(0.5f)
            }
        } else if (height >= RoomForScrubbing) {
            ScrubBar(editor)
        }
        if (panel == null) {
            Box(Modifier.fillMaxWidth().background(Palette.Card)) { Toolbar(editor, ui, pick) }
        } else {
            Box(Modifier.fillMaxWidth().height(height * 0.4f)) { PanelHost(panel, editor, ui::closePanel) }
        }
    }
}

/** Lies over something and takes its touches, dimming it by [dim]. */
@Composable
private fun BoxScope.HandsOff(dim: Float) = Box(
    Modifier.matchParentSize().background(Palette.Background.copy(alpha = dim)).pointerInput(Unit) {
        awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
    },
)

/** Something that takes a while and goes on by itself. */
@Composable
private fun Working(name: String, progress: Float?, onCancel: () -> Unit, onOpen: (() -> Unit)? = null) {
    Row(
        Modifier
            .padding(Space.sm)
            .clip(Radius.md)
            .background(Palette.Popover)
            .then(if (onOpen == null) Modifier else Modifier.clickable(onClick = onOpen))
            .padding(start = Space.lg),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        if (progress == null) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        else CircularProgressIndicator({ progress }, Modifier.size(18.dp), strokeWidth = 2.dp)
        Text(
            if (progress == null) name else "$name ${percent(progress)}",
            color = Palette.Foreground,
            style = MaterialTheme.typography.bodyMedium,
        )
        IconAction(R.drawable.ic_x, stringResource(R.string.shell_cancel), onCancel, tint = Palette.MutedForeground)
    }
}

// --- Bars -----------------------------------------------------------------

@Composable
private fun TopBar(editor: Editor, ui: EditorUi, onClose: () -> Unit) {
    val timeline = editor.timeline
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.xs),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconAction(R.drawable.ic_x, stringResource(R.string.shell_close), onClose)
        IconAction(R.drawable.ic_undo_2, stringResource(R.string.shell_undo), editor::undo, enabled = timeline.canUndo)
        IconAction(R.drawable.ic_redo_2, stringResource(R.string.shell_redo), editor::redo, enabled = timeline.canRedo)
        // With large letters on a narrow phone, this is what gets shorter.
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterEnd) {
            TextButton(
                { ui.open(Panel.Format) },
                Modifier.heightIn(min = Space.touch),
                contentPadding = PaddingValues(horizontal = Space.sm),
            ) {
                val aspect = timeline.aspect
                Text(
                    editor.catalog.aspects.firstOrNull { it.value == aspect }?.label ?: aspect,
                    color = Palette.Foreground,
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        ExportButton(ui.export.summary(editor), enabled = timeline.duration > 0) { ui.open(Panel.Export) }
    }
}

/** "1080p", or the format when that says more. */
private fun ExportOptions.summary(editor: Editor): String {
    val timeline = editor.timeline
    val catalog = editor.catalog
    return when {
        format != "Mp4" && format != "Hevc" -> format.uppercase()
        resolution == "Source" -> "${minOf(timeline.width, timeline.height)}p"
        else -> catalog.resolutions.firstOrNull { it.value == resolution }?.label ?: "${resolution.removePrefix("P")}p"
    }
}

/** Export, over what will come out of it. */
@Composable
private fun ExportButton(summary: String, enabled: Boolean, onClick: () -> Unit) {
    Button(
        onClick,
        Modifier.padding(Space.xs).heightIn(min = Space.touch),
        enabled,
        shape = Radius.md,
        colors = ButtonDefaults.buttonColors(containerColor = Palette.Primary, contentColor = Palette.OnPrimary),
        contentPadding = PaddingValues(horizontal = Space.lg, vertical = Space.xs),
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(stringResource(R.string.shell_export), style = MaterialTheme.typography.titleSmall, maxLines = 1)
            Text(summary, style = MaterialTheme.typography.labelSmall, maxLines = 1)
        }
    }
}

@Composable
private fun Transport(editor: Editor, ui: EditorUi) {
    Row(
        Modifier.fillMaxWidth().background(Palette.Gutter).padding(horizontal = Space.xs),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Equal sides keep Play in the middle.
        Text(
            "${formatTime(editor.playhead)} / ${formatTime(editor.timeline.duration)}",
            Modifier.weight(1f).padding(start = Space.sm),
            color = Palette.MutedForeground,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
        )
        IconAction(
            if (editor.playing) R.drawable.ic_pause else R.drawable.ic_play,
            stringResource(if (editor.playing) R.string.shell_pause else R.string.shell_play),
            editor::togglePlay,
            enabled = editor.timeline.duration > 0,
            iconSize = 26.dp,
        )
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.weight(1f))
            if (!ui.fullScreen) KeyframeButton(editor)
            IconAction(
                if (ui.fullScreen) R.drawable.ic_minimize else R.drawable.ic_maximize,
                stringResource(if (ui.fullScreen) R.string.shell_exit_full_screen else R.string.shell_full_screen),
                { ui.fullScreen = !ui.fullScreen },
            )
        }
    }
}

// --- Tools ----------------------------------------------------------------

/** A tool: what it shows, whether it is on, and what it does. */
private class Tool(
    @DrawableRes val icon: Int,
    @StringRes val label: Int,
    val on: Boolean = false,
    val action: () -> Unit,
)

/** The tool that opens [panel], or nothing while that panel does not work yet. */
private fun EditorUi.tool(panel: Panel, @DrawableRes icon: Int, @StringRes label: Int): Tool? =
    if (panel in ready) Tool(icon, label) { open(panel) } else null

@Composable
private fun Toolbar(editor: Editor, ui: EditorUi, pick: (ImportTarget) -> Unit) {
    val timeline = editor.timeline
    val clip = timeline.selectedClip
    val item = timeline.selectedText ?: timeline.selectedCaption
    val group = ui.group
    // Each set of tools starts scrolled to its first one.
    val set = Triple(clip != null, item != null, group)
    val tools = when {
        clip != null -> clipTools(editor, ui, clip)
        item != null -> itemTools(editor, ui, item)
        group != null -> ui.groupTools(group)
        else -> mainTools(editor, ui, pick)
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        // Always in reach, however far the tools are scrolled.
        if (clip != null || item != null || group != null) {
            IconAction(R.drawable.ic_chevron_left, stringResource(R.string.shell_back), {
                if (clip != null || item != null) editor.selectNone() else ui.group = null
            })
        }
        key(set) {
            ToolStrip(Modifier.weight(1f), remember { ui.toolScroll(set) }) {
                tools.forEach { ToolButton(it.icon, stringResource(it.label), it.action, active = it.on) }
            }
        }
    }
}

private fun EditorUi.groupTools(group: ToolGroup): List<Tool> = when (group) {
    ToolGroup.Audio -> listOfNotNull(
        tool(Panel.Music, R.drawable.ic_music, R.string.shell_music),
        tool(Panel.VoiceOver, R.drawable.ic_mic, R.string.shell_voice_over),
    )
    ToolGroup.Text -> listOfNotNull(
        tool(Panel.TextEdit, R.drawable.ic_type, R.string.shell_add_text),
        tool(Panel.TextTemplates, R.drawable.ic_swatch_book, R.string.shell_templates),
        tool(Panel.Shapes, R.drawable.ic_shapes, R.string.shell_shapes),
    )
    ToolGroup.Captions -> listOfNotNull(
        tool(Panel.AutoCaptions, R.drawable.ic_sparkles, R.string.shell_auto_captions),
        tool(Panel.CaptionsList, R.drawable.ic_list, R.string.shell_captions_list),
    )
}

private fun mainTools(editor: Editor, ui: EditorUi, pick: (ImportTarget) -> Unit): List<Tool> {
    /** A category with one tool that works goes straight to it. */
    fun category(group: ToolGroup, icon: Int, label: Int): Tool? {
        val tools = ui.groupTools(group)
        return when (tools.size) {
            0 -> null
            1 -> Tool(icon, label, action = tools[0].action)
            else -> Tool(icon, label) { ui.group = group }
        }
    }

    /** The looks belong to a clip: the one at the playhead, when none is selected. */
    fun onClipHere(tool: Tool?): Tool? {
        val here = editor.clipAtPlayhead() ?: return null
        return tool?.let {
            Tool(it.icon, it.label) {
                editor.selectClip(here.id)
                it.action()
            }
        }
    }
    return listOfNotNull(
        onClipHere(Tool(R.drawable.ic_scissors, R.string.shell_edit) {}),
        // Near the start, to be in sight after a copy.
        editor.pasteTool(),
        ui.tool(Panel.Library, R.drawable.ic_folder, R.string.shell_media),
        category(ToolGroup.Audio, R.drawable.ic_music, R.string.shell_audio),
        category(ToolGroup.Text, R.drawable.ic_type, R.string.shell_text),
        category(ToolGroup.Captions, R.drawable.ic_captions, R.string.shell_captions),
        Tool(R.drawable.ic_layers, R.string.shell_overlay) { pick(ImportTarget.Overlay) },
        onClipHere(ui.tool(Panel.Effects, R.drawable.ic_wand_sparkles, R.string.shell_effects)),
        onClipHere(ui.tool(Panel.Filters, R.drawable.ic_aperture, R.string.shell_filters)),
        onClipHere(ui.tool(Panel.Adjust, R.drawable.ic_sliders_horizontal, R.string.shell_adjust)),
        ui.tool(Panel.Format, R.drawable.ic_proportions, R.string.shell_format),
        onClipHere(ui.tool(Panel.Background, R.drawable.ic_paint_bucket, R.string.shell_background)),
        editor.timeline.clipBeforeCut(editor.playhead)?.let { transitionTool(ui, it) },
        Tool(R.drawable.ic_split, R.string.shell_split_all, action = editor::splitAll).takeIf { editor.timeline.duration > 0 },
    )
}

private fun Editor.pasteTool() =
    Tool(R.drawable.ic_clipboard_paste, R.string.shell_paste, action = ::paste).takeIf { timeline.canPaste }

/** Into the clip after [before]. */
private fun transitionTool(ui: EditorUi, before: Clip) =
    Tool(R.drawable.ic_arrow_left_right, R.string.shell_transition, on = before.transition != null) { ui.openTransitions(before.id) }

private fun Editor.clipAtPlayhead(): Clip? =
    timeline.clipAt(playhead)
        // At the very end, the last one.
        ?: timeline.main.lastOrNull()?.takeIf { playhead >= it.end - 1e-3 }

private fun clipTools(editor: Editor, ui: EditorUi, clip: Clip): List<Tool> {
    val timeline = editor.timeline
    val lane = timeline.laneOf(clip)
    val onMain = lane == null
    // Tools for the picture stay away from sounds, and the other way around.
    fun picture(tool: Tool?) = tool.takeIf { clip.hasVideo && lane?.kind != "audio" }
    fun sound(tool: Tool?) = tool.takeIf { clip.hasAudio }
    val several = timeline.selection.size > 1
    // A photo or freeze frame has no speed or direction.
    fun moving(tool: Tool?) = tool.takeIf { !clip.held }
    return listOfNotNull(
        Tool(R.drawable.ic_square_split_horizontal, R.string.shell_split, action = editor::split),
        Tool(R.drawable.ic_trash_2, R.string.shell_delete, action = editor::delete),
        Tool(R.drawable.ic_arrow_left_to_line, R.string.shell_trim_start) { editor.trimToPlayhead(Edge.Start) },
        Tool(R.drawable.ic_arrow_right_to_line, R.string.shell_trim_end) { editor.trimToPlayhead(Edge.End) },
        moving(ui.tool(Panel.Speed, R.drawable.ic_gauge, R.string.shell_speed)),
        sound(ui.tool(Panel.Volume, R.drawable.ic_volume_2, R.string.shell_volume)),
        picture(ui.tool(Panel.Animations, R.drawable.ic_zap, R.string.shell_animations)),
        transitionTool(ui, clip).takeIf { onMain && clip.id != timeline.main.last().id },
        picture(ui.tool(Panel.Transform, R.drawable.ic_crop, R.string.shell_transform)),
        picture(ui.tool(Panel.Filters, R.drawable.ic_aperture, R.string.shell_filters)),
        picture(ui.tool(Panel.Adjust, R.drawable.ic_sliders_horizontal, R.string.shell_adjust)),
        picture(ui.tool(Panel.Effects, R.drawable.ic_wand_sparkles, R.string.shell_effects)),
        picture(ui.tool(Panel.Blend, R.drawable.ic_blend, R.string.shell_blend)),
        picture(ui.tool(Panel.Mask, R.drawable.ic_square_dashed, R.string.shell_mask)),
        picture(ui.tool(Panel.ChromaKey, R.drawable.ic_pipette, R.string.shell_chroma_key)),
        picture(ui.tool(Panel.Background, R.drawable.ic_paint_bucket, R.string.shell_background)).takeIf { onMain },
        ui.tool(Panel.Keyframes, R.drawable.ic_diamond, R.string.shell_keyframes),
        sound(ui.tool(Panel.SoundTools, R.drawable.ic_audio_lines, R.string.shell_sound_tools)),
        sound(ui.tool(Panel.Beats, R.drawable.ic_drum, R.string.shell_beats)),
        lane?.takeIf { it.kind == "audio" }?.let {
            Tool(R.drawable.ic_audio_waveform, R.string.shell_duck, on = it.duck) { editor.setDuck(it.id, !it.duck) }
        },
        Tool(R.drawable.ic_unlink, R.string.shell_detach_audio) { editor.detachAudio(clip.id) }.takeIf { clip.canDetachAudio },
        picture(Tool(R.drawable.ic_expand, R.string.shell_fill, on = clip.fill) { editor.setFit(clip.id, !clip.fill, several) }).takeIf { onMain },
        moving(picture(Tool(R.drawable.ic_rewind, R.string.shell_reverse, on = clip.reversed) { editor.setReversed(clip.id, !clip.reversed, several) })),
        moving(picture(Tool(R.drawable.ic_snowflake, R.string.shell_freeze) { editor.freeze() })).takeIf { onMain },
        picture(Tool(R.drawable.ic_layers, R.string.shell_overlay) { editor.liftToOverlay(clip.id) }).takeIf { onMain },
        ui.tool(Panel.Replace, R.drawable.ic_replace, R.string.shell_replace),
        Tool(R.drawable.ic_square_stack, R.string.shell_duplicate, action = editor::duplicate),
        Tool(R.drawable.ic_copy, R.string.shell_copy, action = editor::copy),
        editor.pasteTool(),
    )
}

private fun itemTools(editor: Editor, ui: EditorUi, item: Item): List<Tool> {
    val kind = if (editor.timeline.selectedText != null) ItemKind.Text else ItemKind.Caption
    val words = item.shape == null
    return listOfNotNull(
        ui.tool(Panel.TextEdit, R.drawable.ic_pencil, R.string.shell_edit_text).takeIf { words },
        ui.tool(Panel.Shapes, R.drawable.ic_shapes, R.string.shell_shapes).takeIf { !words },
        ui.tool(Panel.TextStyle, R.drawable.ic_palette, R.string.shell_style).takeIf { words },
        ui.tool(Panel.TextTemplates, R.drawable.ic_swatch_book, R.string.shell_templates).takeIf { words },
        ui.tool(Panel.TextAnimation, R.drawable.ic_zap, R.string.shell_animations),
        Tool(R.drawable.ic_square_split_horizontal, R.string.shell_split) { editor.splitItem(kind, item.id) },
        Tool(R.drawable.ic_arrow_left_to_line, R.string.shell_trim_start) { editor.trimToPlayhead(Edge.Start) },
        Tool(R.drawable.ic_arrow_right_to_line, R.string.shell_trim_end) { editor.trimToPlayhead(Edge.End) },
        Tool(R.drawable.ic_square_stack, R.string.shell_duplicate, action = editor::duplicate),
        Tool(R.drawable.ic_copy, R.string.shell_copy, action = editor::copy),
        editor.pasteTool(),
        Tool(R.drawable.ic_trash_2, R.string.shell_delete, action = editor::delete),
    )
}

@Composable
private fun PanelHost(panel: Panel, editor: Editor, onClose: () -> Unit) {
    when (panel) {
        Panel.Import -> ImportPanel(editor, onClose)
        Panel.Library -> LibraryPanel(editor, onClose)
        Panel.Replace -> ReplacePanel(editor, onClose)
        Panel.TextEdit -> TextEditPanel(editor, onClose)
        Panel.TextStyle -> TextStylePanel(editor, onClose)
        Panel.TextAnimation -> TextAnimationPanel(editor, onClose)
        Panel.TextTemplates -> TextTemplatesPanel(editor, onClose)
        Panel.Shapes -> ShapesPanel(editor, onClose)
        Panel.CaptionsList -> CaptionsListPanel(editor, onClose)
        Panel.AutoCaptions -> AutoCaptionsPanel(editor, onClose)
        Panel.Filters -> FiltersPanel(editor, onClose)
        Panel.Adjust -> AdjustPanel(editor, onClose)
        Panel.Effects -> EffectsPanel(editor, onClose)
        Panel.Transform -> TransformPanel(editor, onClose)
        Panel.Mask -> MaskPanel(editor, onClose)
        Panel.ChromaKey -> ChromaKeyPanel(editor, onClose)
        Panel.Blend -> BlendPanel(editor, onClose)
        Panel.Background -> BackgroundPanel(editor, onClose)
        Panel.Animations -> AnimationsPanel(editor, onClose)
        Panel.Keyframes -> KeyframesPanel(editor, onClose)
        Panel.Speed -> SpeedPanel(editor, onClose)
        Panel.Transitions -> TransitionsPanel(editor, onClose)
        Panel.Volume -> VolumePanel(editor, onClose)
        Panel.SoundTools -> SoundToolsPanel(editor, onClose)
        Panel.Beats -> BeatsPanel(editor, onClose)
        Panel.VoiceOver -> VoiceOverPanel(editor, onClose)
        Panel.Music -> MusicPanel(editor, onClose)
        Panel.Export -> ExportPanel(editor, onClose)
        Panel.Format -> FormatPanel(editor, onClose)
    }
}
