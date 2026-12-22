//! One open edit for the Android app: the tracks, undo, preview rendering,
//! playback mixing, export and auto captions. The app sends JSON commands
//! and reads back the whole timeline as JSON, so the Kotlin side stays a
//! thin, CapCut-style view over the same engine the desktop app uses.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use editor::autocaption::{self, Language, Quality};
use editor::caption_render::CaptionPainter;
use editor::captions::{CaptionPosition, CaptionStyle, CaptionTrack, Edge, SelectMode, StyleChange, srt};
use editor::export::{self, ExportOptions, ExportQuality, Resolution};
use editor::history::{EditState, History};
use editor::mixer::TrackAudio;
use editor::project_file;
use editor::render::Decoders;
use editor::video_track::{
    Aspect, CaptionSource, ClipId, FitMode, LaneKind, MediaId, Transition, TransitionKind,
    VideoTrack,
};
use serde_json::{Value, json};

/// What the Kotlin side calls each transition.
fn transition_name(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Dissolve => "dissolve",
        TransitionKind::FadeBlack => "fade",
        TransitionKind::FadeWhite => "fade_white",
        TransitionKind::WipeLeft => "wipe",
        TransitionKind::WipeRight => "wipe_right",
        TransitionKind::SlideLeft => "slide",
        TransitionKind::SlideRight => "slide_right",
        TransitionKind::SlideUp => "slide_up",
        TransitionKind::SlideDown => "slide_down",
        TransitionKind::Zoom => "zoom",
        TransitionKind::Circle => "circle",
    }
}

/// A background job (export, captions, model download) and how it ended.
struct Job {
    progress: f32,
    cancel: Arc<AtomicBool>,
    done: Option<Result<String, String>>,
}

pub struct Session {
    video: VideoTrack,
    captions: CaptionTrack,
    texts: CaptionTrack,
    history: History,
    preview: Option<Decoders>,
    painter: CaptionPainter,
    audio: Option<TrackAudio>,
    file: Option<PathBuf>,
    saved: EditState,
    export: Option<(Job, flume::Receiver<export::ExportEvent>)>,
    captioning: Option<(Job, flume::Receiver<autocaption::Event>, f64, f64, CaptionSource)>,
}

