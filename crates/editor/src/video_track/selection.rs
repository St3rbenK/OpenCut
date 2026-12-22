//! Several clips at once, across the main track and the lanes.

use super::*;

/// Clips on the clipboard, in the order they were on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedClips {
    pub clips: Vec<CopiedClip>,
    /// Timeline seconds where the first main-track clip started, or
    /// without one the first clip.
    pub start: f64,
}

impl VideoTrack {
    /// Every selected clip, in the order they were selected.
    pub fn selection(&self) -> &[ClipId] {
        &self.selection
    }

    pub fn is_selected(&self, id: ClipId) -> bool {
        self.selection.contains(&id)
    }

    /// Where a clip starts and ends on the timeline.
    pub fn clip_span(&self, id: ClipId) -> Option<(f64, f64)> {
        match self.lane_clip(id) {
            Some((_, clip)) => Some((clip.start, clip.end())),
            None => self.placed().find(|placed| placed.clip.id == id).map(|placed| (placed.start, placed.end())),
        }
    }

    /// Adds a clip to the selection, or takes it out if it is in it.
    pub fn toggle_selected(&mut self, id: ClipId) {
        if self.is_selected(id) {
            self.selection.retain(|selected| *selected != id);
        } else if self.track_of(id).is_some() {
            self.selection.push(id);
        }
    }

    /// Selects everything from the primary clip to `id`, on the tracks
    /// between them (shift-click). `id` becomes the primary one.
    pub fn extend_selection(&mut self, id: ClipId) {
        let Some(from) = self.selected().filter(|from| *from != id) else {
            return self.select(Some(id));
        };
        let place = |track: &Self, id| Some((track.track_of(id)?, track.clip_span(id)?));
        let (Some((track_a, a)), Some((track_b, b))) = (place(self, from), place(self, id)) else {
            return;
        };
        let tracks = self.tracks();
        let at = |wanted| tracks.iter().position(|track| *track == wanted).unwrap_or(0);
        let (a_row, b_row) = (at(track_a), at(track_b));
        let rows = &tracks[a_row.min(b_row)..=a_row.max(b_row)];
        self.select_within(rows, a.0.min(b.0), a.1.max(b.1), false);
        self.selection.retain(|selected| *selected != id);
        self.selection.push(id);
    }

    pub fn select_all(&mut self) {
        self.select_within(&self.tracks(), 0.0, f64::INFINITY, false);
    }

    /// Selects the clips on `tracks` that touch `from..to` (a rectangle
    /// dragged over the timeline). `add` keeps what was selected before.
    pub fn select_within(&mut self, tracks: &[TrackId], from: f64, to: f64, add: bool) {
        let mut inside = Vec::new();
        for track in tracks {
            let clips: Vec<(ClipId, f64, f64)> = match track {
                TrackId::Main => self.placed().map(|placed| (placed.clip.id, placed.start, placed.end())).collect(),
                TrackId::Lane(id) => {
                    let lanes = self.lanes.iter().filter(|lane| lane.id == *id);
                    lanes.flat_map(|lane| &lane.clips).map(|clip| (clip.id, clip.start, clip.end())).collect()
                }
            };
            inside.extend(clips.iter().filter(|(_, start, end)| *start < to && *end > from).map(|(id, ..)| *id));
        }
        if !add {
            self.selection.clear();
        }
        inside.retain(|id| !self.selection.contains(id));
        self.selection.extend(inside);
    }

    /// The selected clips in timeline order: the main track's, then the
    /// lanes'.
    fn selected_in_order(&self) -> Vec<ClipId> {
        let main = self.clips.iter().map(|clip| clip.id);
        let lanes = self.lanes.iter().flat_map(|lane| lane.clips.iter().map(|clip| clip.id));
        main.chain(lanes).filter(|id| self.is_selected(*id)).collect()
    }

    /// All the selected clips, to paste later with the same distances.
    pub fn copy_selection(&self) -> Option<CopiedClips> {
        let ids = self.selected_in_order();
        let first = |main: bool| {
            let of_kind = ids.iter().filter(|id| self.clip_index(**id).is_some() == main);
            of_kind.filter_map(|id| self.clip_span(*id)).map(|(start, _)| start).reduce(f64::min)
        };
        let start = first(true).or(first(false))?;
        let clips = ids.into_iter().filter_map(|id| self.copy_clip(id)).collect();
        Some(CopiedClips { clips, start })
    }

