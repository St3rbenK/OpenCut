//! How clips sound: volume, voice tools, even loudness, and the beats of
//! the music. See `motion` for `new_step`.

use super::*;
use editor::sound::Sound;

/// The rhythm of one media file.
pub(super) struct Beats {
    /// Shown on the timeline.
    shown: bool,
    /// `None` while listening for them.
    times: Option<Vec<f64>>,
    pub(super) cancel: Arc<AtomicBool>,
}

impl Project {
    /// The volume of a clip at the playhead, keyframes included.
    pub(crate) fn volume_now(&self, clip: ClipId) -> f32 {
        self.video.volume_at(clip, self.time_in(clip)).unwrap_or(1.0)
    }

    /// Sets the volume at the playhead, 0 to `MAX_VOLUME`; with volume
    /// keyframes it sets one there. (`set_volume` removes them.)
    pub(crate) fn set_volume_now(&mut self, clip: ClipId, volume: f32, new_step: bool, cx: &mut Context<Self>) {
        if self.is_blocked(clip, cx) {
            return;
        }
        if new_step {
            self.checkpoint();
        }
        for id in self.with_selection(clip) {
            self.video.set_volume_at(id, volume, self.time_in(id));
        }
        self.replay_soon(cx);
    }

    pub(crate) fn sound(&self, clip: ClipId) -> Option<Sound> {
        self.video.sound(clip)
    }

