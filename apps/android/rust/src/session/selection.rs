//! Commands for what is selected: clips on any track, texts and captions
//! together.

use std::path::{Path, PathBuf};

use editor::captions::{Caption, SelectMode};
use editor::video_track::{ClipId, CopiedClip, CopiedClips, MediaId};
use serde_json::{Value, json};

use super::command::{Answer, Command, Handled, problem, unknown};
use super::{CaptionTrack, Session};

/// What Copy took.
#[derive(Clone)]
pub(super) struct Clipboard {
    /// The clips, and the file of each: ids alone are reused, by other
    /// projects and after undoing an import.
    clips: Option<(CopiedClips, Vec<PathBuf>)>,
    texts: Vec<Caption>,
    captions: Vec<Caption>,
}

impl Clipboard {
    /// When the first text or caption starts.
    fn items_start(&self) -> Option<f64> {
        self.texts.iter().chain(&self.captions).map(|item| item.start).reduce(f64::min)
    }

    pub(super) fn file_moved(&mut self, from: &Path, to: &Path) {
        for path in self.clips.iter_mut().flat_map(|(_, files)| files) {
            if path == from {
                *path = to.to_path_buf();
            }
        }
    }
}

fn copied_media(clip: &mut CopiedClip) -> &mut MediaId {
    match clip {
        CopiedClip::Main(clip) => &mut clip.media,
        CopiedClip::Lane(_, clip) => &mut clip.media,
    }
}

fn on_main(copied: &CopiedClips) -> bool {
    copied.clips.iter().any(|clip| matches!(clip, CopiedClip::Main(_)))
}

impl Session {
    pub(super) fn clear_selection(&mut self) {
        self.video.select(None);
        self.captions.clear_selection();
        self.texts.clear_selection();
    }

    pub(super) fn select_clips(&mut self, clips: &[ClipId]) {
        self.video.select(None);
        for clip in clips {
            self.video.toggle_selected(*clip);
        }
    }

    /// Runs `change` and selects again what was: a drag moves what is selected.
    pub(super) fn keep_selection(&mut self, change: impl Fn(&mut Self) -> Answer) -> Answer {
        let clips = self.video.selection().to_vec();
        let ids = |track: &CaptionTrack| track.selected_captions().map(|item| item.id).collect::<Vec<_>>();
        let items = [ids(&self.captions), ids(&self.texts)];
        let result = change(self)?;
        let here: Vec<ClipId> = clips.into_iter().filter(|id| self.video.track_of(*id).is_some()).collect();
        self.select_clips(&here);
        for (track, ids) in [&mut self.captions, &mut self.texts].into_iter().zip(items) {
            track.clear_selection();
            for id in ids {
                if track.captions().iter().any(|item| item.id == id) {
                    track.select(id, SelectMode::Toggle);
                }
            }
        }
        Ok(result)
    }

    pub(super) fn selection_command(&mut self, op: &str, command: &Command) -> Handled {
        let answer = match op {
            "select" => self.select(command)?,
            "select_all" => {
                self.select_all();
                Value::Null
            }
            "delete" => {
                self.delete()?;
                Value::Null
            }
            "copy" => {
                if let Some(copied) = self.copied() {
                    self.clipboard = Some(copied);
                }
                Value::Null
            }
            "cut" => {
                let copied = self.copied();
                self.delete()?;
                self.clipboard = copied.or(self.clipboard.take());
                Value::Null
            }
            "paste" => self.paste(command.time("at")?)?,
            "duplicate" => {
                self.duplicate();
                Value::Null
            }
            "move_selection" => json!({ "moved": self.move_group(command.number("delta")?) }),
            "drop_selection" => {
                let dragged = self.clip(command)?;
                let time = if command.has("index") {
                    let index = command.id("index")? as usize;
                    self.start_before(dragged, index, |other| !self.video.is_selected(other))
                } else {
                    command.time("start")?
                };
                let from = self.video.clip_span(dragged).map_or(0.0, |(start, _)| start);
                self.video.drop_selection(dragged, time);
                let moved = self.video.clip_span(dragged).map_or(0.0, |(start, _)| start) - from;
                self.texts.move_selected(moved);
                self.captions.move_selected(moved);
                Value::Null
            }
            _ => return Ok(None),
        };
        Ok(Some(answer))
    }

    fn select(&mut self, command: &Command) -> Answer {
        let mode = match command.optional_text("mode")?.unwrap_or("only") {
            "only" => SelectMode::Replace,
            "toggle" => SelectMode::Toggle,
            "range" => SelectMode::Range,
            other => return Err(unknown("mode", other)),
        };
        match command.text("kind")? {
            "none" => self.clear_selection(),
            "clip" => {
                let id = self.any_clip(command)?;
                if mode != SelectMode::Toggle {
                    self.texts.clear_selection();
                    self.captions.clear_selection();
                }
                match mode {
                    SelectMode::Replace => self.video.select(Some(id)),
                    SelectMode::Toggle => self.video.toggle_selected(id),
                    SelectMode::Range => self.video.extend_selection(id),
                }
            }
            _ => {
                let (kind, id) = self.item(command)?;
                match mode {
                    SelectMode::Replace => self.clear_selection(),
                    SelectMode::Toggle => {}
                    // The track's own selection says where the range starts.
                    SelectMode::Range => {
                        self.video.select(None);
                        self.items_mut(kind.other()).clear_selection();
                    }
                }
                self.items_mut(kind).select(id, mode);
            }
        }
        Ok(Value::Null)
    }