    /// Pastes copies: main-track clips together after the one under `time`
    /// (or at the end), the others at `time` as far apart as they were.
    /// Selects them.
    pub fn paste_all(&mut self, copied: &CopiedClips, time: f64) -> Vec<ClipId> {
        let under = self.clip_at(time).map(|placed| placed.clip.id);
        self.paste_after(copied, under.or(self.clips.last().map(|clip| clip.id)), time)
    }

    fn paste_after(&mut self, copied: &CopiedClips, mut after: Option<ClipId>, time: f64) -> Vec<ClipId> {
        // Overlays keep their place over main-track clips copied with them.
        let joined = copied.clips.iter().any(|clip| matches!(clip, CopiedClip::Main(_))) && !self.main.locked;
        let beside = after.and_then(|id| self.clip_span(id)).map_or(0.0, |(_, end)| end);
        // All by the same amount, even where the first would start too early.
        let lanes = copied.clips.iter().filter_map(|clip| match clip {
            CopiedClip::Lane(_, clip) => Some(clip.start),
            CopiedClip::Main(_) => None,
        });
        let earliest = lanes.fold(f64::INFINITY, f64::min);
        let shift = (if joined { beside } else { time } - copied.start).max(-earliest);
        let mut pasted = Vec::new();
        for clip in &copied.clips {
            let at = match clip {
                CopiedClip::Main(_) => after.and_then(|id| self.clip_span(id)).map_or(0.0, |(start, _)| start),
                CopiedClip::Lane(_, clip) => clip.start + shift,
            };
            let Some(id) = self.paste(clip, at) else {
                continue;
            };
            if matches!(clip, CopiedClip::Main(_)) {
                after = Some(id);
            }
            pasted.push(id);
        }
        self.selection = pasted.clone();
        pasted
    }

    /// Copies the selected clips right after themselves. Returns the copy
    /// of the last one.
    pub fn duplicate_selected(&mut self) -> Option<ClipId> {
        let copied = self.copy_selection()?;
        let ids = self.selected_in_order();
        let last_main = ids.iter().rev().copied().find(|id| self.clip_index(*id).is_some());
        let end = ids.iter().filter_map(|id| self.clip_span(*id)).map(|(_, end)| end).fold(0.0, f64::max);
        self.paste_after(&copied, last_main, end).last().copied()
    }

    /// Moves the selected lane clips by `delta` seconds together, stopping
    /// where the first of them meets a clip that stays. Returns how far
    /// they went.
    pub fn move_selected(&mut self, delta: f64) -> f64 {
        let (mut back, mut on) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut any = false;
        for lane in self.lanes.iter().filter(|lane| !lane.locked) {
            for clip in lane.clips.iter().filter(|clip| self.is_selected(clip.id)) {
                any = true;
                back = back.max(-clip.start);
                for other in lane.clips.iter().filter(|other| !self.is_selected(other.id)) {
                    if other.start < clip.start {
                        back = back.max(other.end() - clip.start);
                    } else {
                        on = on.min(other.start - clip.end());
                    }
                }
            }
        }
        if !any {
            return 0.0;
        }
        let delta = delta.clamp(back.min(0.0), on.max(0.0));
        let selection = &self.selection;
        for clip in self.lanes.iter_mut().filter(|lane| !lane.locked).flat_map(|lane| &mut lane.clips) {
            if selection.contains(&clip.id) {
                clip.start += delta;
            }
        }
        delta
    }

    /// Where the selected main-track clips land together when `dragged`,
    /// one of them, is dropped with its start at `time`: an index among the
    /// clips that stay.
    pub fn selection_drop_index(&self, dragged: ClipId, time: f64) -> usize {
        let duration = self.clip_span(dragged).map_or(0.0, |(start, end)| end - start);
        let center = time + duration / 2.0;
        let (mut start, mut index) = (0.0, 0);
        for clip in self.clips.iter().filter(|clip| !self.is_selected(clip.id) && clip.id != dragged) {
            if start + clip.duration / 2.0 < center {
                index += 1;
            }
            start += clip.duration;
        }
        index
    }

