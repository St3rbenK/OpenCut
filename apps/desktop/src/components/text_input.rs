//! A text field of one line or several, adapted from GPUI's `input` example
//! (Apache-2.0). It goes through the platform's input handling, so accents,
//! dead keys and IME composition work. Every edit emits [`TextChanged`],
//! and Enter and Escape emit [`FieldDone`].

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions,
    div, fill, point, prelude::*, px, relative, rgba, size,
};
use unicode_segmentation::*;

use super::popover::leave_field;
use crate::theme::ActiveTheme;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        Up,
        Down,
        SelectUp,
        SelectDown,
        Enter,
        NewLine,
        Leave,
    ]
);

pub(crate) const KEY_CONTEXT: &str = "TextInput";
/// Fields of several lines, where Enter and the arrows belong to the text.
const LINES_CONTEXT: &str = "TextInput && lines";
const LINE_HEIGHT: f32 = 20.;

pub(crate) fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("secondary-a", SelectAll, context),
        KeyBinding::new("secondary-v", Paste, context),
        KeyBinding::new("secondary-c", Copy, context),
        KeyBinding::new("secondary-x", Cut, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
        KeyBinding::new("secondary-left", WordLeft, context),
        KeyBinding::new("secondary-right", WordRight, context),
        KeyBinding::new("secondary-shift-left", SelectWordLeft, context),
        KeyBinding::new("secondary-shift-right", SelectWordRight, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("enter", Enter, context),
        KeyBinding::new("escape", Leave, context),
        KeyBinding::new("enter", NewLine, Some(LINES_CONTEXT)),
        KeyBinding::new("shift-enter", NewLine, Some(LINES_CONTEXT)),
        KeyBinding::new("secondary-enter", Enter, Some(LINES_CONTEXT)),
        KeyBinding::new("up", Up, Some(LINES_CONTEXT)),
        KeyBinding::new("down", Down, Some(LINES_CONTEXT)),
        KeyBinding::new("shift-up", SelectUp, Some(LINES_CONTEXT)),
        KeyBinding::new("shift-down", SelectDown, Some(LINES_CONTEXT)),
    ]);
}

/// The field's full text after an edit.
pub(crate) struct TextChanged(pub SharedString);

/// The field gave the keyboard back: with Enter (`keep`) or with Escape.
pub(crate) struct FieldDone {
    pub keep: bool,
}

/// The text as last drawn.
struct Shaped {
    /// Each line of the text (which may wrap) with where it starts, in
    /// bytes, and which row it is on.
    lines: Vec<(usize, usize, WrappedLine)>,
    rows: usize,
}

impl Shaped {
    fn new(shaped: impl IntoIterator<Item = WrappedLine>) -> Self {
        let (mut start, mut rows, mut lines) = (0, 0, Vec::new());
        for line in shaped {
            let (length, taken) = (line.len(), line.wrap_boundaries().len() + 1);
            lines.push((start, rows, line));
            start += length + 1;
            rows += taken;
        }
        Self { lines, rows }
    }

    /// Where the character at `index` is, from the text's corner.
    fn position(&self, index: usize) -> Point<Pixels> {
        let line = self.lines.iter().rev().find(|(start, ..)| *start <= index);
        let Some((start, row, line)) = line else {
            return Point::default();
        };
        let within = line.position_for_index((index - start).min(line.len()), px(LINE_HEIGHT));
        within.unwrap_or_default() + point(px(0.), px(LINE_HEIGHT) * *row as f32)
    }

    fn index(&self, at: Point<Pixels>) -> usize {
        let row = (at.y / px(LINE_HEIGHT)).floor().max(0.) as usize;
        let line = self.lines.iter().rev().find(|(_, first, _)| *first <= row);
        let Some((start, first, line)) = line else {
            return 0;
        };
        let last = line.wrap_boundaries().len();
        let within = point(at.x.max(px(0.)), px(LINE_HEIGHT) * ((row - first).min(last) as f32 + 0.5));
        let (Ok(index) | Err(index)) = line.closest_index_for_position(within, px(LINE_HEIGHT));
        start + index
    }
}

pub(crate) struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<Shaped>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    /// How many rows it shows at least; `None` for a single line.
    rows: Option<usize>,
    /// Without a box around it, for controls that draw their own.
    bare: bool,
    /// How far a long line is scrolled, to keep the cursor in sight.
    scrolled: Pixels,
}

