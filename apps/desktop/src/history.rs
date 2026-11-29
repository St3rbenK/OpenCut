//! Undo and redo, by snapshots of the edit. A snapshot is the tracks
//! (clips, transitions, captions, texts); a project is small, so copying
//! it before each change is cheap and can't miss a field.

use std::time::{Duration, Instant};

use crate::captions::CaptionTrack;
use crate::video_track::VideoTrack;

const LIMIT: usize = 200;
/// Edits with the same key this close together undo as one step (typing).
const COALESCE: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub(crate) struct EditState {
    pub captions: CaptionTrack,
    pub texts: CaptionTrack,
    pub video: VideoTrack,
}

impl EditState {
    /// Same edit, ignoring what is selected.
    pub(crate) fn same_content(&self, other: &Self) -> bool {
        self.captions.content_eq(&other.captions)
            && self.texts.content_eq(&other.texts)
            && self.video.content_eq(&other.video)
    }
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<EditState>,
    redo: Vec<EditState>,
    last: Option<(String, Instant)>,
}

impl History {
    /// Remembers the state from before an edit.
    pub(crate) fn record(&mut self, before: EditState) {
        self.last = None;
        self.push(before);
    }

    /// Like `record`, but repeated edits with the same key in quick
    /// succession (keystrokes in one field) become one step.
    pub(crate) fn record_coalesced(&mut self, key: String, before: EditState) {
        let now = Instant::now();
        let same = self
            .last
            .as_ref()
            .is_some_and(|(last, at)| *last == key && now.duration_since(*at) < COALESCE);
        if !same {
            self.push(before);
        }
        self.last = Some((key, now));
    }

    fn push(&mut self, before: EditState) {
        // Nothing changed since the last snapshot: keep one.
        if self.undo.last().is_some_and(|last| last.same_content(&before)) {
            self.redo.clear();
            return;
        }
        self.undo.push(before);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The state to go back to, skipping snapshots that match `current`
    /// (an edit that started but changed nothing, like a click on a clip).
    pub(crate) fn undo(&mut self, current: EditState) -> Option<EditState> {
        self.last = None;
        while let Some(previous) = self.undo.pop() {
            if !previous.same_content(&current) {
                self.redo.push(current);
                return Some(previous);
            }
        }
        None
    }

    pub(crate) fn redo(&mut self, current: EditState) -> Option<EditState> {
        self.last = None;
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::SelectMode;

    fn state(captions: &CaptionTrack) -> EditState {
        EditState {
            captions: captions.clone(),
            texts: CaptionTrack::default(),
            video: VideoTrack::default(),
        }
    }

    #[test]
    fn undo_and_redo_walk_the_edits() {
        let mut history = History::default();
        let mut captions = CaptionTrack::demo();
        let original = captions.clone();

        history.record(state(&captions));
        captions.select(0, SelectMode::Replace);
        captions.delete_selected();
        let after_delete = captions.clone();

        history.record(state(&captions));
        captions.add_caption(30.0);

        let back = history.undo(state(&captions)).unwrap();
        assert!(back.captions.content_eq(&after_delete));
        let back = history.undo(back).unwrap();
        assert!(back.captions.content_eq(&original));
        assert!(history.undo(back.clone()).is_none());

        let forward = history.redo(back).unwrap();
        assert!(forward.captions.content_eq(&after_delete));
    }

    #[test]
    fn selection_alone_is_not_an_edit() {
        let mut history = History::default();
        let mut captions = CaptionTrack::demo();
        history.record(state(&captions));
        captions.select(2, SelectMode::Replace);
        assert!(history.undo(state(&captions)).is_none());
    }

    #[test]
    fn typing_undoes_as_one_step() {
        let mut history = History::default();
        let mut captions = CaptionTrack::demo();
        let original = captions.clone();
        for text in ["H", "He", "Hey"] {
            history.record_coalesced("text-0".into(), state(&captions));
            captions.set_text(0, text.into());
        }
        let back = history.undo(state(&captions)).unwrap();
        assert!(back.captions.content_eq(&original));
        assert!(!history.can_undo());
    }
}
