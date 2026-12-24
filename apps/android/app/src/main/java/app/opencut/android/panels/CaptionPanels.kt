package app.opencut.android.panels

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.opencut.android.Editor
import app.opencut.android.Item
import app.opencut.android.ItemKind
import app.opencut.android.LocalEditorUi
import app.opencut.android.Panel
import app.opencut.android.R
import app.opencut.android.Select
import app.opencut.android.formatTime
import app.opencut.android.ui.Hint
import app.opencut.android.ui.IconAction
import app.opencut.android.ui.Palette
import app.opencut.android.ui.PanelFrame
import app.opencut.android.ui.PrimaryButton
import app.opencut.android.ui.Radius
import app.opencut.android.ui.SecondaryButton
import app.opencut.android.ui.Space

/** Finding and replacing words, while its fields are open. */
private class Finder {
    var open by mutableStateOf(false)
    var find by mutableStateOf("")
    var with by mutableStateOf("")
    var matchCase by mutableStateOf(false)
}

/**
 * Every caption in order. A tap goes to one and opens it for writing in
 * place; holding one starts choosing several, to style, join or delete
 * them together.
 */
@Composable
fun CaptionsListPanel(editor: Editor, onClose: () -> Unit) {
    val captions = editor.timeline.captions
    val chosen = captions.filter { it.selected }
    var selecting by remember { mutableStateOf(false) }
    val many = captions.isNotEmpty() && (selecting || chosen.size > 1)
    val finder = remember { Finder() }
    val files = LocalPickers.current
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    var writing by remember { mutableStateOf(false) }

    /** Clips and texts would be styled and deleted along. */
    fun startSelecting() {
        if (editor.timeline.selectionSize > chosen.size) editor.selectNone()
        finder.open = false
        selecting = true
    }
    fun stopSelecting() {
        selecting = false
        editor.selectNone()
    }
    BackHandler(many || finder.open) { if (finder.open) finder.open = false else stopSelecting() }

    val asked = finder.open && finder.find.isNotEmpty()
    // Again after every edit: the words may be gone, or new.
    val found by produceState<List<Pair<ItemKind, Long>>?>(null, asked, finder.find, finder.matchCase, editor.timeline.edits) {
        value = if (asked) editor.find(finder.find, finder.matchCase) else null
    }
    PanelFrame(stringResource(R.string.text_captions), onClose, scroll = false) {
        if (captions.isEmpty()) {
            NoCaptions(editor, files.openSubtitles)
            return@PanelFrame
        }
        when {
            finder.open -> FindBar(editor, finder, found)
            many -> SelectionBar(editor, captions, chosen, ::stopSelecting)
            // With the keyboard up there is only room for the caption itself.
            !(typing && writing) -> ListBar(editor, captions, files, finder, ::startSelecting)
        }
        val shown = found?.toSet()?.let { hits -> captions.filter { (ItemKind.Caption to it.id) in hits } } ?: captions
        CaptionList(editor, shown, many, typing, onWriting = { writing = it }, onSelect = ::startSelecting)
    }
}

@Composable
private fun ColumnScope.NoCaptions(editor: Editor, onImport: () -> Unit) {
    val ui = LocalEditorUi.current
    val fresh = stringResource(R.string.text_caption_words)
    Column(
        Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = Space.sm),
        verticalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        Hint(stringResource(R.string.text_captions_empty))
        PrimaryButton(
            stringResource(R.string.text_auto), { ui.open(Panel.AutoCaptions) }, Modifier.fillMaxWidth(), icon = R.drawable.ic_sparkles,
        )
        SecondaryButton(stringResource(R.string.text_import_srt), onImport, Modifier.fillMaxWidth(), icon = R.drawable.ic_folder_open)
        SecondaryButton(
            stringResource(R.string.text_add_caption), { editor.addCaption(fresh) }, Modifier.fillMaxWidth(), icon = R.drawable.ic_plus,
        )
    }
}

// --- Bars over the list ---------------------------------------------------

