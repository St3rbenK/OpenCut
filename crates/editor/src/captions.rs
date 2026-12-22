//! Caption track model: captions, their styles, and which ones are selected.
//!
//! Selection works like a file list: a plain click selects one caption,
//! Cmd/Ctrl-click toggles one, and Shift-click selects the range from the
//! last clicked caption. Style edits apply to every selected caption at once.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub type CaptionId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptionPosition {
    Top,
    Middle,
    #[default]
    Bottom,
}

impl CaptionPosition {
    pub const ALL: [Self; 3] = [Self::Top, Self::Middle, Self::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Middle => "Middle",
            Self::Bottom => "Bottom",
        }
    }
}

/// Text colors offered in the inspector, as 0xRRGGBB.
pub const CAPTION_COLORS: [u32; 8] = [
    0xFFFFFF, 0x000000, 0xFFD60A, 0xFF453A, 0x32D74B, 0x0A84FF, 0xBF5AF2, 0xFF9F0A,
];

pub const MIN_FONT_SIZE: f32 = 12.0;
pub const MAX_FONT_SIZE: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionStyle {
    pub font_size: f32,
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub background: bool,
    pub position: CaptionPosition,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            font_size: 32.0,
            color: 0xFFFFFF,
            bold: false,
            italic: false,
            background: true,
            position: CaptionPosition::Bottom,
        }
    }
}

/// One style edit, applied to every selected caption.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleChange {
    FontSizeBy(f32),
    Color(u32),
    Bold(bool),
    Italic(bool),
    Background(bool),
    Position(CaptionPosition),
}

impl StyleChange {
    fn apply(self, style: &mut CaptionStyle) {
        match self {
            Self::FontSizeBy(delta) => {
                style.font_size = (style.font_size + delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
            }
            Self::Color(color) => style.color = color,
            Self::Bold(bold) => style.bold = bold,
            Self::Italic(italic) => style.italic = italic,
            Self::Background(background) => style.background = background,
            Self::Position(position) => style.position = position,
        }
    }
}

/// A style field across the selection: one shared value, or mixed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shared<T> {
    Same(T),
    Mixed,
}

impl<T: PartialEq + Copy> Shared<T> {
    fn of(mut values: impl Iterator<Item = T>) -> Option<Self> {
        let first = values.next()?;
        Some(if values.all(|value| value == first) {
            Self::Same(first)
        } else {
            Self::Mixed
        })
    }

    pub fn is(self, value: T) -> bool {
        self == Self::Same(value)
    }
}

/// The style of the selection, field by field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionStyle {
    pub font_size: Shared<f32>,
    pub color: Shared<u32>,
    pub bold: Shared<bool>,
    pub italic: Shared<bool>,
    pub background: Shared<bool>,
    pub position: Shared<CaptionPosition>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: CaptionId,
    /// Seconds from the start of the timeline.
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub style: CaptionStyle,
    /// Free placement as the text's center, 0..1 across and down the frame.
    /// Captions leave it empty and sit in their top/middle/bottom slot.
    #[serde(default)]
    pub anchor: Option<(f32, f32)>,
}

/// Shortest item a trim may leave, in seconds.
pub const MIN_ITEM: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    /// Select only this caption.
    Replace,
    /// Add or remove this caption (Cmd/Ctrl-click).
    Toggle,
    /// Select from the anchor to this caption (Shift-click).
    Range,
}