    /// Drops the whole selection with `dragged`, one of it, starting at
    /// `time`. On the main track the selected clips land side by side
    /// between the others, and selected lane clips go along as far as
    /// `dragged` went; dragging a lane clip moves only the lane clips.
    pub fn drop_selection(&mut self, dragged: ClipId, time: f64) {
        let Some((from, _)) = self.clip_span(dragged).filter(|_| self.is_selected(dragged)) else {
            return;
        };
        if self.clip_index(dragged).is_none() {
            self.move_selected(time - from);
            return;
        }
        if self.main.locked {
            return;
        }
        let index = self.selection_drop_index(dragged, time);
        let selection = &self.selection;
        let (moved, mut stay): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.clips).into_iter().partition(|clip| selection.contains(&clip.id));
        stay.splice(index..index, moved);
        self.clips = stay;
        let to = self.clip_span(dragged).map_or(from, |(start, _)| start);
        self.move_selected(to - from);
    }

    /// Trims a clip so it starts or ends at timeline `time`, which must be
    /// inside it. On the main track, the clips after it close up.
    pub fn trim_to(&mut self, id: ClipId, edge: Edge, time: f64) -> bool {
        let Some((start, end)) = self.clip_span(id).filter(|_| !self.is_locked(id)) else {
            return false;
        };
        if time <= start + 1e-6 || time >= end - 1e-6 {
            return false;
        }
        let delta = time - if edge == Edge::Start { start } else { end };
        if self.clip_index(id).is_some() {
            self.trim(id, edge, delta);
        } else {
            self.trim_lane_clip(id, edge, delta);
        }
        true
    }

    /// `trim_to` for every selected clip under `time`, or for the
    /// main-track clip there when nothing is selected.
    pub fn trim_selected_to(&mut self, edge: Edge, time: f64) -> bool {
        let mut ids = self.selected_in_order();
        if ids.is_empty() {
            ids.extend(self.clip_at(time).map(|placed| placed.clip.id));
        }
        // Lanes first: trimming the main track moves its clips, not `time`.
        ids.into_iter().rev().filter(|id| self.trim_to(*id, edge, time)).count() > 0
    }
}

#[cfg(test)]
mod tests {
    use super::super::tracks::tests::track;
    use super::*;

    fn order(track: &VideoTrack) -> Vec<ClipId> {
        track.placed().map(|placed| placed.clip.id).collect()
    }

    fn start(track: &VideoTrack, id: ClipId) -> f64 {
        track.clip_span(id).unwrap().0
    }

    #[test]
    fn selections_grow_shrink_and_span_tracks() {
        let (mut track, media, [a, b, c]) = track();
        let over = track.add_to_lane(LaneKind::Video, media, 1.0).unwrap();
        let sound = track.add_to_lane(LaneKind::Audio, media, 9.0).unwrap();
        track.select(Some(a));
        track.toggle_selected(over);
        assert_eq!((track.selected(), track.selection().len()), (Some(over), 2));
        track.toggle_selected(over);
        assert_eq!(track.selected(), Some(a));
        track.extend_selection(b);
        assert_eq!(track.selection(), [a, b], "the overlay is on another track");
        track.select(Some(over));
        track.extend_selection(b);
        assert_eq!(track.selection().len(), 3, "both main clips, up to where b ends");
        assert_eq!(track.selected(), Some(b));
        track.select_within(&[TrackId::Main], 5.0, 8.5, false);
        assert_eq!(track.selection(), [b, c]);
        track.select_within(&track.tracks(), 9.5, 10.0, true);
        assert_eq!(track.selection(), [b, c, sound]);
        track.select_all();
        assert_eq!(track.selection().len(), 5);
        assert!(track.delete_selected());
        assert!(track.duration() == 0.0 && track.lanes().is_empty() && track.selected().is_none());
    }

    #[test]
    fn a_deleted_group_spares_locked_tracks() {
        let (mut track, media, clips) = track();
        let sound = track.add_to_lane(LaneKind::Audio, media, 0.0).unwrap();
        track.set_locked(TrackId::Lane(track.lanes()[0].id), true);
        track.select_all();
        assert!(track.delete_selected());
        assert_eq!((order(&track).len(), track.selection()), (0, &[sound][..]));
        let _ = clips;
    }