@Composable
private fun ListBar(editor: Editor, captions: List<Item>, files: Pickers, finder: Finder, onSelect: () -> Unit) {
    val fresh = stringResource(R.string.text_caption_words)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Hint(pluralStringResource(R.plurals.text_captions_count, captions.size, captions.size), Modifier.weight(1f))
        IconAction(R.drawable.ic_plus, stringResource(R.string.text_add_caption), { editor.addCaption(fresh) })
        IconAction(R.drawable.ic_search, stringResource(R.string.text_find_replace), { finder.open = true })
        IconAction(R.drawable.ic_circle_check, stringResource(R.string.text_select_many), onSelect)
        ListMenu(editor, files)
    }
}

@Composable
private fun ListMenu(editor: Editor, files: Pickers) {
    val ui = LocalEditorUi.current
    var open by remember { mutableStateOf(false) }
    @Composable
    fun Entry(icon: Int, label: Int, color: Color = Palette.Foreground, action: () -> Unit) = DropdownMenuItem(
        text = { Text(stringResource(label), color = color, style = MaterialTheme.typography.bodyMedium) },
        leadingIcon = { Icon(painterResource(icon), null, Modifier.size(20.dp), tint = color) },
        onClick = {
            open = false
            action()
        },
    )
    Box {
        IconAction(R.drawable.ic_ellipsis_vertical, stringResource(R.string.text_more), { open = true })
        DropdownMenu(open, { open = false }, containerColor = Palette.Popover) {
            Entry(R.drawable.ic_palette, R.string.text_style_all) {
                editor.selectAllCaptions()
                ui.open(Panel.TextStyle)
            }
            Entry(R.drawable.ic_sparkles, R.string.text_auto) { ui.open(Panel.AutoCaptions) }
            Entry(R.drawable.ic_folder_open, R.string.text_import_srt, action = files.openSubtitles)
            Entry(R.drawable.ic_download, R.string.text_export_srt, action = files.saveSubtitles)
            Entry(R.drawable.ic_trash_2, R.string.text_delete_all, Palette.Destructive) {
                editor.selectAllCaptions()
                editor.delete()
            }
        }
    }
}

/** Only the captions, all of them. */
private fun Editor.selectAllCaptions() {
    val first = timeline.captions.firstOrNull() ?: return
    selectItem(ItemKind.Caption, first.id)
    // With one selected this takes the others of its kind; with all, everything else too.
    if (timeline.captions.size > 1) selectAll()
}

/** What can be done to the captions chosen. */
@Composable
private fun SelectionBar(editor: Editor, captions: List<Item>, chosen: List<Item>, onStop: () -> Unit) {
    val ui = LocalEditorUi.current
    val any = chosen.isNotEmpty()
    val count = pluralStringResource(R.plurals.text_selected, chosen.size, chosen.size)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        IconAction(R.drawable.ic_x, stringResource(R.string.text_select_done), onStop)
        // The whole sentence has no room; a screen reader gets it.
        Text(
            "${chosen.size}",
            Modifier.weight(1f).semantics { contentDescription = count },
            color = Palette.Foreground,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 1,
        )
        IconAction(
            R.drawable.ic_list, stringResource(R.string.text_select_all), { editor.selectAllCaptions() },
            enabled = chosen.size < captions.size,
        )
        IconAction(R.drawable.ic_palette, stringResource(R.string.text_style), { ui.open(Panel.TextStyle) }, enabled = any)
        IconAction(R.drawable.ic_swatch_book, stringResource(R.string.text_templates), { ui.open(Panel.TextTemplates) }, enabled = any)
        IconAction(R.drawable.ic_fold_horizontal, stringResource(R.string.text_join), editor::mergeSelected, enabled = chosen.size > 1)
        IconAction(R.drawable.ic_trash_2, stringResource(R.string.text_delete), editor::delete, enabled = any, tint = Palette.Destructive)
    }
}