impl SelectMode {
    pub fn from_modifiers(shift: bool, secondary: bool) -> Self {
        if shift {
            Self::Range
        } else if secondary {
            Self::Toggle
        } else {
            Self::Replace
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CaptionTrack {
    /// Kept sorted by start time.
    captions: Vec<Caption>,
    #[serde(skip)]
    selected: BTreeSet<CaptionId>,
    #[serde(skip)]
    anchor: Option<CaptionId>,
    next_id: CaptionId,
}

impl CaptionTrack {
    #[cfg(test)]
    pub fn demo() -> Self {
        let mut track = Self::default();
        let lines = [
            "Welcome to OpenCut.",
            "Click a caption to select it.",
            "Shift-click to select a range,",
            "or Cmd/Ctrl-click to pick several.",
            "Then change the style in the inspector",
            "and every selected caption updates at once.",
            "Import an .srt file to edit your own captions.",
        ];
        for (index, text) in lines.iter().enumerate() {
            let start = index as f64 * 2.5;
            track.push(
                start,
                start + 2.2,
                text.to_string(),
                CaptionStyle::default(),
            );
        }
        track
    }

    pub fn captions(&self) -> &[Caption] {
        &self.captions
    }

    pub fn duration(&self) -> f64 {
        self.captions
            .iter()
            .map(|caption| caption.end)
            .fold(0.0, f64::max)
    }

    fn push(&mut self, start: f64, end: f64, text: String, style: CaptionStyle) -> CaptionId {
        let id = self.next_id;
        self.next_id += 1;
        self.captions.push(Caption {
            id,
            start,
            end,
            text,
            style,
            anchor: None,
        });
        self.sort();
        id
    }

    fn sort(&mut self) {
        self.captions
            .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    }

    /// Same captions, ignoring the selection.
    pub fn content_eq(&self, other: &Self) -> bool {
        self.captions == other.captions
    }

    pub fn get(&self, id: CaptionId) -> Option<&Caption> {
        self.captions.iter().find(|caption| caption.id == id)
    }

    /// Adds a free-standing text item and selects it alone.
    pub fn add_text(
        &mut self,
        start: f64,
        duration: f64,
        text: String,
        style: CaptionStyle,
        anchor: (f32, f32),
    ) -> CaptionId {
        let id = self.push(start, start + duration, text, style);
        if let Some(item) = self.captions.iter_mut().find(|item| item.id == id) {
            item.anchor = Some(anchor);
        }
        self.select(id, SelectMode::Replace);
        id
    }

    /// Pastes copies of items so the first starts at `start`, and selects
    /// them.
    pub fn paste(&mut self, items: &[Caption], start: f64) {
        let Some(first) = items.iter().map(|item| item.start).min_by(f64::total_cmp) else {
            return;
        };
        self.selected.clear();
        for item in items {
            let from = item.start - first + start;
            let id = self.push(from, from + item.end - item.start, item.text.clone(), item.style);
            if let Some(added) = self.captions.iter_mut().find(|added| added.id == id) {
                added.anchor = item.anchor;
            }
            self.selected.insert(id);
        }
    }

    pub fn set_text(&mut self, id: CaptionId, text: String) {
        if let Some(item) = self.captions.iter_mut().find(|item| item.id == id) {
            item.text = text;
        }
    }

    pub fn set_anchor(&mut self, id: CaptionId, anchor: (f32, f32)) {
        if let Some(item) = self.captions.iter_mut().find(|item| item.id == id) {
            item.anchor = Some((anchor.0.clamp(0.0, 1.0), anchor.1.clamp(0.0, 1.0)));
        }
    }

    /// Moves every selected item by `delta` seconds, keeping their lengths
    /// and spacing; none goes before zero.
    pub fn move_selected(&mut self, delta: f64) {
        let earliest = self
            .selected_captions()
            .map(|item| item.start)
            .fold(f64::INFINITY, f64::min);
        if !earliest.is_finite() {
            return;
        }
        let delta = delta.max(-earliest);
        for item in &mut self.captions {
            if self.selected.contains(&item.id) {
                item.start += delta;
                item.end += delta;
            }
        }
        self.sort();
    }

    /// Moves one edge of an item by `delta` seconds.
    pub fn trim(&mut self, id: CaptionId, edge: Edge, delta: f64) {
        if let Some(item) = self.captions.iter_mut().find(|item| item.id == id) {
            match edge {
                Edge::Start => item.start = (item.start + delta).clamp(0.0, item.end - MIN_ITEM),
                Edge::End => item.end = (item.end + delta).max(item.start + MIN_ITEM),
            }
        }
        self.sort();
    }

    /// Adds a two-second caption at `start`, styled like the selection's first caption.
    pub fn add_caption(&mut self, start: f64) -> CaptionId {
        let style = self
            .selected_captions()
            .next()
            .map(|caption| caption.style)
            .unwrap_or_default();
        let number = self.captions.len() + 1;
        let id = self.push(start, start + 2.0, format!("Caption {number}"), style);
        self.select(id, SelectMode::Replace);
        id
    }

    /// Replaces the captions that overlap `start..end` with `cues`, keeping
    /// the rest: transcribing one clip doesn't wipe the others' captions.
    pub fn replace_range(&mut self, start: f64, end: f64, cues: Vec<(f64, f64, String)>) {
        self.captions
            .retain(|caption| caption.end <= start || caption.start >= end);
        self.selected.clear();
        self.anchor = None;
        for (cue_start, cue_end, text) in cues {
            self.push(cue_start, cue_end, text, CaptionStyle::default());
        }
    }

    pub fn replace_all(&mut self, cues: Vec<(f64, f64, String)>) {
        self.captions.clear();
        self.selected.clear();
        self.anchor = None;
        for (start, end, text) in cues {
            self.push(start, end, text, CaptionStyle::default());
        }
    }

    pub fn is_selected(&self, id: CaptionId) -> bool {
        self.selected.contains(&id)
    }

    pub fn selection_len(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_captions(&self) -> impl Iterator<Item = &Caption> {
        self.captions
            .iter()
            .filter(|caption| self.selected.contains(&caption.id))
    }

    fn index_of(&self, id: CaptionId) -> Option<usize> {
        self.captions.iter().position(|caption| caption.id == id)
    }

    /// Updates the selection. Returns the clicked caption's start when the
    /// playhead should jump to it (it was selected, not deselected).
    pub fn select(&mut self, id: CaptionId, mode: SelectMode) -> Option<f64> {
        let index = self.index_of(id)?;
        let start = self.captions[index].start;
        match mode {
            SelectMode::Replace => {
                self.selected.clear();
                self.selected.insert(id);
                self.anchor = Some(id);
                Some(start)
            }
            SelectMode::Toggle => {
                self.anchor = Some(id);
                if self.selected.remove(&id) {
                    None
                } else {
                    self.selected.insert(id);
                    Some(start)
                }
            }
            SelectMode::Range => {
                let anchor = self.anchor.and_then(|anchor| self.index_of(anchor));
                let Some(anchor) = anchor else {
                    return self.select(id, SelectMode::Replace);
                };
                let (from, to) = (anchor.min(index), anchor.max(index));
                self.selected.clear();
                self.selected
                    .extend(self.captions[from..=to].iter().map(|caption| caption.id));
                Some(start)
            }
        }
    }

    pub fn select_all(&mut self) {
        self.selected = self.captions.iter().map(|caption| caption.id).collect();
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }

    pub fn delete_selected(&mut self) {
        let selected = std::mem::take(&mut self.selected);
        self.captions
            .retain(|caption| !selected.contains(&caption.id));
        self.anchor = None;
    }

    /// Applies one style change to every selected caption.
    pub fn apply_style(&mut self, change: StyleChange) {
        for caption in &mut self.captions {
            if self.selected.contains(&caption.id) {
                change.apply(&mut caption.style);
            }
        }
    }

    /// The selection's style, or `None` when nothing is selected.
    pub fn selection_style(&self) -> Option<SelectionStyle> {
        let styles = || self.selected_captions().map(|caption| caption.style);
        Some(SelectionStyle {
            font_size: Shared::of(styles().map(|style| style.font_size))?,
            color: Shared::of(styles().map(|style| style.color))?,
            bold: Shared::of(styles().map(|style| style.bold))?,
            italic: Shared::of(styles().map(|style| style.italic))?,
            background: Shared::of(styles().map(|style| style.background))?,
            position: Shared::of(styles().map(|style| style.position))?,
        })
    }

    /// Captions visible at the playhead.
    pub fn active_at(&self, time: f64) -> impl Iterator<Item = &Caption> {
        self.captions
            .iter()
            .filter(move |caption| caption.start <= time && time < caption.end)
    }

    pub fn to_srt(&self) -> String {
        srt::write(
            self.captions
                .iter()
                .map(|caption| (caption.start, caption.end, caption.text.as_str())),
        )
    }
}

pub fn format_timestamp(seconds: f64) -> String {
    let total = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{:02}:{:02}.{}", total / 600, (total / 10) % 60, total % 10)
}

pub mod srt {
    /// Parses SubRip text into (start, end, text) cues. Malformed blocks are skipped.
    pub fn parse(input: &str) -> Vec<(f64, f64, String)> {
        let input = input.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        input
            .split("\n\n")
            .filter_map(|block| {
                let mut lines = block
                    .lines()
                    .map(str::trim_end)
                    .skip_while(|l| l.is_empty());
                let mut line = lines.next()?;
                if !line.contains("-->") {
                    line = lines.next()?;
                }
                let (start, end) = line.split_once("-->")?;
                let start = parse_time(start.trim())?;
                let end = parse_time(end.split_whitespace().next()?)?;
                let text = lines.collect::<Vec<_>>().join("\n");
                (!text.trim().is_empty()).then_some((start, end.max(start), text))
            })
            .collect()
    }

    fn parse_time(value: &str) -> Option<f64> {
        let (clock, millis) = value.split_once([',', '.']).unwrap_or((value, "0"));
        let mut parts = clock.split(':').rev();
        let seconds: f64 = parts.next()?.trim().parse().ok()?;
        let minutes: f64 = parts.next().unwrap_or("0").trim().parse().ok()?;
        let hours: f64 = parts.next().unwrap_or("0").trim().parse().ok()?;
        let millis: f64 = format!("0.{}", millis.trim()).parse().ok()?;
        Some(hours * 3600.0 + minutes * 60.0 + seconds + millis)
    }

    fn format_time(seconds: f64) -> String {
        let millis = (seconds.max(0.0) * 1000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            millis / 3_600_000,
            (millis / 60_000) % 60,
            (millis / 1000) % 60,
            millis % 1000
        )
    }

    pub fn write<'a>(cues: impl Iterator<Item = (f64, f64, &'a str)>) -> String {
        let mut out = String::new();
        for (index, (start, end, text)) in cues.enumerate() {
            out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                index + 1,
                format_time(start),
                format_time(end),
                text
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(track: &CaptionTrack) -> Vec<CaptionId> {
        track.selected_captions().map(|c| c.id).collect()
    }

    #[test]
    fn replace_toggle_and_range_selection() {
        let mut track = CaptionTrack::demo();
        track.select(1, SelectMode::Replace);
        assert_eq!(ids(&track), [1]);
        track.select(3, SelectMode::Toggle);
        assert_eq!(ids(&track), [1, 3]);
        track.select(5, SelectMode::Range);
        assert_eq!(ids(&track), [3, 4, 5]);
        track.select(2, SelectMode::Range);
        assert_eq!(ids(&track), [2, 3]);
        track.select(2, SelectMode::Toggle);
        assert_eq!(ids(&track), [3]);
    }

    #[test]
    fn style_changes_apply_to_every_selected_caption() {
        let mut track = CaptionTrack::demo();
        track.select(0, SelectMode::Replace);
        track.select(2, SelectMode::Range);
        track.apply_style(StyleChange::Color(0xFFD60A));
        track.apply_style(StyleChange::Bold(true));
        track.apply_style(StyleChange::FontSizeBy(4.0));

        for caption in track.captions() {
            let selected = caption.id <= 2;
            assert_eq!(caption.style.bold, selected);
            assert_eq!(caption.style.color == 0xFFD60A, selected);
            assert_eq!(caption.style.font_size == 36.0, selected);
        }
    }

    #[test]
    fn selection_style_reports_mixed_values() {
        let mut track = CaptionTrack::demo();
        assert_eq!(track.selection_style(), None);
        track.select(0, SelectMode::Replace);
        track.apply_style(StyleChange::Italic(true));
        track.select(1, SelectMode::Toggle);
        let style = track.selection_style().unwrap();
        assert_eq!(style.italic, Shared::Mixed);
        assert_eq!(style.color, Shared::Same(0xFFFFFF));
    }

    #[test]
    fn font_size_is_clamped() {
        let mut track = CaptionTrack::demo();
        track.select_all();
        track.apply_style(StyleChange::FontSizeBy(1000.0));
        assert!(
            track
                .captions()
                .iter()
                .all(|c| c.style.font_size == MAX_FONT_SIZE)
        );
    }

    #[test]
    fn srt_round_trip() {
        let input = "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\nHello\r\nworld\r\n\r\n2\r\n00:01:00,000 --> 00:01:02,250 X1:0\r\nBye\r\n";
        let cues = srt::parse(input);
        assert_eq!(
            cues,
            [
                (1.5, 3.0, "Hello\nworld".to_string()),
                (60.0, 62.25, "Bye".to_string())
            ]
        );
        let mut track = CaptionTrack::default();
        track.replace_all(cues.clone());
        assert_eq!(srt::parse(&track.to_srt()), cues);
    }

    #[test]
    fn delete_selected_removes_only_selection() {
        let mut track = CaptionTrack::demo();
        let before = track.captions().len();
        track.select(0, SelectMode::Replace);
        track.select(1, SelectMode::Toggle);
        track.delete_selected();
        assert_eq!(track.captions().len(), before - 2);
        assert_eq!(track.selection_len(), 0);
    }

    #[test]
    fn moving_keeps_spacing_and_stops_at_zero() {
        let mut track = CaptionTrack::demo();
        track.select(1, SelectMode::Replace);
        track.select(2, SelectMode::Toggle);
        track.move_selected(1.0);
        let starts: Vec<f64> = track.selected_captions().map(|c| c.start).collect();
        assert_eq!(starts, [3.5, 6.0]);
        track.move_selected(-100.0);
        let starts: Vec<f64> = track.selected_captions().map(|c| c.start).collect();
        assert_eq!(starts, [0.0, 2.5]);
    }

    #[test]
    fn trimming_keeps_a_minimum_length() {
        let mut track = CaptionTrack::demo();
        track.trim(0, Edge::End, -10.0);
        let item = track.get(0).unwrap();
        assert!((item.end - item.start - MIN_ITEM).abs() < 1e-9);
        track.trim(0, Edge::Start, -10.0);
        assert_eq!(track.get(0).unwrap().start, 0.0);
    }

    #[test]
    fn text_items_have_a_free_position() {
        let mut track = CaptionTrack::default();
        let id = track.add_text(1.0, 3.0, "Title".into(), CaptionStyle::default(), (0.5, 0.5));
        track.set_anchor(id, (1.4, 0.2));
        assert_eq!(track.get(id).unwrap().anchor, Some((1.0, 0.2)));
        assert!(track.is_selected(id));
    }

    #[test]
    fn replacing_a_range_keeps_the_rest() {
        let mut track = CaptionTrack::demo(); // 0, 2.5, 5, 7.5, ...
        track.replace_range(2.4, 5.1, vec![(3.0, 4.0, "new".into())]);
        let texts: Vec<_> = track.captions().iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts[0], "Welcome to OpenCut.");
        assert_eq!(texts[1], "new");
        assert_eq!(texts.len(), 7 - 2 + 1);
    }

    #[test]
    fn pasting_keeps_spacing_style_and_place() {
        let mut track = CaptionTrack::default();
        let style = CaptionStyle { bold: true, ..CaptionStyle::default() };
        track.add_text(1.0, 2.0, "a".into(), style, (0.2, 0.3));
        track.add_text(4.0, 1.0, "b".into(), style, (0.5, 0.5));
        track.select_all();
        let copied: Vec<Caption> = track.selected_captions().cloned().collect();
        track.paste(&copied, 10.0);
        let pasted: Vec<_> = track.selected_captions().map(|c| (c.start, c.end, c.anchor, c.style.bold)).collect();
        assert_eq!(pasted, [(10.0, 12.0, Some((0.2, 0.3)), true), (13.0, 14.0, Some((0.5, 0.5)), true)]);
        assert_eq!(track.captions().len(), 4);
    }
}
