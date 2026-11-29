//! The open project: media, the video and caption tracks, and playback.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, RenderImage, SharedString};

use crate::audio::AudioPlayer;
use crate::captions::{CaptionId, CaptionStyle, CaptionTrack, Edge, SelectMode};
use crate::export::{ExportEvent, ExportJob};
use crate::frames::to_render_image;
use crate::video_track::{ClipId, MediaId, Transition, TransitionKind, VideoTrack, DEFAULT_TRANSITION};

/// Which captions-like track an item belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextTrack {
    Captions,
    Texts,
}

/// Ready-made text styles in the Text tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextPreset {
    Plain,
    Title,
    Label,
}

impl TextPreset {
    pub(crate) const ALL: [Self; 3] = [Self::Plain, Self::Title, Self::Label];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Plain => "Default text",
            Self::Title => "Title",
            Self::Label => "Label",
        }
    }

    fn style(self) -> (CaptionStyle, &'static str, (f32, f32)) {
        let base = CaptionStyle {
            background: false,
            ..CaptionStyle::default()
        };
        match self {
            Self::Plain => (base, "Text", (0.5, 0.5)),
            Self::Title => (
                CaptionStyle {
                    font_size: 64.0,
                    bold: true,
                    ..base
                },
                "Title",
                (0.5, 0.3),
            ),
            Self::Label => (
                CaptionStyle {
                    font_size: 26.0,
                    color: 0xFFD60A,
                    background: true,
                    ..base
                },
                "Label",
                (0.2, 0.15),
            ),
        }
    }
}

pub(crate) struct Project {
    pub captions: CaptionTrack,
    /// Free-standing text items (titles, labels), placed anywhere.
    pub texts: CaptionTrack,
    pub video: VideoTrack,
    /// The cut whose transition is selected, by the clip before it.
    pub selected_transition: Option<ClipId>,
    /// Seconds.
    pub playhead: f64,
    pub thumbnails: HashMap<MediaId, Arc<RenderImage>>,
    pub status: Option<SharedString>,
    /// Bumped on every play and pause, so a stale playback loop stops.
    playback: u64,
    playing: bool,
    audio: AudioPlayer,
    export: Option<ExportProgress>,
}

pub(crate) struct ExportProgress {
    pub fraction: f32,
    cancel: Arc<AtomicBool>,
}

impl Project {
    pub(crate) fn new() -> Self {
        Self {
            captions: CaptionTrack::demo(),
            texts: CaptionTrack::default(),
            video: VideoTrack::default(),
            selected_transition: None,
            playhead: 0.0,
            thumbnails: HashMap::new(),
            status: None,
            playback: 0,
            playing: false,
            audio: AudioPlayer::new(),
            export: None,
        }
    }

    pub(crate) fn duration(&self) -> f64 {
        self.video
            .duration()
            .max(self.captions.duration())
            .max(self.texts.duration())
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }

