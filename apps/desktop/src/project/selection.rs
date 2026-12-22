//! Selecting, copying, moving and deleting several things at once: clips
//! on any track, texts and captions together.

use super::*;
use crate::captions::Caption;
use crate::video_track::{CopiedClip, CopiedClips, TrackId};

/// What Copy took.
#[derive(Clone, Default)]
pub(crate) struct Clipboard {
    /// The clips, and the file of each: ids alone are reused, by other
    /// projects and after undoing an import.
    clips: Option<(CopiedClips, Vec<PathBuf>)>,
    texts: Vec<Caption>,
    captions: Vec<Caption>,
}

impl Clipboard {
    fn is_empty(&self) -> bool {
        self.clips.is_none() && self.texts.is_empty() && self.captions.is_empty()
    }

    /// When the first text or caption starts.
    fn items_start(&self) -> Option<f64> {
        self.texts.iter().chain(&self.captions).map(|item| item.start).reduce(f64::min)
    }

    /// A media file was found somewhere else.
    pub(super) fn file_moved(&mut self, from: &Path, to: &Path) {
        for path in self.clips.iter_mut().flat_map(|(_, files)| files) {
            if path == from {
                *path = to.to_path_buf();
            }
        }
    }
}

/// Everything selected, by id.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Selected {
    pub clips: Vec<ClipId>,
    pub texts: Vec<CaptionId>,
    pub captions: Vec<CaptionId>,
}

/// A rectangle dragged over the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Marquee {
    pub tracks: Vec<TrackId>,
    /// Whether it touches the row of texts, and of captions.
    pub texts: bool,
    pub captions: bool,
    /// Timeline seconds.
    pub from: f64,
    pub to: f64,
}

fn copied_media(clip: &mut CopiedClip) -> &mut MediaId {
    match clip {
        CopiedClip::Main(clip) => &mut clip.media,
        CopiedClip::Lane(_, clip) => &mut clip.media,
    }
}

impl Project {
    pub(crate) fn selected(&self) -> Selected {
        let ids = |track: &CaptionTrack| track.selected_captions().map(|item| item.id).collect();
        Selected {
            clips: self.video.selection().to_vec(),
            texts: ids(&self.texts),
            captions: ids(&self.captions),
        }
    }

    /// How many things are selected, of any kind.
    pub(crate) fn selection_len(&self) -> usize {
        self.video.selection().len() + self.texts.selection_len() + self.captions.selection_len()
    }

    fn set_selected(&mut self, selected: &Selected) {
        self.video.select(None);
        for clip in &selected.clips {
            self.video.toggle_selected(*clip);
        }
        for (track, ids) in [(&mut self.texts, &selected.texts), (&mut self.captions, &selected.captions)] {
            track.clear_selection();
            for id in ids {
                track.select(*id, SelectMode::Toggle);
            }
        }
        self.selected_transition = None;
    }

    /// A press on a caption or text item. A plain press on something
    /// already selected keeps the whole selection, so it can be dragged;
    /// call `select_only_item` if the mouse goes up without a drag. With
    /// Toggle, clips stay selected too.
    pub(crate) fn select_item(
        &mut self,
        track: TextTrack,
        id: CaptionId,
        mode: SelectMode,
        cx: &mut Context<Self>,
    ) -> Option<f64> {
        cx.notify();
        self.selected_transition = None;
        self.ui.keyframe = None;
        if mode == SelectMode::Replace && self.track(track).is_selected(id) {
            return self.track(track).get(id).map(|item| item.start);
        }
        if mode != SelectMode::Toggle {
            let other = match track {
                TextTrack::Captions => TextTrack::Texts,
                TextTrack::Texts => TextTrack::Captions,
            };
            self.track_mut(other).clear_selection();
            self.video.select(None);
        }
        self.track_mut(track).select(id, mode)
    }

    pub(crate) fn select_only_item(&mut self, track: TextTrack, id: CaptionId, cx: &mut Context<Self>) {
        self.clear_selection(cx);
        self.track_mut(track).select(id, SelectMode::Replace);
    }

    /// Selects one clip alone.
    pub(crate) fn select_clip(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        self.clear_selection(cx);
        self.video.select(Some(clip));
    }

    /// A press on a clip: `select_item` for clips. Range selects everything
    /// from the last clip to this one, across the tracks between them.
    pub(crate) fn press_clip(&mut self, clip: ClipId, mode: SelectMode, cx: &mut Context<Self>) {
        self.selected_transition = None;
        self.ui.keyframe = None;
        match mode {
            SelectMode::Toggle => self.video.toggle_selected(clip),
            SelectMode::Range => {
                self.texts.clear_selection();
                self.captions.clear_selection();
                self.video.extend_selection(clip);
            }
            SelectMode::Replace if self.video.is_selected(clip) => {}
            SelectMode::Replace => self.select_clip(clip, cx),
        }
        cx.notify();
    }