    /// With only some captions (or texts) selected all of those first, so
    /// they can be styled together; then everything.
    fn select_all(&mut self) {
        let no_clips = self.video.selection().is_empty();
        let (captions, texts) = (self.captions.selection_len(), self.texts.selection_len());
        if no_clips && texts == 0 && captions > 0 && captions < self.captions.captions().len() {
            return self.captions.select_all();
        }
        if no_clips && captions == 0 && texts > 0 && texts < self.texts.captions().len() {
            return self.texts.select_all();
        }
        self.video.select_all();
        self.texts.select_all();
        self.captions.select_all();
    }

    fn delete(&mut self) -> Result<(), super::Problem> {
        let selection = self.video.selection();
        let items = self.texts.selection_len() + self.captions.selection_len();
        if items == 0 && !selection.is_empty() && selection.iter().all(|id| self.video.is_locked(*id)) {
            return Err(problem("locked", "That track is locked"));
        }
        self.video.delete_selected();
        self.captions.delete_selected();
        self.texts.delete_selected();
        Ok(())
    }

    fn copied(&self) -> Option<Clipboard> {
        let items = |track: &CaptionTrack| track.selected_captions().cloned().collect::<Vec<_>>();
        let clips = self.video.copy_selection().and_then(|mut copied| {
            let files = copied.clips.iter_mut();
            let files = files.map(|clip| self.video.asset(*copied_media(clip)).map(|asset| asset.path.clone()));
            let files = files.collect::<Option<Vec<_>>>()?;
            Some((copied, files))
        });
        let copied = Clipboard { clips, texts: items(&self.texts), captions: items(&self.captions) };
        (copied.clips.is_some() || copied.items_start().is_some()).then_some(copied)
    }

    /// Points copied clips at their files in this project. False if one of
    /// them isn't here.
    fn find_copied_media(&self, clipboard: &mut Clipboard) -> bool {
        let Some((copied, files)) = &mut clipboard.clips else {
            return true;
        };
        copied.clips.iter_mut().zip(files).all(|(clip, path)| {
            let found = self.video.media().iter().find(|asset| asset.path == *path);
            if let Some(asset) = found {
                *copied_media(clip) = asset.id;
            }
            found.is_some()
        })
    }

    /// Pastes at `time`, everything as far apart as it was.
    fn paste(&mut self, time: f64) -> Answer {
        let mut clipboard = self.clipboard.clone().ok_or_else(|| problem("nothing_copied", "Nothing copied yet"))?;
        if !self.find_copied_media(&mut clipboard) {
            return Err(problem("copied_media_missing", "A copied clip's file isn't in this project"));
        }
        self.clear_selection();
        let items = clipboard.items_start();
        let mut shift = time - items.unwrap_or(0.0);
        if let Some((copied, _)) = &clipboard.clips {
            let first = items.map_or(copied.start, |items| items.min(copied.start));
            let main = on_main(copied);
            // Clips for the main track go between others, not at `time`.
            let at = if main { time } else { time + copied.start - first };
            let pasted = self.video.paste_all(copied, at);
            if pasted.is_empty() {
                return Err(problem("locked", "That track is locked"));
            }
            shift = time - first;
            if main && let Some((start, _)) = self.video.clip_span(pasted[0]) {
                shift = start - copied.start;
            }
        }
        if let Some(items) = items {
            self.paste_items(&clipboard, shift.max(-items));
        }
        Ok(Value::Null)
    }

    fn paste_items(&mut self, copied: &Clipboard, shift: f64) {
        for (track, items) in [(&mut self.texts, &copied.texts), (&mut self.captions, &copied.captions)] {
            if let Some(start) = items.iter().map(|item| item.start).reduce(f64::min) {
                track.paste(items, start + shift);
            }
        }
    }

    /// Copies what is selected right after itself.
    fn duplicate(&mut self) {
        let Some(copied) = self.copied() else {
            return;
        };
        let end = copied.texts.iter().chain(&copied.captions).map(|item| item.end).fold(0.0, f64::max);
        let mut shift = end - copied.items_start().unwrap_or(0.0);
        if let Some((clips, _)) = &copied.clips {
            match copied.items_start() {
                Some(items) if !on_main(clips) => {
                    // The whole group goes after the last of it.
                    let spans = self.video.selection().iter().filter_map(|id| self.video.clip_span(*id));
                    let end = spans.map(|(_, end)| end).fold(end, f64::max);
                    shift = end - items.min(clips.start);
                    self.video.paste_all(clips, clips.start + shift);
                }
                _ => {
                    self.video.duplicate_selected();
                    let first = self.video.selection().first().and_then(|id| self.video.clip_span(*id));
                    shift = first.map_or(shift, |(start, _)| start - clips.start);
                }
            }
        }
        self.paste_items(&copied, shift);
    }

    /// Moves lane clips, texts and captions; main-track clips stay. Returns
    /// how far they went.
    fn move_group(&mut self, delta: f64) -> f64 {
        let items = self.texts.selected_captions().chain(self.captions.selected_captions());
        let first = items.map(|item| item.start).reduce(f64::min);
        let mut delta = delta.max(-first.unwrap_or(f64::INFINITY));
        let on_lane = |id: &ClipId| self.video.lane_clip(*id).is_some_and(|(lane, _)| !lane.locked);
        if self.video.selection().iter().any(on_lane) {
            delta = self.video.move_selected(delta);
        } else if first.is_none() {
            return 0.0;
        }
        self.texts.move_selected(delta);
        self.captions.move_selected(delta);
        delta
    }
}