impl EventEmitter<TextChanged> for TextInput {}
impl EventEmitter<FieldDone> for TextInput {}

impl TextInput {
    pub(crate) fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            rows: None,
            bare: false,
            scrolled: px(0.),
        }
    }

    /// Several lines: wraps, and Enter starts a new one. It grows with its
    /// text from `rows` on.
    pub(crate) fn lines(mut self, rows: usize) -> Self {
        self.rows = Some(rows.max(1));
        self
    }

    /// Only the text, small, for controls that draw their own box.
    pub(crate) fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    pub(crate) fn select_everything(&mut self, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }
}

impl TextInput {
    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(true, window, cx);
    }

    fn escape(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(false, window, cx);
    }

    fn leave(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        leave_field(window, cx);
        cx.emit(FieldDone { keep });
        cx.notify();
    }

    fn new_line(&mut self, _: &NewLine, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(word_before(&self.content, self.cursor_offset()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(word_after(&self.content, self.cursor_offset()), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_away(-1.), cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_away(-1.), cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_away(1.), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_before(&self.content, self.cursor_offset()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_after(&self.content, self.cursor_offset()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_ends().0, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_ends().1, cx);
    }

    /// Where the line the cursor is on starts and ends.
    fn line_ends(&self) -> (usize, usize) {
        let cursor = self.cursor_offset();
        let start = self.content[..cursor].rfind('\n').map_or(0, |at| at + 1);
        let end = self.content[cursor..].find('\n').map_or(self.content.len(), |at| cursor + at);
        (start, end)
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_away(1.), cx);
    }

    /// The place so many rows under the cursor.
    fn row_away(&self, rows: f32) -> usize {
        let Some(shaped) = &self.last_layout else {
            return self.cursor_offset();
        };
        let at = shaped.position(self.cursor_offset());
        let row = (at.y / px(LINE_HEIGHT)).round() + rows;
        if row < 0. {
            0
        } else if row as usize >= shaped.rows {
            self.content.len()
        } else {
            shaped.index(point(at.x, px(LINE_HEIGHT) * row)).min(self.content.len())
        }
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_ends().0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_ends().1, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count > 1 {
            let at = self.index_for_mouse_position(event.position);
            let (from, to) = match event.click_count {
                2 => word_at(&self.content, at),
                _ => (0, self.content.len()),
            };
            self.move_to(from, cx);
            return self.select_to(to, cx);
        }
        self.is_selecting = true;

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n");
            let text = if self.rows.is_some() { text } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let (Some(bounds), Some(shaped)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        shaped.index(position - bounds.origin + point(self.scrolled, px(0.))).min(self.content.len())
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub(crate) fn content(&self) -> &str {
        &self.content
    }

    /// Replaces the text without announcing a change (it came from outside).
    pub(crate) fn set_content(&mut self, content: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = content.into();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.scrolled = px(0.);
        cx.notify();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        cx.emit(TextChanged(self.content.clone()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|chosen| {
                // Counted from the start of the new text, in UTF-16.
                let from = self.offset_to_utf16(range.start);
                self.range_from_utf16(&(from + chosen.start..from + chosen.end))
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());

        cx.emit(TextChanged(self.content.clone()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let shaped = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let corner = bounds.origin - point(self.scrolled, px(0.));
        Some(Bounds::from_corners(
            corner + shaped.position(range.start),
            corner + shaped.position(range.end) + point(px(0.), px(LINE_HEIGHT)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let within = self.last_bounds?.localize(&point)?;
        let index = self.last_layout.as_ref()?.index(within + gpui::point(self.scrolled, px(0.)));
        Some(self.offset_to_utf16(index.min(self.content.len())))
    }
}

/// Where the word before `index` starts.
fn word_before(text: &str, index: usize) -> usize {
    text.unicode_word_indices().map(|(at, _)| at).take_while(|at| *at < index).last().unwrap_or(0)
}

/// Where the word at or after `index` ends.
fn word_after(text: &str, index: usize) -> usize {
    let mut ends = text.unicode_word_indices().map(|(at, word)| at + word.len());
    ends.find(|end| *end > index).unwrap_or(text.len())
}

/// The word, or the gap between words, around `index`.
fn word_at(text: &str, index: usize) -> (usize, usize) {
    let mut parts = text.split_word_bound_indices().map(|(at, part)| (at, at + part.len()));
    parts.find(|(_, end)| *end > index).unwrap_or((text.len(), text.len()))
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    shaped: Option<Shaped>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    scrolled: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        let rows = input.rows.map_or(1, |rows| rows.max(input.last_layout.as_ref().map_or(1, |shaped| shaped.rows)));
        style.size.height = px(LINE_HEIGHT * rows as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();

        let (display_text, text_color) = if content.is_empty() {
            (input.placeholder.clone(), style.color.opacity(0.35))
        } else {
            (content, style.color)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = input.marked_range.as_ref() {
            vec![
                TextRun {
                    len: marked_range.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len() - marked_range.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let wrap = input.rows.map(|_| bounds.size.width);
        let before = input.last_layout.as_ref().map(|shaped| shaped.rows);
        let several = input.rows.is_some();
        let mut scrolled = input.scrolled;
        let shaped = window.text_system().shape_text(display_text, font_size, &runs, wrap, None);
        let shaped = Shaped::new(shaped.unwrap_or_default());
        if several && before != Some(shaped.rows) {
            // Its height comes from the rows of the last draw.
            window.request_animation_frame();
        }

        let at = shaped.position(cursor);
        if !several {
            let room = bounds.size.width - px(2.);
            let width = shaped.lines.first().map_or(px(0.), |(_, _, line)| line.width());
            scrolled = scrolled.min(at.x).max(at.x - room).min((width - room).max(px(0.))).max(px(0.));
        }
        let corner = bounds.origin - point(scrolled, px(0.));
        let tall = point(px(0.), px(LINE_HEIGHT));
        let (selection, cursor) = if selected_range.is_empty() {
            (Vec::new(), Some(fill(Bounds::new(corner + at, size(px(1.5), px(LINE_HEIGHT))), style.color)))
        } else {
            let (from, to) = (shaped.position(selected_range.start), shaped.position(selected_range.end));
            let (first, last) = ((from.y / tall.y).round() as usize, (to.y / tall.y).round() as usize);
            let rows = (first..=last).map(|row| {
                let y = tall.y * row as f32;
                let left = if row == first { from.x } else { px(0.) };
                let right = if row == last { to.x } else { bounds.size.width };
                fill(Bounds::from_corners(corner + point(left, y), corner + point(right, y) + tall), rgba(0x4C8DFF55))
            });
            (rows.collect(), None)
        };
        PrepaintState { shaped: Some(shaped), cursor, selection, scrolled }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for selection in prepaint.selection.drain(..) {
            window.paint_quad(selection)
        }
        let shaped = prepaint.shaped.take().unwrap();
        let corner = bounds.origin - point(prepaint.scrolled, px(0.));
        for (_, row, line) in &shaped.lines {
            let at = corner + point(px(0.), px(LINE_HEIGHT) * *row as f32);
            let _ = line.paint(at, px(LINE_HEIGHT), TextAlign::Left, None, window, cx);
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        let scrolled = prepaint.scrolled;
        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(shaped);
            input.last_bounds = Some(bounds);
            input.scrolled = scrolled;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let focused = self.focus_handle.is_focused(window);
        div()
            .flex()
            .key_context(if self.rows.is_some() { "TextInput lines" } else { KEY_CONTEXT })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::new_line))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .when(!self.bare, |this| {
                this.px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(if focused { colors.ring } else { colors.input })
                    .bg(colors.background)
                    .text_sm()
            })
            .text_color(colors.foreground)
            .line_height(px(LINE_HEIGHT))
            .overflow_hidden()
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_past_punctuation_and_accents() {
        let text = "Olá, você aí";
        assert_eq!(word_before(text, text.len()), text.find("aí").unwrap());
        assert_eq!(word_before(text, 0), 0);
        assert_eq!(word_after(text, 0), "Olá".len());
        assert_eq!(word_after(text, "Olá".len()), "Olá, você".len());
        assert_eq!(word_at(text, 1), (0, "Olá".len()));
        assert_eq!(word_at(text, text.len()), (text.len(), text.len()));
    }
}