fn empty() -> EditState {
    EditState {
        captions: CaptionTrack::default(),
        texts: CaptionTrack::default(),
        video: VideoTrack::default(),
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            video: VideoTrack::default(),
            captions: CaptionTrack::default(),
            texts: CaptionTrack::default(),
            history: History::default(),
            preview: None,
            painter: CaptionPainter::new(),
            audio: None,
            file: None,
            saved: empty(),
            export: None,
            captioning: None,
        }
    }

    fn snapshot(&self) -> EditState {
        EditState {
            captions: self.captions.clone(),
            texts: self.texts.clone(),
            video: self.video.clone(),
        }
    }

    fn checkpoint(&mut self) {
        let before = self.snapshot();
        self.history.record(before);
    }

    fn restore(&mut self, state: EditState) {
        self.captions = state.captions;
        self.texts = state.texts;
        self.video = state.video;
    }

    fn clear_selection(&mut self) {
        self.video.select(None);
        self.captions.clear_selection();
        self.texts.clear_selection();
    }

    /// Runs one command and returns the new state, or an error message.
    pub fn command(&mut self, json: &str) -> Result<Value, String> {
        let command: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let op = command["op"].as_str().unwrap_or_default();
        let f = |name: &str| command[name].as_f64().unwrap_or(0.0);
        let id = || command["id"].as_u64().unwrap_or(0) as ClipId;
        let text = |name: &str| command[name].as_str().unwrap_or_default().to_string();
        match op {
            "state" => {}
            "import" => {
                let path = PathBuf::from(text("path"));
                let info = media::probe(&path).map_err(|e| format!("Could not open the file: {e}"))?;
                self.checkpoint();
                let has_video = info.video.is_some();
                let media = self.video.add_media(path, info);
                match (text("target").as_str(), has_video) {
                    ("overlay", true) => {
                        self.video.add_to_lane(LaneKind::Video, media, f("at"));
                    }
                    ("audio", _) | (_, false) => {
                        self.video.add_to_lane(LaneKind::Audio, media, f("at"));
                    }
                    _ => {
                        self.video.append(media);
                    }
                }
            }
            "add_media" => {
                let media = command["media"].as_u64().unwrap_or(0) as MediaId;
                self.checkpoint();
                match text("target").as_str() {
                    "overlay" => drop(self.video.add_to_lane(LaneKind::Video, media, f("at"))),
                    "audio" => drop(self.video.add_to_lane(LaneKind::Audio, media, f("at"))),
                    _ => drop(self.video.append(media)),
                }
            }
            "select" => {
                self.clear_selection();
                match text("kind").as_str() {
                    "clip" => self.video.select(Some(id())),
                    "caption" => drop(self.captions.select(id(), SelectMode::Replace)),
                    "text" => drop(self.texts.select(id(), SelectMode::Replace)),
                    _ => {}
                }
            }
            "split" => {
                self.checkpoint();
                let at = f("at");
                match self.video.selected_lane_clip_at(at) {
                    Some(clip) => drop(self.video.split_lane_clip(clip, at)),
                    None => drop(self.video.split_at(at)),
                }
            }
            "delete" => {
                self.checkpoint();
                self.video.delete_selected();
                self.captions.delete_selected();
                self.texts.delete_selected();
            }
            "move_clip" => {
                self.checkpoint();
                let index = self.video.drop_index(id(), f("start"));
                self.video.move_clip(id(), index);
            }
            "move_lane_clip" => {
                self.checkpoint();
                self.video.move_lane_clip(id(), f("start"));
            }
            "trim" => {
                self.checkpoint();
                let edge = if text("edge") == "start" { Edge::Start } else { Edge::End };
                if self.video.lane_clip(id()).is_some() {
                    self.video.trim_lane_clip(id(), edge, f("delta"));
                } else {
                    self.video.trim(id(), edge, f("delta"));
                }
            }
            "speed" => {
                self.checkpoint();
                self.video.set_speed(id(), f("value"));
            }
            "volume" => {
                self.checkpoint();
                self.video.set_volume(id(), f("value") as f32);
            }
            "fades" => {
                self.checkpoint();
                self.video.set_fades(id(), f("in"), f("out"));
            }
            "fit" => {
                self.checkpoint();
                let fit = if command["fill"].as_bool().unwrap_or(false) { FitMode::Fill } else { FitMode::Fit };
                self.video.set_fit(id(), fit);
            }
            "duck" => {
                self.checkpoint();
                self.video.set_lane_duck(id(), command["on"].as_bool().unwrap_or(false));
            }
            "transition" => {
                self.checkpoint();
                let name = text("kind");
                let kind = TransitionKind::ALL.into_iter().find(|kind| transition_name(*kind) == name);
                let duration = command["duration"].as_f64().unwrap_or(0.6);
                self.video.set_transition(id(), kind.map(|kind| Transition { kind, duration }));
            }
            "aspect" => {
                self.checkpoint();
                let aspect = match text("value").as_str() {
                    "16:9" => Aspect::Landscape16x9,
                    "9:16" => Aspect::Portrait9x16,
                    "1:1" => Aspect::Square,
                    "4:5" => Aspect::Portrait4x5,
                    "4:3" => Aspect::Landscape4x3,
                    _ => Aspect::Original,
                };
                self.video.set_aspect(aspect);
                self.preview = None;
            }
            "add_text" => {
                self.checkpoint();
                self.clear_selection();
                let style = CaptionStyle {
                    background: false,
                    font_size: command["size"].as_f64().unwrap_or(48.0) as f32,
                    bold: command["bold"].as_bool().unwrap_or(true),
                    ..CaptionStyle::default()
                };
                let words = command["text"].as_str().unwrap_or("Text").to_string();
                self.texts.add_text(f("at"), 3.0, words, style, (0.5, 0.5));
            }
            "add_caption" => {
                self.checkpoint();
                self.clear_selection();
                let caption = self.captions.add_caption(f("at"));
                self.captions.set_text(caption, text("text"));
            }
            "set_text" => {
                self.checkpoint();
                let track = if text("kind") == "text" { &mut self.texts } else { &mut self.captions };
                track.set_text(id(), text("text"));
            }
            "move_text" => {
                self.checkpoint();
                self.texts.set_anchor(id(), (f("x") as f32, f("y") as f32));
            }
            "style" => {
                self.checkpoint();
                let change = match text("change").as_str() {
                    "bigger" => Some(StyleChange::FontSizeBy(4.0)),
                    "smaller" => Some(StyleChange::FontSizeBy(-4.0)),
                    "color" => Some(StyleChange::Color(command["value"].as_u64().unwrap_or(0xFFFFFF) as u32)),
                    "bold" => Some(StyleChange::Bold(command["value"].as_bool().unwrap_or(true))),
                    "italic" => Some(StyleChange::Italic(command["value"].as_bool().unwrap_or(true))),
                    "background" => Some(StyleChange::Background(command["value"].as_bool().unwrap_or(true))),
                    "top" => Some(StyleChange::Position(CaptionPosition::Top)),
                    "middle" => Some(StyleChange::Position(CaptionPosition::Middle)),
                    "bottom" => Some(StyleChange::Position(CaptionPosition::Bottom)),
                    _ => None,
                };
                if let Some(change) = change {
                    self.captions.apply_style(change);
                    self.texts.apply_style(change);
                }
            }
            "import_srt" => {
                let contents = std::fs::read_to_string(text("path")).map_err(|e| e.to_string())?;
                self.checkpoint();
                self.captions.replace_all(srt::parse(&contents));
            }
            "undo" => {
                let current = self.snapshot();
                if let Some(state) = self.history.undo(current) {
                    self.restore(state);
                }
            }
            "redo" => {
                let current = self.snapshot();
                if let Some(state) = self.history.redo(current) {
                    self.restore(state);
                }
            }
            "new" => {
                self.restore(empty());
                self.history = History::default();
                self.file = None;
                self.saved = empty();
                self.preview = None;
            }
            "save" => {
                let path = PathBuf::from(text("path"));
                project_file::save(&path, &self.snapshot(), None)?;
                self.saved = self.snapshot();
                self.file = Some(path);
            }
            "open" => {
                let path = PathBuf::from(text("path"));
                let loaded = project_file::load(&path)?;
                self.restore(loaded.state);
                self.history = History::default();
                self.saved = self.snapshot();
                self.file = Some(path);
                self.preview = None;
            }
            other => return Err(format!("unknown command {other}")),
        }
        Ok(self.state())
    }

    /// The whole timeline for the app to draw.
    pub fn state(&self) -> Value {
        let video = &self.video;
        let name = |media: MediaId| video.asset(media).map(|a| a.name.clone()).unwrap_or_default();
        let has = |media: MediaId| {
            video.asset(media).map_or((false, false), |a| (a.info.video.is_some(), a.info.has_audio))
        };
        let main: Vec<Value> = video
            .placed()
            .map(|p| {
                let c = p.clip;
                let (has_video, has_audio) = has(c.media);
                json!({
                    "id": c.id, "media": c.media, "name": name(c.media),
                    "start": p.start, "duration": c.duration, "source_start": c.source_start,
                    "speed": c.speed, "volume": c.volume, "fade_in": c.fade_in, "fade_out": c.fade_out,
                    "fill": c.fit == FitMode::Fill, "has_video": has_video, "has_audio": has_audio,
                    "transition": video.transition_after(c.id).map(|t| json!({
                        "kind": transition_name(t.kind),
                        "duration": t.duration,
                    })),
                })
            })
            .collect();
        let lanes: Vec<Value> = video
            .lanes()
            .iter()
            .map(|lane| {
                json!({
                    "id": lane.id,
                    "kind": if lane.kind == LaneKind::Video { "overlay" } else { "audio" },
                    "muted": lane.muted, "duck": lane.duck,
                    "clips": lane.clips.iter().map(|c| json!({
                        "id": c.id, "media": c.media, "name": name(c.media),
                        "start": c.start, "duration": c.duration, "source_start": c.source_start,
                        "speed": c.speed, "volume": c.volume, "fade_in": c.fade_in, "fade_out": c.fade_out,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let items = |track: &CaptionTrack| -> Vec<Value> {
            track
                .captions()
                .iter()
                .map(|c| json!({
                    "id": c.id, "start": c.start, "end": c.end, "text": c.text,
                    "selected": track.is_selected(c.id),
                    "color": c.style.color, "bold": c.style.bold, "size": c.style.font_size,
                }))
                .collect()
        };
        let (width, height) = video.output_size();
        json!({
            "duration": video.duration(),
            "size": [width, height],
            "aspect": video.aspect().label(),
            "selected": video.selected(),
            "can_undo": self.history.can_undo(),
            "can_redo": self.history.can_redo(),
            "dirty": !self.snapshot().same_content(&self.saved),
            "file": self.file.as_ref().map(|f| f.display().to_string()),
            "main": main,
            "lanes": lanes,
            "captions": items(&self.captions),
            "texts": items(&self.texts),
            "media": video.media().iter().map(|a| json!({
                "id": a.id, "name": a.name, "duration": a.info.duration,
                "has_video": a.info.video.is_some(), "has_audio": a.info.has_audio,
            })).collect::<Vec<_>>(),
        })
    }

    /// The preview frame at `time` with captions and text drawn in, as
    /// RGBA at most `max_width` × `max_height`. Returns (width, height, pixels).
    pub fn render_frame(&mut self, time: f64, max_width: u32, max_height: u32) -> (u32, u32, Vec<u8>) {
        let (w, h) = self.video.output_size();
        let scale = (max_width as f64 / w as f64).min(max_height as f64 / h as f64).min(1.0);
        let size = (((w as f64 * scale) as u32).max(2) & !1, ((h as f64 * scale) as u32).max(2) & !1);
        if self.preview.as_ref().is_none_or(|d| d.size() != size) {
            self.preview = Some(Decoders::new(size, true));
        }
        let decoders = self.preview.as_mut().expect("just made");
        let mut bgra = decoders.render_with(&self.video.frame_plan(time), &self.video.overlays(time));
        self.painter.draw_at(
            &mut bgra,
            size.0,
            size.1,
            self.captions.active_at(time).chain(self.texts.active_at(time)),
            time,
        );
        // Android bitmaps want RGBA.
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        (size.0, size.1, bgra)
    }

    /// A small picture of a media item, RGBA, for the library and clips.
    pub fn thumbnail(&self, media: MediaId, width: u32, height: u32) -> Option<(u32, u32, Vec<u8>)> {
        let asset = self.video.asset(media)?;
        let mut decoder = media::VideoDecoder::open(&asset.path, width, height).ok()?;
        let frame = decoder.frame_at((asset.info.duration / 3.0).min(1.0)).ok()??;
        let mut rgba = frame.bgra;
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Some((frame.width, frame.height, rgba))
    }

    pub fn waveform(&self, media: MediaId) -> Vec<f32> {
        self.video
            .asset(media)
            .and_then(|asset| media::peaks(&asset.path, 50).ok())
            .unwrap_or_default()
    }

    /// Every sound from `time` on, for a playback mix.
    pub fn audio_plan(&self, time: f64) -> Vec<editor::video_track::AudioSource> {
        self.video.audio_plan(time)
    }

    /// Starts mixing the sound from `time` at `rate` (tests; the app mixes
    /// through its own handle).
    pub fn audio_start(&mut self, time: f64, rate: u32) {
        self.audio = Some(TrackAudio::new(self.video.audio_plan(time), rate));
    }

    /// The next stretch of mixed stereo samples; empty at the end.
    pub fn audio_next(&mut self) -> Vec<f32> {
        self.audio.as_mut().and_then(|audio| audio.next_chunk()).unwrap_or_default()
    }

    pub fn export_start(&mut self, path: &str, resolution: &str, fps: u32, quality: &str) {
        let options = ExportOptions {
            resolution: match resolution {
                "720p" => Resolution::P720,
                "1440p" => Resolution::P1440,
                "2160p" => Resolution::P2160,
                "source" => Resolution::Source,
                _ => Resolution::P1080,
            },
            frame_rate: (fps > 0).then_some(fps),
            quality: match quality {
                "smaller" => ExportQuality::Smaller,
                "higher" => ExportQuality::Higher,
                _ => ExportQuality::Recommended,
            },
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let job = export::ExportJob {
            duration: self.video.duration(),
            video: self.video.clone(),
            captions: self.captions.clone(),
            texts: self.texts.clone(),
            options,
        };
        let events = export::spawn(job, PathBuf::from(path), cancel.clone());
        self.export = Some((Job { progress: 0.0, cancel, done: None }, events));
    }

    /// Export progress: (fraction, finished message or error), or `None`.
    pub fn export_status(&mut self) -> Option<(f32, Option<Result<String, String>>)> {
        let (job, events) = self.export.as_mut()?;
        loop {
            let event = match events.try_recv() {
                Ok(event) => event,
                Err(flume::TryRecvError::Empty) => break,
                // The export thread ended without a word: it crashed.
                Err(flume::TryRecvError::Disconnected) => {
                    if job.done.is_none() {
                        job.done = Some(Err("the export stopped unexpectedly".into()));
                    }
                    break;
                }
            };
            match event {
                export::ExportEvent::Progress(p) => job.progress = p,
                export::ExportEvent::Done { encoder } => job.done = Some(Ok(encoder.to_string())),
                export::ExportEvent::Failed(error) => job.done = Some(Err(error)),
            }
        }
        Some((job.progress, job.done.clone()))
    }

    pub fn cancel_jobs(&mut self) {
        if let Some((job, ..)) = &self.export {
            job.cancel.store(true, Ordering::SeqCst);
        }
        if let Some((job, ..)) = &self.captioning {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn clear_export(&mut self) {
        self.export = None;
    }

    /// Starts auto captions: "fast", "better" or "best"; a language code;
    /// "all", "main", or a lane/clip id.
    pub fn captions_start(&mut self, quality: &str, language: &str, source: &str) -> Result<(), String> {
        let quality = match quality {
            "fast" => Quality::Fast,
            "best" => Quality::Best,
            _ => Quality::Better,
        };
        let source = match source {
            "all" => CaptionSource::All,
            "main" => CaptionSource::Main,
            other => {
                let id: u64 = other.parse().map_err(|_| "unknown source")?;
                if self.video.lanes().iter().any(|l| l.id == id) {
                    CaptionSource::Lane(id)
                } else {
                    CaptionSource::Clip(id)
                }
            }
        };
        let plan = self.video.transcription_plan(source).ok_or("No sound to listen to")?;
        let cancel = Arc::new(AtomicBool::new(false));
        let events = autocaption::spawn(
            plan.sources,
            plan.end - plan.start,
            quality,
            Language::from_code(language),
            cancel.clone(),
        );
        self.captioning = Some((Job { progress: 0.0, cancel, done: None }, events, plan.start, plan.end, source));
        Ok(())
    }

    /// Auto-caption progress: (stage, fraction, finished?). Applies the
    /// captions when they arrive.
    pub fn captions_status(&mut self) -> Option<(String, f32, Option<Result<String, String>>)> {
        let mut arrived = None;
        let stage;
        {
            let (job, events, ..) = self.captioning.as_mut()?;
            let mut current = "working";
            while let Ok(event) = events.try_recv() {
                match event {
                    autocaption::Event::Downloading(p) => {
                        job.progress = p;
                        current = "downloading";
                    }
                    autocaption::Event::Reading => current = "reading",
                    autocaption::Event::Transcribing(p) => {
                        job.progress = p;
                        current = "listening";
                    }
                    autocaption::Event::Done(cues) => arrived = Some(Ok(cues)),
                    autocaption::Event::Failed(error) => arrived = Some(Err(error)),
                }
            }
            // The worker ended without a word: it crashed.
            if arrived.is_none() && job.done.is_none() && events.is_disconnected() && events.is_empty() {
                arrived = Some(Err("captioning stopped unexpectedly".into()));
            }
            stage = current.to_string();
        }
        if let Some(result) = arrived {
            let (_, _, offset, end, source) = self.captioning.as_ref().expect("checked");
            let (offset, end, source) = (*offset, *end, *source);
            let done = match result {
                Ok(cues) => {
                    let count = cues.len();
                    let cues: Vec<_> = cues
                        .into_iter()
                        .map(|(a, b, t)| (a + offset, (b + offset).min(end), t))
                        .filter(|(a, b, _)| a < b)
                        .collect();
                    self.checkpoint();
                    if source == CaptionSource::All {
                        self.captions.replace_all(cues);
                    } else {
                        self.captions.replace_range(offset, end, cues);
                    }
                    Ok(format!("{count} captions"))
                }
                Err(error) => Err(error),
            };
            if let Some((job, ..)) = self.captioning.as_mut() {
                job.done = Some(done);
            }
        }
        let (job, ..) = self.captioning.as_ref()?;
        Some((stage, job.progress, job.done.clone()))
    }

    pub fn clear_captioning(&mut self) {
        self.captioning = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/media/tests/fixtures/rgb-3s.mp4").to_string()
    }

    #[test]
    fn commands_edit_and_report_the_timeline() {
        let mut session = Session::new();
        let state = session
            .command(&json!({"op": "import", "path": fixture(), "target": "main"}).to_string())
            .unwrap();
        assert_eq!(state["main"].as_array().unwrap().len(), 1);
        assert!((state["duration"].as_f64().unwrap() - 3.0).abs() < 0.1);

        let state = session.command(r#"{"op": "split", "at": 1.0}"#).unwrap();
        assert_eq!(state["main"].as_array().unwrap().len(), 2);
        let second = state["main"][1]["id"].as_u64().unwrap();
        let state = session
            .command(&json!({"op": "speed", "id": second, "value": 2.0}).to_string())
            .unwrap();
        assert!((state["duration"].as_f64().unwrap() - 2.0).abs() < 0.1);
        session.command(r#"{"op": "add_caption", "at": 0.0, "text": "Olá"}"#).unwrap();
        session.command(r#"{"op": "aspect", "value": "9:16"}"#).unwrap();
        let state = session.command(r#"{"op": "undo"}"#).unwrap();
        assert_eq!(state["aspect"], "Original");
        assert_eq!(state["captions"][0]["text"], "Olá");

        let (w, h, pixels) = session.render_frame(0.5, 320, 320);
        assert_eq!((w, h), (160, 90));
        // RGBA: the red second.
        assert!(pixels[0] > 150 && pixels[2] < 80, "{:?}", &pixels[..4]);

        session.audio_start(0.0, 48_000);
        assert!(!session.audio_next().is_empty());
        assert!(session.command(r#"{"op": "nope"}"#).is_err());
    }

    #[test]
    fn saves_and_reopens_a_project() {
        let mut session = Session::new();
        session
            .command(&json!({"op": "import", "path": fixture(), "target": "main"}).to_string())
            .unwrap();
        let path = std::env::temp_dir().join(format!("android-session-{}.opencut", std::process::id()));
        let state = session
            .command(&json!({"op": "save", "path": path.display().to_string()}).to_string())
            .unwrap();
        assert_eq!(state["dirty"], false);
        let mut other = Session::new();
        let state = other
            .command(&json!({"op": "open", "path": path.display().to_string()}).to_string())
            .unwrap();
        assert_eq!(state["main"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_file(path);
    }
}