    #[test]
    fn copies_keep_their_distances() {
        let (mut track, media, [a, b, c]) = track();
        let over = track.add_to_lane(LaneKind::Video, media, 5.0).unwrap();
        track.select(None);
        for id in [b, c, over] {
            track.toggle_selected(id);
        }
        track.toggle_selected(a);
        track.toggle_selected(a);
        let copied = track.copy_selection().unwrap();
        assert_eq!((copied.clips.len(), copied.start), (3, 4.0));
        // After a: the overlay is still a second into the first of them.
        let pasted = track.paste_all(&copied, 1.0);
        assert_eq!(order(&track), [a, pasted[0], pasted[1], b, c]);
        assert_eq!(start(&track, pasted[2]), 5.0);
        assert_eq!(track.selection(), pasted);

        track.select(Some(over));
        let first = track.duplicate_selected().unwrap();
        track.toggle_selected(over);
        track.duplicate_selected().unwrap();
        assert_eq!(start(&track, first), 9.0);
        assert_eq!(track.selection().iter().map(|id| start(&track, *id)).collect::<Vec<_>>(), [13.0, 17.0]);

        track.select(Some(a));
        track.toggle_selected(b);
        let last = track.duplicate_selected().unwrap();
        let ids = order(&track);
        assert_eq!(ids.iter().position(|id| *id == last), ids.iter().position(|id| *id == b).map(|i| i + 2));
    }

    #[test]
    fn overlays_that_start_first_keep_their_place_too() {
        let (mut track, media, [_, b, _]) = track();
        let over = track.add_to_lane(LaneKind::Video, media, 2.0).unwrap();
        track.select(Some(b));
        track.toggle_selected(over);
        let copied = track.copy_selection().unwrap();
        // The overlay goes on starting two seconds before the clip.
        let pasted = track.paste_all(&copied, 9.0);
        assert_eq!([start(&track, pasted[0]), start(&track, pasted[1])], [12.0, 10.0]);
        // On an empty track there is no room for that: it starts at 0.
        let mut empty = VideoTrack::default();
        empty.add_media("a.mp4".into(), super::super::tracks::tests::info(4.0, 1280, 720));
        let pasted = empty.paste_all(&copied, 0.0);
        assert_eq!([start(&empty, pasted[0]), start(&empty, pasted[1])], [0.0, 0.0]);
    }

    #[test]
    fn a_group_moves_as_one() {
        let (mut track, media, [a, b, c]) = track();
        let near = track.add_to_lane(LaneKind::Audio, media, 1.0).unwrap();
        let far = track.add_to_lane(LaneKind::Audio, media, 10.0).unwrap();
        let wall = track.add_to_lane(LaneKind::Audio, media, 20.0).unwrap();
        track.select(Some(near));
        track.toggle_selected(far);
        assert_eq!(track.move_selected(-5.0), -1.0, "up to the start");
        assert_eq!(track.move_selected(50.0), 7.0, "up to the clip that stays");
        assert_eq!([near, far, wall].map(|id| start(&track, id)), [7.0, 16.0, 20.0]);
        track.drop_selection(far, 15.0);
        assert_eq!(start(&track, near), 6.0);

        // Two main clips dropped after the third, sound going along.
        track.select(Some(a));
        track.toggle_selected(b);
        track.toggle_selected(near);
        track.drop_selection(a, 9.0);
        assert_eq!(order(&track), [c, a, b]);
        assert_eq!(start(&track, near), 10.0, "4 s like the dragged clip, and just reaching the next one");
    }

    #[test]
    fn edges_go_to_the_playhead() {
        let (mut track, media, [a, b, _]) = track();
        let over = track.add_to_lane(LaneKind::Video, media, 4.0).unwrap();
        assert!(track.trim_to(over, Edge::Start, 5.0));
        let clip = track.lane_clip(over).unwrap().1;
        assert_eq!((clip.start, clip.source_start, clip.duration), (5.0, 1.0, 3.0));
        track.select(None);
        assert!(track.trim_selected_to(Edge::Start, 1.0));
        assert_eq!((track.clip_span(a), start(&track, b)), (Some((0.0, 3.0)), 3.0));
        track.select_all();
        assert!(track.trim_selected_to(Edge::End, 6.0));
        assert_eq!((track.clip_span(b), track.clip_span(over)), (Some((3.0, 6.0)), Some((5.0, 6.0))));
        assert!(!track.trim_to(b, Edge::End, 50.0));
    }
}