    /// Pan, noise reduction, equalizer and voice of a clip and those
    /// selected with it. For `normalize` use `set_normalized`.
    pub(crate) fn edit_sound(
        &mut self,
        clip: ClipId,
        new_step: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Sound),
    ) {
        if self.is_blocked(clip, cx) {
            return;
        }
        if new_step {
            self.checkpoint();
        }
        for id in self.with_selection(clip) {
            if let Some(mut sound) = self.video.sound(id) {
                change(&mut sound);
                self.video.set_sound(id, sound);
            }
        }
        self.replay_soon(cx);
    }

    /// Makes clips about equally loud: measures the clip and those selected
    /// with it in the background, then sets them in one undo step.
    pub(crate) fn set_normalized(&mut self, clip: ClipId, on: bool, cx: &mut Context<Self>) {
        if !on {
            return self.edit_sound(clip, true, cx, |sound| sound.normalize = false);
        }
        if self.is_blocked(clip, cx) {
            return;
        }
        let clips: Vec<_> = self.with_selection(clip).into_iter().filter(|id| !self.measuring.contains(id)).collect();
        let stretches: Vec<_> = clips.iter().filter_map(|id| Some((*id, self.heard_stretch(*id)?))).collect();
        if stretches.is_empty() {
            return self.say("This clip has no sound to measure", cx);
        }
        self.measuring.extend(stretches.iter().map(|(id, _)| *id));
        cx.notify();
        let measuring = cx.background_spawn(async move {
            let measure = |(id, (path, start, seconds)): (ClipId, (PathBuf, f64, f64))| {
                (id, editor::loudness::normalize_gain(&path, start, seconds))
            };
            stretches.into_iter().map(measure).collect::<Vec<_>>()
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let measured = measuring.await;
            let _ = this.update(cx, |project, cx| {
                if project.generation != generation {
                    return;
                }
                project.measuring.retain(|id| measured.iter().all(|(done, _)| done != id));
                project.edit(cx, |project| {
                    for (id, gain) in measured {
                        match (gain, project.video.sound(id)) {
                            (Ok(gain), Some(sound)) => project.video.set_sound(
                                id,
                                Sound { normalize: true, normalize_gain: gain, ..sound },
                            ),
                            (Err(error), _) => project.status = Some(error.into()),
                            _ => {}
                        }
                    }
                });
            });
        })
        .detach();
    }

    /// Whether its loudness is still being measured.
    pub(crate) fn is_measuring(&self, clip: ClipId) -> bool {
        self.measuring.contains(&clip)
    }

    /// The part of its file a clip plays: path, start and length in seconds.
    fn heard_stretch(&self, clip: ClipId) -> Option<(PathBuf, f64, f64)> {
        let asset = self.video.asset(self.clip_media(clip)?).filter(|asset| asset.info.has_audio)?;
        let (_, source_start, duration, speed) = self.clip_source(clip)?;
        Some((asset.path.clone(), source_start, duration * speed))
    }

    /// Of any clip: where it starts on the timeline, where in its media,
    /// how long it is on the timeline, and its speed.
    fn clip_source(&self, clip: ClipId) -> Option<(f64, f64, f64, f64)> {
        if let Some((_, clip)) = self.video.lane_clip(clip) {
            return Some((clip.start, clip.source_start, clip.duration, clip.speed));
        }
        let placed = self.video.placed().find(|placed| placed.clip.id == clip)?;
        Some((placed.start, placed.clip.source_start, placed.clip.duration, placed.clip.speed))
    }

    // --- Beats ----------------------------------------------------------

    /// Shows or hides the beats of a clip's music, finding them first in
    /// the background if need be.
    pub(crate) fn toggle_beats(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        let Some(media) = self.clip_media(clip) else {
            return;
        };
        cx.notify();
        if let Some(beats) = self.beats.get_mut(&media) {
            beats.shown = !beats.shown;
            return;
        }
        let Some((path, ..)) = self.heard_stretch(clip) else {
            return self.say("This clip has no sound to find beats in", cx);
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.beats.insert(media, Beats { shown: true, times: None, cancel: cancel.clone() });
        self.say("Listening for the beat…", cx);
        let finding = cx.background_spawn({
            let path = path.clone();
            async move { editor::beats::detect(&path, &cancel) }
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let found = finding.await;
            let _ = this.update(cx, |project, cx| {
                if !project.is_current(generation, media, &path) {
                    return;
                }
                match found {
                    Ok(times) if times.is_empty() => {
                        project.beats.remove(&media);
                        project.say("No steady beat found in this sound", cx);
                    }
                    Ok(times) => {
                        project.say(format!("Found {} beats: clips snap to them", times.len()), cx);
                        if let Some(beats) = project.beats.get_mut(&media) {
                            beats.times = Some(times);
                        }
                    }
                    Err(error) => {
                        project.beats.remove(&media);
                        project.say(error, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// M: the beats of the selected clip, or of the music at the playhead.
    pub(crate) fn toggle_beats_here(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead;
        let sounds = self.video.lanes().iter().filter(|lane| lane.kind == LaneKind::Audio);
        let mut music = sounds.flat_map(|lane| &lane.clips).filter(|clip| clip.start <= at && at < clip.end());
        let main = || self.video.clip_at(at).map(|placed| placed.clip.id);
        let clip = self.video.selected().or_else(|| music.next().map(|clip| clip.id)).or_else(main);
        match clip {
            Some(clip) => self.toggle_beats(clip, cx),
            None => self.say("Select a clip with music to mark its beats", cx),
        }
    }

    pub(super) fn stop_finding_beats(&mut self) {
        for beats in self.beats.drain().map(|(_, beats)| beats) {
            beats.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Whether a clip's beats are on: `Some(false)` while finding them.
    pub(crate) fn beats_shown(&self, clip: ClipId) -> Option<bool> {
        let beats = self.beats.get(&self.clip_media(clip)?).filter(|beats| beats.shown)?;
        Some(beats.times.is_some())
    }

    /// The beats a clip shows, in timeline seconds from its start (last to
    /// first when it plays backwards).
    pub(crate) fn clip_beats(&self, clip: ClipId) -> Vec<f64> {
        let times = self.clip_media(clip).and_then(|media| self.beats.get(&media)).filter(|beats| beats.shown);
        let (Some(times), Some(source)) = (times.and_then(|beats| beats.times.as_ref()), self.clip_source(clip)) else {
            return Vec::new();
        };
        let (_, source_start, duration, speed) = source;
        let backwards = self.video.is_reversed(clip);
        let into = times.iter().map(|beat| {
            let at = (beat - source_start) / speed;
            if backwards { duration - at } else { at }
        });
        into.filter(|at| (0.0..duration).contains(at)).collect()
    }

    /// All the beats shown, in timeline seconds: places to snap to.
    pub(crate) fn beat_times(&self) -> Vec<f64> {
        if self.beats.is_empty() {
            return Vec::new();
        }
        let main = self.video.placed().map(|placed| (placed.clip.id, placed.start));
        let lanes = self.video.lanes().iter().flat_map(|lane| lane.clips.iter().map(|clip| (clip.id, clip.start)));
        let mut times: Vec<f64> = main
            .chain(lanes)
            .flat_map(|(clip, start)| self.clip_beats(clip).into_iter().map(move |at| start + at))
            .collect();
        times.sort_by(f64::total_cmp);
        times
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::with_clip;
    use super::*;

    #[test]
    fn beats_follow_the_clips_cut_from_the_music() {
        let mut project = with_clip("song.mp3");
        let media = project.video.media()[0].id;
        let main = project.video.selected().unwrap();
        // 10 s cut off the start: the beat at 5 is gone, the one at 12 is
        // two seconds in.
        project.video.trim(main, Edge::Start, 10.0);
        let beats = Beats { shown: true, times: Some(vec![5.0, 12.0, 14.0]), cancel: Default::default() };
        project.beats.insert(media, beats);
        assert_eq!(project.clip_beats(main), [2.0, 4.0]);
        project.video.set_speed(main, 2.0);
        assert_eq!(project.clip_beats(main), [1.0, 2.0]);
        project.video.add_to_lane(LaneKind::Audio, media, 0.0);
        assert_eq!(project.beat_times(), [1.0, 2.0, 5.0, 12.0, 14.0]);
        assert_eq!(project.beats_shown(main), Some(true));
        project.beats.get_mut(&media).unwrap().shown = false;
        assert!(project.beat_times().is_empty());
        assert_eq!(project.beats_shown(main), None);
    }
}