    /// Ctrl+A: with only captions (or only texts) selected all of those
    /// first, so they can be styled together; then everything.
    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_transition = None;
        self.ui.keyframe = None;
        self.select_more();
        cx.notify();
    }

    fn select_more(&mut self) {
        for (track, others) in [
            (TextTrack::Captions, self.texts.selection_len()),
            (TextTrack::Texts, self.captions.selection_len()),
        ] {
            let (chosen, all) = (self.track(track).selection_len(), self.track(track).captions().len());
            if chosen > 0 && chosen < all && others == 0 && self.video.selection().is_empty() {
                return self.track_mut(track).select_all();
            }
        }
        self.video.select_all();
        self.texts.select_all();
        self.captions.select_all();
    }

    /// Starts a rectangle; with `add` what is selected now stays.
    pub(crate) fn begin_marquee(&mut self, add: bool, cx: &mut Context<Self>) {
        self.marquee = if add { self.selected() } else { Selected::default() };
        if !add {
            self.clear_selection(cx);
        }
    }

    /// Selects what the rectangle touches now; call it on every move.
    pub(crate) fn drag_marquee(&mut self, marquee: &Marquee, cx: &mut Context<Self>) {
        self.select_in(marquee);
        cx.notify();
    }

    fn select_in(&mut self, marquee: &Marquee) {
        let mut selected = self.marquee.clone();
        let inside = |track: &CaptionTrack, chosen: &mut Vec<CaptionId>| {
            for item in track.captions() {
                if item.start < marquee.to && item.end > marquee.from && !chosen.contains(&item.id) {
                    chosen.push(item.id);
                }
            }
        };
        if marquee.texts {
            inside(&self.texts, &mut selected.texts);
        }
        if marquee.captions {
            inside(&self.captions, &mut selected.captions);
        }
        self.set_selected(&selected);
        self.video.select_within(&marquee.tracks, marquee.from, marquee.to, true);
    }

    pub(crate) fn copy(&mut self, _: &mut Context<Self>) {
        if let Some(copied) = self.copied() {
            self.clipboard = Some(copied);
        }
    }

    pub(super) fn copied(&self) -> Option<Clipboard> {
        let items = |track: &CaptionTrack| track.selected_captions().cloned().collect();
        let clips = self.video.copy_selection().and_then(|mut copied| {
            let files = copied.clips.iter_mut().map(|clip| {
                self.video.asset(*copied_media(clip)).map(|asset| asset.path.clone())
            });
            let files = files.collect::<Option<Vec<_>>>()?;
            Some((copied, files))
        });
        let copied = Clipboard { clips, texts: items(&self.texts), captions: items(&self.captions) };
        (!copied.is_empty()).then_some(copied)
    }

    pub(crate) fn can_paste(&self) -> bool {
        self.clipboard.is_some()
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

    pub(crate) fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        // What was copied goes, not a keyframe picked on it.
        self.ui.keyframe = None;
        self.delete_selected(cx);
    }

    /// Pastes at the playhead, everything as far apart as it was.
    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(mut clipboard) = self.clipboard.clone() else {
            return;
        };
        if !self.find_copied_media(&mut clipboard) {
            return self.say("A copied clip's file isn't in this project", cx);
        }
        self.checkpoint();
        self.clear_selection(cx);
        self.paste_at(&clipboard, self.playhead);
        self.edited(cx);
    }

    fn paste_at(&mut self, clipboard: &Clipboard, time: f64) {
        let items = clipboard.items_start();
        let mut shift = time - items.unwrap_or(0.0);
        if let Some((copied, _)) = &clipboard.clips {
            let on_main = copied.clips.iter().any(|clip| matches!(clip, CopiedClip::Main(_)));
            let first = items.map_or(copied.start, |items| items.min(copied.start));
            // Clips for the main track go between others, not at `time`.
            let at = if on_main { time } else { time + copied.start - first };
            let pasted = self.video.paste_all(copied, at);
            shift = time - first;
            if on_main && let Some((start, _)) = pasted.first().and_then(|id| self.video.clip_span(*id)) {
                shift = start - copied.start;
            }
        }
        if let Some(items) = items {
            self.paste_items(&clipboard.texts, &clipboard.captions, shift.max(-items));
        }
    }

    fn paste_items(&mut self, texts: &[Caption], captions: &[Caption], shift: f64) {
        for (track, items) in [(&mut self.texts, texts), (&mut self.captions, captions)] {
            if let Some(start) = items.iter().map(|item| item.start).reduce(f64::min) {
                track.paste(items, start + shift);
            }
        }
    }

    /// Copies what is selected right after itself.
    pub(crate) fn duplicate(&mut self, cx: &mut Context<Self>) {
        if self.selection_len() > 0 {
            self.edit(cx, Self::duplicate_now);
        }
    }

    fn duplicate_now(&mut self) {
        let Some(copied) = self.copied() else {
            return;
        };
        let items = || copied.texts.iter().chain(&copied.captions);
        let end = items().map(|item| item.end).fold(0.0, f64::max);
        let mut shift = end - copied.items_start().unwrap_or(0.0);
        if let Some((clips, _)) = &copied.clips {
            let on_main = clips.clips.iter().any(|clip| matches!(clip, CopiedClip::Main(_)));
            if !on_main && copied.items_start().is_some() {
                // The whole group goes after the last of it.
                let spans = self.video.selection().iter().filter_map(|id| self.video.clip_span(*id));
                let end = spans.map(|(_, end)| end).fold(end, f64::max);
                shift = end - copied.items_start().unwrap_or(0.0).min(clips.start);
                self.video.paste_all(clips, clips.start + shift);
            } else {
                self.video.duplicate_selected();
                let first = self.video.selection().first().and_then(|id| self.video.clip_span(*id));
                shift = first.map_or(shift, |(start, _)| start - clips.start);
            }
        }
        self.paste_items(&copied.texts, &copied.captions, shift);
    }

    /// Moves the selected lane clips, texts and captions together, live
    /// while dragging: call `checkpoint` when the drag begins. Returns how
    /// far they went; main-track clips stay (see `drop_selection`).
    pub(crate) fn move_selection(&mut self, delta: f64, cx: &mut Context<Self>) -> f64 {
        let moved = self.move_group(delta);
        self.replay_soon(cx);
        moved
    }

    fn move_group(&mut self, delta: f64) -> f64 {
        let items = self.texts.selected_captions().chain(self.captions.selected_captions());
        let first = items.map(|item| item.start).reduce(f64::min);
        let mut delta = delta.max(-first.unwrap_or(f64::INFINITY));
        let on_lane = |id: &&ClipId| self.video.lane_clip(**id).is_some_and(|(lane, _)| !lane.locked);
        if self.video.selection().iter().any(|id| on_lane(&id)) {
            delta = self.video.move_selected(delta);
        } else if first.is_none() {
            return 0.0;
        }
        self.texts.move_selected(delta);
        self.captions.move_selected(delta);
        delta
    }

    /// Drops a selection of several clips with `dragged`, one of them,
    /// starting at `time`; texts and captions go along. For the drop mark
    /// see `video.selection_drop_index`.
    pub(crate) fn drop_selection(&mut self, dragged: ClipId, time: f64, cx: &mut Context<Self>) {
        self.edit(cx, |project| {
            let start = |project: &Self| project.video.clip_span(dragged).map_or(0.0, |(start, _)| start);
            let from = start(project);
            project.video.drop_selection(dragged, time);
            let moved = start(project) - from;
            project.texts.move_selected(moved);
            project.captions.move_selected(moved);
        });
    }

    /// Moves the selection by whole frames.
    pub(crate) fn nudge(&mut self, frames: i32, cx: &mut Context<Self>) {
        // Without anything to move, an empty step would only lose the redo.
        let items = self.texts.selection_len() + self.captions.selection_len();
        let moves = |id: &ClipId| self.video.lane_clip(*id).is_some_and(|(lane, _)| !lane.locked);
        if items == 0 && !self.video.selection().iter().any(moves) {
            return;
        }
        self.checkpoint_coalesced("nudge".into());
        let delta = f64::from(frames) / self.frame_rate();
        self.move_selection(delta, cx);
    }

    /// Deletes the keyframe picked on the timeline, or else everything
    /// selected.
    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if let Some((clip, at)) = self.ui.keyframe.take() {
            return self.delete_keyframes_at(clip, at, cx);
        }
        if self.selection_len() == 0 && self.selected_transition.is_none() {
            return;
        }
        self.edit(cx, |project| {
            project.video.delete_selected();
            project.captions.delete_selected();
            project.texts.delete_selected();
            if let Some(clip) = project.selected_transition.take() {
                project.video.set_transition(clip, None);
            }
        });
        if !self.video.selection().is_empty() {
            self.say("Clips on locked tracks stay", cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{info, with_clip};
    use super::*;

    /// Two main clips (0..60, 60..120), an overlay at 70, a text at 72.
    fn mixed() -> (Project, [ClipId; 3]) {
        let mut project = with_clip("a.mp4");
        let media = project.video.media()[0].id;
        let first = project.video.selected().unwrap();
        let second = project.video.append(media).unwrap();
        let over = project.video.add_to_lane(LaneKind::Video, media, 70.0).unwrap();
        project.texts.add_text(72.0, 3.0, "Hi".into(), CaptionStyle::default(), (0.5, 0.5));
        (project, [first, second, over])
    }

    #[test]
    fn a_copied_clip_follows_its_file_not_its_id() {
        let first = with_clip("interview.mp4");
        let mut copied = first.copied().unwrap();

        // Another project, or another import after an undo: same id.
        let other = with_clip("intro.mp4");
        assert_eq!(other.video.media()[0].id, first.video.media()[0].id);
        assert!(!other.find_copied_media(&mut copied));

        // The same file under another id.
        let mut both = with_clip("intro.mp4");
        let id = both.video.add_media("interview.mp4".into(), info());
        assert!(both.find_copied_media(&mut copied));
        assert_eq!(*copied_media(&mut copied.clips.as_mut().unwrap().0.clips[0]), id);

        // And wherever the file went.
        copied.file_moved(Path::new("interview.mp4"), Path::new("intro.mp4"));
        assert!(other.find_copied_media(&mut copied));
    }

    #[test]
    fn texts_are_pasted_as_far_from_the_clips_as_they_were() {
        let (mut project, [first, second, over]) = mixed();
        let text = project.texts.captions()[0].id;
        project.set_selected(&Selected { clips: vec![second, over], texts: vec![text], captions: vec![] });
        let copied = project.copied().unwrap();
        // After the first clip: the text is still 12 s into the second.
        project.paste_at(&copied, 1.0);
        let pasted = project.selected();
        let start = |id| project.video.clip_span(id).unwrap().0;
        assert_eq!((start(pasted.clips[0]), start(pasted.clips[1])), (60.0, 70.0));
        assert_eq!(project.texts.get(pasted.texts[0]).unwrap().start, 72.0);
        assert_eq!(start(first), 0.0);

        // Without main clips the first thing lands at the playhead.
        project.set_selected(&Selected { clips: vec![over], texts: vec![text], captions: vec![] });
        let copied = project.copied().unwrap();
        project.paste_at(&copied, 5.0);
        let pasted = project.selected();
        assert_eq!(project.video.clip_span(pasted.clips[0]).unwrap().0, 5.0);
        assert_eq!(project.texts.get(pasted.texts[0]).unwrap().start, 7.0);
    }

    #[test]
    fn a_duplicated_group_goes_after_itself() {
        let (mut project, [_, _, over]) = mixed();
        let text = project.texts.captions()[0].id;
        project.set_selected(&Selected { clips: vec![over], texts: vec![text], captions: vec![] });
        project.duplicate_now();
        let copies = project.selected();
        assert_eq!(project.video.clip_span(copies.clips[0]).unwrap().0, 130.0);
        assert_eq!(project.texts.get(copies.texts[0]).unwrap().start, 132.0);

        project.set_selected(&Selected { texts: vec![text], ..Default::default() });
        project.duplicate_now();
        assert_eq!(project.texts.get(project.selected().texts[0]).unwrap().start, 75.0);
    }

    #[test]
    fn a_group_stops_together() {
        let (mut project, [_, _, over]) = mixed();
        let text = project.texts.captions()[0].id;
        let caption = project.captions.add_caption(4.0);
        project.set_selected(&Selected { clips: vec![over], texts: vec![text], captions: vec![caption] });
        assert_eq!(project.move_group(-50.0), -4.0);
        assert_eq!(project.video.clip_span(over).unwrap().0, 66.0);
        assert_eq!(project.texts.get(text).unwrap().start, 68.0);
        assert_eq!(project.captions.get(caption).unwrap().start, 0.0);
    }

    #[test]
    fn a_rectangle_can_shrink_again() {
        let (mut project, [first, second, over]) = mixed();
        let text = project.texts.captions()[0].id;
        project.set_selected(&Selected { clips: vec![first], ..Default::default() });
        project.marquee = project.selected();
        let mut marquee =
            Marquee { tracks: project.video.tracks(), texts: true, captions: true, from: 65.0, to: 80.0 };
        project.select_in(&marquee);
        assert_eq!(project.selection_len(), 4);
        marquee.to = 71.0;
        project.select_in(&marquee);
        let selected = project.selected();
        assert!(selected.texts.is_empty() && !selected.texts.contains(&text));
        assert!([first, second, over].iter().all(|id| selected.clips.contains(id)));
        marquee.tracks.clear();
        project.select_in(&marquee);
        assert_eq!(project.selected().clips, [first]);
    }

    #[test]
    fn select_all_takes_the_captions_first() {
        let (mut project, _) = mixed();
        let caption = project.captions.add_caption(0.0);
        project.captions.add_caption(5.0);
        project.set_selected(&Selected { captions: vec![caption], ..Default::default() });
        project.select_more();
        assert_eq!((project.captions.selection_len(), project.selection_len()), (2, 2));
        project.select_more();
        assert_eq!(project.selection_len(), 6);
    }
}