/** In captions and texts alike. */
@Composable
private fun FindBar(editor: Editor, finder: Finder, found: List<Pair<ItemKind, Long>>?) {
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    fun replace() {
        val count = editor.replaceText(finder.find, finder.with, finder.matchCase)
        editor.message = context.resources.getQuantityString(R.plurals.text_replaced, count, count)
        focus.clearFocus()
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        SmallField(finder.find, { finder.find = it }, stringResource(R.string.text_find), Modifier.weight(1f))
        IconToggle(R.drawable.ic_case_upper, stringResource(R.string.text_match_case), finder.matchCase) { finder.matchCase = it }
        IconAction(R.drawable.ic_x, stringResource(R.string.text_find_close), { finder.open = false })
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
        SmallField(finder.with, { finder.with = it }, stringResource(R.string.text_replace_with), Modifier.weight(1f))
        SecondaryButton(stringResource(R.string.text_replace_all), ::replace, enabled = !found.isNullOrEmpty())
    }
    if (found != null) {
        val texts = found.count { it.first == ItemKind.Text }
        val captions = found.size - texts
        Hint(
            when {
                found.isEmpty() -> stringResource(R.string.text_found_none)
                texts == 0 -> stringResource(R.string.text_found, pluralStringResource(R.plurals.text_captions_count, captions, captions))
                captions == 0 -> stringResource(R.string.text_found, pluralStringResource(R.plurals.text_texts_count, texts, texts))
                else -> stringResource(
                    R.string.text_found_both,
                    pluralStringResource(R.plurals.text_captions_count, captions, captions),
                    pluralStringResource(R.plurals.text_texts_count, texts, texts),
                )
            },
        )
    }
}

@Composable
private fun SmallField(value: String, onChange: (String) -> Unit, name: String, modifier: Modifier = Modifier) {
    val focus = LocalFocusManager.current
    BasicTextField(
        value,
        onChange,
        modifier.heightIn(min = Space.touch).semantics { contentDescription = name },
        singleLine = true,
        textStyle = MaterialTheme.typography.bodyMedium.copy(color = Palette.Foreground),
        cursorBrush = SolidColor(Palette.Primary),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions { focus.clearFocus() },
    ) { field ->
        Box(
            Modifier
                .padding(vertical = Space.xs)
                .clip(Radius.md)
                .background(Palette.Secondary)
                .heightIn(min = 40.dp)
                .padding(horizontal = Space.md),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (value.isEmpty()) Text(name, color = Palette.MutedForeground, style = MaterialTheme.typography.bodyMedium, maxLines = 1)
            field()
        }
    }
}

// --- The list -------------------------------------------------------------

@Composable
private fun ColumnScope.CaptionList(
    editor: Editor,
    captions: List<Item>,
    many: Boolean,
    typing: Boolean,
    onWriting: (Boolean) -> Unit,
    onSelect: () -> Unit,
) {
    val words = remember { LiveWords(editor) }
    val open = captions.singleOrNull { it.selected }?.takeIf { !many }
    LaunchedEffect(open?.id, open?.text) { if (open != null) words.follow(open) }
    // The one being said, without drawing the list again on every frame.
    val said by remember(captions) {
        derivedStateOf { captions.firstOrNull { it.start <= editor.playhead && editor.playhead < it.end }?.id }
    }
    val rows = rememberLazyListState(captions.indexOfFirst { it.selected || it.id == said }.coerceAtLeast(0))
    LaunchedEffect(said) {
        val row = captions.indexOfFirst { it.id == said }
        if (editor.playing && row >= 0) rows.animateScrollToItem(row)
    }
    // One made, split or tapped here may be out of sight, or open past the edge.
    // Its field and tools only show once [words] follows it.
    LaunchedEffect(open?.id, words.item) {
        val row = captions.indexOfFirst { it.id == open?.id }
        if (row < 0 || words.item?.second != open?.id) return@LaunchedEffect
        withFrameNanos {} // Laid out.
        val place = rows.layoutInfo
        val seen = place.visibleItemsInfo.firstOrNull { it.index == row }
        val over = seen?.let { it.offset + it.size - place.viewportEndOffset } ?: 0
        if (seen == null || seen.offset < 0) rows.animateScrollToItem(row) else if (over > 0) rows.animateScrollBy(over.toFloat())
    }
    LazyColumn(Modifier.weight(1f).fillMaxWidth(), rows, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        items(captions, key = { it.id }) { caption ->
            CaptionRow(
                caption,
                said = caption.id == said,
                many = many,
                onTap = {
                    if (many) {
                        editor.selectItem(ItemKind.Caption, caption.id, Select.Toggle)
                    } else {
                        editor.selectItem(ItemKind.Caption, caption.id)
                        editor.seek(caption.start)
                    }
                },
                onHold = {
                    // From the last one chosen up to here.
                    val more = many && captions.any { it.selected }
                    if (!many) onSelect()
                    if (more) editor.selectItem(ItemKind.Caption, caption.id, Select.Range)
                    else if (editor.timeline.captions.none { it.id == caption.id && it.selected }) {
                        editor.selectItem(ItemKind.Caption, caption.id, Select.Toggle)
                    }
                },
            ) {
                if (caption.id != open?.id || words.item?.second != caption.id) return@CaptionRow false
                WordsField(words, onFocus = { focused ->
                    onWriting(focused)
                    if (focused) editor.pause() else editor.endLive()
                })
                if (!typing) CaptionTools(editor, caption, last = caption.id == editor.timeline.captions.lastOrNull()?.id)
                true
            }
        }
    }
}