    pub(crate) fn seek(&mut self, time: f64, cx: &mut Context<Self>) {
        self.playhead = time.clamp(0.0, self.duration());
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            self.pause(cx);
        } else {
            self.play(cx);
        }
    }

    pub(crate) fn pause(&mut self, cx: &mut Context<Self>) {
        self.playing = false;
        self.playback += 1;
        self.audio.stop();
        cx.notify();
    }

    pub(crate) fn play(&mut self, cx: &mut Context<Self>) {
        let duration = self.duration();
        if duration <= 0.0 {
            return;
        }
        if self.playhead >= duration - 0.01 {
            self.playhead = 0.0;
        }
        self.playing = true;
        self.playback += 1;
        let generation = self.playback;
        let origin = self.playhead;
        self.audio.play(self.video.audio_plan(origin));
        let started = Instant::now();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = this.update(cx, |project, cx| {
                    if project.playback != generation {
                        return false;
                    }
                    let time = origin + started.elapsed().as_secs_f64();
                    if time >= project.duration() {
                        project.playhead = project.duration();
                        project.pause(cx);
                        return false;
                    }
                    project.playhead = time;
                    cx.notify();
                    true
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn track(&self, track: TextTrack) -> &CaptionTrack {
        match track {
            TextTrack::Captions => &self.captions,
            TextTrack::Texts => &self.texts,
        }
    }

    pub(crate) fn track_mut(&mut self, track: TextTrack) -> &mut CaptionTrack {
        match track {
            TextTrack::Captions => &mut self.captions,
            TextTrack::Texts => &mut self.texts,
        }
    }

    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.captions.clear_selection();
        self.texts.clear_selection();
        self.video.select(None);
        self.selected_transition = None;
        cx.notify();
    }

    /// Selects in the caption list: also moves the playhead to it.
    pub(crate) fn select_caption(&mut self, id: CaptionId, mode: SelectMode, cx: &mut Context<Self>) {
        if let Some(start) = self.select_item(TextTrack::Captions, id, mode, cx) {
            self.seek(start, cx);
        }
    }

    /// Selects a caption or text item, keeping a multiple selection when the
    /// clicked item is already in it (so it can be dragged together).
    pub(crate) fn select_item(
        &mut self,
        track: TextTrack,
        id: CaptionId,
        mode: SelectMode,
        cx: &mut Context<Self>,
    ) -> Option<f64> {
        let other = match track {
            TextTrack::Captions => TextTrack::Texts,
            TextTrack::Texts => TextTrack::Captions,
        };
        self.track_mut(other).clear_selection();
        self.video.select(None);
        self.selected_transition = None;
        let keep = mode == SelectMode::Replace && self.track(track).is_selected(id);
        let start = if keep {
            self.track(track).get(id).map(|item| item.start)
        } else {
            self.track_mut(track).select(id, mode)
        };
        cx.notify();
        start
    }

    pub(crate) fn select_clip(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        self.clear_selection(cx);
        self.video.select(Some(clip));
        cx.notify();
    }

    /// Selects the cut after `clip`, adding a dissolve if it has none yet.
    pub(crate) fn select_transition(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        self.clear_selection(cx);
        if self.video.transition_after(clip).is_none() {
            self.video.set_transition(
                clip,
                Some(Transition {
                    kind: TransitionKind::Dissolve,
                    duration: DEFAULT_TRANSITION,
                }),
            );
        }
        self.selected_transition = Some(clip);
        cx.notify();
    }

    pub(crate) fn set_transition(&mut self, transition: Option<Transition>, cx: &mut Context<Self>) {
        if let Some(clip) = self.selected_transition {
            self.video.set_transition(clip, transition);
            if transition.is_none() {
                self.selected_transition = None;
            }
        }
        cx.notify();
    }

    pub(crate) fn add_text(&mut self, preset: TextPreset, cx: &mut Context<Self>) {
        let (style, text, anchor) = preset.style();
        self.clear_selection(cx);
        let start = self.playhead;
        self.texts.add_text(start, 3.0, text.to_string(), style, anchor);
        cx.notify();
    }

    /// Applies a style change to the selected captions or text items.
    pub(crate) fn apply_style(&mut self, change: crate::captions::StyleChange, cx: &mut Context<Self>) {
        self.captions.apply_style(change);
        self.texts.apply_style(change);
        cx.notify();
    }

    pub(crate) fn move_items(&mut self, track: TextTrack, delta: f64, cx: &mut Context<Self>) {
        self.track_mut(track).move_selected(delta);
        cx.notify();
    }

    pub(crate) fn trim_item(&mut self, track: TextTrack, id: CaptionId, edge: Edge, delta: f64, cx: &mut Context<Self>) {
        self.track_mut(track).trim(id, edge, delta);
        cx.notify();
    }

    pub(crate) fn trim_clip(&mut self, clip: ClipId, edge: Edge, delta: f64, cx: &mut Context<Self>) {
        self.video.trim(clip, edge, delta);
        self.playhead = self.playhead.min(self.duration());
        cx.notify();
    }

    pub(crate) fn move_clip(&mut self, clip: ClipId, index: usize, cx: &mut Context<Self>) {
        self.video.move_clip(clip, index);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn split_at_playhead(&mut self, cx: &mut Context<Self>) {
        if self.video.split_at(self.playhead).is_some() {
            self.captions.clear_selection();
        }
        cx.notify();
    }

    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let deleted_clip = self.video.delete_selected();
        self.captions.delete_selected();
        self.texts.delete_selected();
        if let Some(clip) = self.selected_transition.take() {
            self.video.set_transition(clip, None);
        }
        if deleted_clip {
            self.playhead = self.playhead.min(self.duration());
            if self.playing {
                self.play(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn add_to_timeline(&mut self, media: MediaId, cx: &mut Context<Self>) {
        self.video.append(media);
        cx.notify();
    }

    /// Reads each file in the background, then adds it to the media
    /// library and the end of the video track.
    pub(crate) fn import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.status = Some(format!("Importing {} file(s)…", paths.len()).into());
        cx.notify();
        let probing = cx.background_spawn(async move {
            paths
                .into_iter()
                .map(|path| {
                    let info = media::probe(&path);
                    (path, info)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = probing.await;
            let _ = this.update(cx, |project, cx| {
                let mut imported = 0;
                let mut failed = Vec::new();
                for (path, info) in results {
                    match info {
                        Ok(info) => {
                            let has_video = info.video.is_some();
                            let duration = info.duration;
                            let id = project.video.add_media(path.clone(), info);
                            project.video.append(id);
                            if has_video {
                                project.load_thumbnail(id, path, duration, cx);
                            }
                            imported += 1;
                        }
                        Err(error) => failed.push(format!(
                            "{}: {error}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        )),
                    }
                }
                project.status = Some(if failed.is_empty() {
                    format!("Imported {imported} file(s)").into()
                } else {
                    format!("Imported {imported}; could not open {}", failed.join(", ")).into()
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn load_thumbnail(&mut self, id: MediaId, path: PathBuf, duration: f64, cx: &mut Context<Self>) {
        let decoding = cx.background_spawn(async move {
            let mut decoder = media::VideoDecoder::open(&path, 320, 180).ok()?;
            decoder.frame_at((duration / 3.0).min(1.0)).ok().flatten()
        });
        cx.spawn(async move |this, cx| {
            if let Some(frame) = decoding.await {
                let _ = this.update(cx, |project, cx| {
                    project.thumbnails.insert(id, to_render_image(frame));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn export_progress(&self) -> Option<f32> {
        self.export.as_ref().map(|export| export.fraction)
    }

    pub(crate) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(export) = &self.export {
            export.cancel.store(true, Ordering::SeqCst);
        }
        cx.notify();
    }

    /// Asks where to save, then renders the timeline to an MP4 in the background.
    pub(crate) fn export(&mut self, cx: &mut Context<Self>) {
        if self.export.is_some() {
            return;
        }
        if self.duration() <= 0.0 {
            self.status = Some("Nothing to export: the timeline is empty".into());
            cx.notify();
            return;
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let directory = ["Movies", "Videos"]
            .iter()
            .map(|name| home.join(name))
            .find(|dir| dir.is_dir())
            .unwrap_or(home);
        let chosen = cx.prompt_for_new_path(&directory, Some("OpenCut export.mp4"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = chosen.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("mp4");
            }
            let _ = this.update(cx, |project, cx| project.start_export(path, cx));
        })
        .detach();
    }

    fn start_export(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.playing {
            self.pause(cx);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let job = ExportJob {
            video: self.video.clone(),
            captions: self.captions.clone(),
            texts: self.texts.clone(),
            duration: self.duration(),
        };
        let events = crate::export::spawn(job, path.clone(), cancel.clone());
        self.export = Some(ExportProgress {
            fraction: 0.0,
            cancel,
        });
        self.status = Some("Exporting…".into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                let finished = !matches!(event, ExportEvent::Progress(_));
                let _ = this.update(cx, |project, cx| {
                    match event {
                        ExportEvent::Progress(fraction) => {
                            if let Some(export) = &mut project.export {
                                export.fraction = fraction;
                            }
                        }
                        ExportEvent::Done { encoder } => {
                            project.export = None;
                            project.status = Some(
                                format!("Exported {} ({encoder})", path.display()).into(),
                            );
                        }
                        ExportEvent::Failed(error) => {
                            project.export = None;
                            project.status = Some(error.into());
                        }
                    }
                    cx.notify();
                });
                if finished {
                    break;
                }
            }
        })
        .detach();
    }
}
