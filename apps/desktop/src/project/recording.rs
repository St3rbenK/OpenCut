//! Voice-overs: a countdown, then the microphone records while the
//! timeline plays, and the take lands on a sound track where it began.

use super::*;
use crate::audio::recorder::{Recorder, input_devices};

/// What to show about the voice-over under way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VoiceOver {
    /// Seconds left before it starts.
    Countdown(u32),
    /// Waiting for the microphone.
    Opening,
    Recording {
        seconds: f64,
        /// 0 to 1.
        level: f32,
    },
    Saving,
}

enum Stage {
    Countdown(u32),
    Opening,
    /// `lead` seconds were recorded before the timeline began to play.
    Running { recorder: Recorder, lead: f64, level: f32 },
    Saving,
}

pub(super) struct Recording {
    /// Tells this one from an earlier one, called off.
    take: u64,
    stage: Stage,
    /// Timeline seconds where it started.
    start: f64,
}

const COUNTDOWN: u32 = 3;

impl Project {
    pub(crate) fn voice_over(&self) -> Option<VoiceOver> {
        Some(match &self.recording.as_ref()?.stage {
            Stage::Countdown(left) => VoiceOver::Countdown(*left),
            Stage::Opening => VoiceOver::Opening,
            Stage::Running { recorder, lead, level } => {
                VoiceOver::Recording { seconds: (recorder.seconds() - lead).max(0.0), level: *level }
            }
            Stage::Saving => VoiceOver::Saving,
        })
    }

    /// Asks the system which microphones there are, for `microphones`.
    pub(crate) fn find_microphones(&mut self, cx: &mut Context<Self>) {
        let asking = cx.background_spawn(async { input_devices() });
        cx.spawn(async move |this, cx| {
            let found = asking.await;
            let _ = this.update(cx, |project, cx| {
                project.microphones = found;
                cx.notify();
            });
        })
        .detach();
    }

    /// Counts down, then records from the playhead on until
    /// `stop_recording`.
    pub(crate) fn start_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            return;
        }
        self.pause(cx);
        let take = self.playback;
        self.recording = Some(Recording { take, stage: Stage::Countdown(COUNTDOWN), start: self.playhead });
        cx.notify();
        let microphone = self.microphone.clone();
        cx.spawn(async move |this, cx| {
            for left in (0..COUNTDOWN).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let next = if left == 0 { Stage::Opening } else { Stage::Countdown(left) };
                if !this.update(cx, |project, cx| project.set_stage(take, next, cx)).unwrap_or(false) {
                    return;
                }
            }
            let opened = cx.background_spawn(async move { Recorder::start(microphone.as_deref()) }).await;
            let running = this.update(cx, |project, cx| project.begin_take(take, opened, cx));
            if !matches!(running, Ok(true)) {
                return;
            }
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                if !matches!(this.update(cx, |project, cx| project.follow_take(take, cx)), Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// False when that take was called off meanwhile.
    fn set_stage(&mut self, take: u64, stage: Stage, cx: &mut Context<Self>) -> bool {
        let Some(recording) = self.recording.as_mut().filter(|recording| recording.take == take) else {
            return false;
        };
        recording.stage = stage;
        cx.notify();
        true
    }

    fn begin_take(&mut self, take: u64, opened: Result<Recorder, String>, cx: &mut Context<Self>) -> bool {
        match opened {
            Ok(recorder) => {
                if self.recording.as_ref().is_none_or(|recording| recording.take != take) {
                    discard(recorder, cx);
                    return false;
                }
                let lead = recorder.seconds();
                self.set_stage(take, Stage::Running { recorder, lead, level: 0.0 }, cx);
                self.rate = 1.0;
                self.start_playback(cx);
                true
            }
            Err(error) => {
                if self.recording.take_if(|recording| recording.take == take).is_some() {
                    self.say(error, cx);
                }
                false
            }
        }
    }

    fn follow_take(&mut self, take: u64, cx: &mut Context<Self>) -> bool {
        let Some(recording) = self.recording.as_mut().filter(|recording| recording.take == take) else {
            return false;
        };
        let Stage::Running { recorder, level, .. } = &mut recording.stage else {
            return false;
        };
        // Up at once, down slowly, to be readable.
        *level = recorder.level().max(*level * 0.8);
        if recorder.ended() {
            // Unplugged, or the disk is full: keep what there is.
            self.stop_recording(cx);
            return false;
        }
        cx.notify();
        true
    }

    /// Ends the voice-over and puts it on a sound track where it started.
    /// Before it has begun, this calls it off.
    pub(crate) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        if matches!(recording.stage, Stage::Saving) {
            return;
        }
        let start = recording.start;
        let stage = std::mem::replace(&mut recording.stage, Stage::Saving);
        self.pause(cx);
        let Stage::Running { recorder, lead, .. } = stage else {
            // Called off during the countdown.
            self.recording = None;
            return;
        };
        let saving = cx.background_spawn(async move {
            let path = recorder.stop()?;
            let info = media::probe(&path).map_err(|error| format!("Could not read the recording: {error}"))?;
            Ok::<_, String>((path, info))
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            let _ = this.update(cx, |project, cx| {
                if project.generation != generation {
                    return;
                }
                project.recording = None;
                match saved {
                    Ok((path, info)) => {
                        project.checkpoint();
                        project.clear_selection(cx);
                        let media = project.place_take(path.clone(), info, start, lead);
                        project.load_previews(media, path, cx);
                        project.edited(cx);
                        project.say("Voice-over added", cx);
                    }
                    Err(error) => {
                        project.edited(cx);
                        project.say(error, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn place_take(&mut self, path: PathBuf, info: media::MediaInfo, start: f64, lead: f64) -> MediaId {
        let media = self.video.add_media(path, info);
        if let Some(clip) = self.video.add_to_lane(LaneKind::Audio, media, start) {
            self.video.trim_lane_clip(clip, Edge::Start, lead);
            self.video.move_lane_clip(clip, start);
        }
        media
    }

    /// Ends the voice-over and throws it away.
    pub(crate) fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(recording) = self.recording.take_if(|recording| !matches!(recording.stage, Stage::Saving)) {
            self.pause(cx);
            if let Stage::Running { recorder, .. } = recording.stage {
                discard(recorder, cx);
            }
            self.edited(cx);
        }
    }

    /// Another project is taking over: a take can't be repeated, so its
    /// file stays in the recordings folder.
    pub(super) fn abandon_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(Recording { stage: Stage::Running { recorder, .. }, .. }) = self.recording.take() {
            cx.background_spawn(async move { drop(recorder.stop()) }).detach();
        }
    }
}

/// Off the UI thread: it waits for the microphone to close.
fn discard(recorder: Recorder, cx: &mut Context<Project>) {
    cx.background_spawn(async move { drop(recorder) }).detach();
}

#[cfg(test)]
mod tests {
    use super::super::tests::{info, with_clip};

    #[test]
    fn a_take_starts_where_the_timeline_did() {
        let mut project = with_clip("a.mp4");
        let voice = media::MediaInfo { video: None, duration: 5.0, ..info() };
        project.place_take("voice.wav".into(), voice, 12.0, 0.25);
        let clip = &project.video.lanes()[0].clips[0];
        assert_eq!((clip.start, clip.source_start, clip.duration), (12.0, 0.25, 4.75));
    }
}