/** [editor] shows the open caption's field and tools, and says whether it did. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun CaptionRow(
    caption: Item,
    said: Boolean,
    many: Boolean,
    onTap: () -> Unit,
    onHold: () -> Unit,
    editor: @Composable () -> Boolean,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(Radius.md)
            .background(if (caption.selected) Palette.Accent else Color.Transparent)
            .combinedClickable(onLongClickLabel = stringResource(R.string.text_select_many), onLongClick = onHold, onClick = onTap)
            .semantics { selected = caption.selected }
            .padding(horizontal = Space.sm, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        if (many) {
            Icon(
                painterResource(if (caption.selected) R.drawable.ic_circle_check else R.drawable.ic_circle),
                null,
                Modifier.size(20.dp),
                tint = if (caption.selected) Palette.Primary else Palette.MutedForeground,
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                "${formatTime(caption.start)} – ${formatTime(caption.end)}",
                color = if (said) Palette.Primary else Palette.MutedForeground,
                style = MaterialTheme.typography.labelSmall,
            )
            if (!editor()) {
                Text(
                    caption.text.ifBlank { stringResource(R.string.text_blank) },
                    color = if (caption.text.isBlank()) Palette.MutedForeground else Palette.Foreground,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Looks like the text it stands for; a tap brings the keyboard. */
@Composable
private fun WordsField(words: LiveWords, onFocus: (Boolean) -> Unit) {
    val name = stringResource(R.string.text_caption_field)
    var focused by remember { mutableStateOf(false) }
    BasicTextField(
        words.value,
        words::type,
        Modifier
            .fillMaxWidth()
            .heightIn(min = 40.dp)
            .semantics { contentDescription = name }
            .onFocusChanged {
                if (it.isFocused != focused) {
                    focused = it.isFocused
                    onFocus(focused)
                }
            },
        textStyle = MaterialTheme.typography.bodyMedium.copy(color = Palette.Foreground),
        cursorBrush = SolidColor(Palette.Primary),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    ) { field ->
        Box(contentAlignment = Alignment.CenterStart) {
            if (words.value.text.isEmpty()) {
                Text(
                    stringResource(R.string.text_placeholder),
                    color = Palette.MutedForeground,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            field()
        }
    }
}

@Composable
private fun CaptionTools(editor: Editor, caption: Item, last: Boolean) {
    val at = editor.playhead
    Row {
        IconAction(
            R.drawable.ic_square_split_horizontal, stringResource(R.string.text_split),
            { editor.splitItem(ItemKind.Caption, caption.id) },
            enabled = caption.start < at && at < caption.end,
        )
        IconAction(
            R.drawable.ic_fold_horizontal, stringResource(R.string.text_join_next),
            { editor.mergeNext(ItemKind.Caption, caption.id) },
            enabled = !last,
        )
        IconAction(
            R.drawable.ic_arrow_left_to_line, stringResource(R.string.text_start_here),
            { editor.setItemSpan(ItemKind.Caption, caption.id, editor.playhead, caption.end) },
            enabled = at < caption.end,
        )
        IconAction(
            R.drawable.ic_arrow_right_to_line, stringResource(R.string.text_end_here),
            { editor.setItemSpan(ItemKind.Caption, caption.id, caption.start, editor.playhead) },
            enabled = at > caption.start,
        )
        IconAction(R.drawable.ic_trash_2, stringResource(R.string.text_delete), editor::delete, tint = Palette.Destructive)
    }
}
