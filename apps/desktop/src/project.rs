//! The open project: media, the video and caption tracks, and playback.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, RenderImage, SharedString};

use crate::audio::AudioPlayer;
use crate::captions::{CaptionId, CaptionTrack, SelectMode};
use crate::export::{ExportEvent, ExportJob};
use crate::frames::to_render_image;
use crate::video_track::{MediaId, VideoTrack};

pub(crate) struct Project {
    pub captions: CaptionTrack,
    pub video: VideoTrack,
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
            video: VideoTrack::default(),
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
        self.video.duration().max(self.captions.duration())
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

    pub(crate) fn select_caption(&mut self, id: CaptionId, mode: SelectMode, cx: &mut Context<Self>) {
        self.video.select(None);
        if let Some(start) = self.captions.select(id, mode) {
            self.seek(start, cx);
        }
        cx.notify();
    }

    pub(crate) fn select_clip(&mut self, clip: u64, cx: &mut Context<Self>) {
        self.captions.clear_selection();
        self.video.select(Some(clip));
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
