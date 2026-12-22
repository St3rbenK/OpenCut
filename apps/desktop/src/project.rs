//! The open project: media, the video and caption tracks, and playback.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, RenderImage, SharedString};

use crate::audio::AudioPlayer;
use crate::autocaption::{self, Language, Quality};
use crate::captions::{CaptionId, CaptionStyle, CaptionTrack, Edge, SelectMode};
use crate::export::{ExportEvent, ExportJob};
use crate::history::{EditState, History};
use crate::frames::to_render_image;
use crate::look::Look;
use crate::video_track::{
    CaptionSource, ClipId, CopiedClip, DEFAULT_TRANSITION, LaneId, LaneKind, MediaId, Transition, TransitionKind,
    VideoTrack,
};

/// Where imported videos go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportTarget {
    Main,
    Audio,
}

pub(crate) const FILE_IN_USE: &str = "This project uses that file: choose another name";

/// Which captions-like track an item belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextTrack {
    Captions,
    Texts,
}

/// What Copy took: a clip, or captions or text items.
pub(crate) enum Clipboard {
    /// The clip and its media's file: ids alone are reused, by other
    /// projects and after undoing an import.
    Clip(CopiedClip, PathBuf),
    Items(TextTrack, Vec<crate::captions::Caption>),
}

fn copied_media(clip: &mut CopiedClip) -> &mut MediaId {
    match clip {
        CopiedClip::Main(clip) => &mut clip.media,
        CopiedClip::Lane(_, clip) => &mut clip.media,
    }
}

/// Whether two paths lead to one file, also through symlinks and (except
/// on Windows) hard links.
fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |path: &Path| std::fs::metadata(path).ok().map(|file| (file.dev(), file.ino()));
        id(a).is_some_and(|a| id(b) == Some(a))
    }
    #[cfg(not(unix))]
    a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// How long a freeze frame holds, at first.
const FREEZE_DURATION: f64 = 2.0;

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

/// Waveform resolution: peaks per second of sound.
pub(crate) const PEAKS_PER_SECOND: u32 = 50;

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
    /// Sound outlines for drawing waveforms, `PEAKS_PER_SECOND` per second.
    pub waveforms: HashMap<MediaId, Arc<Vec<f32>>>,
    pub status: Option<SharedString>,
    /// Bumped on every play and pause, so a stale playback loop stops.
    playback: u64,
    playing: bool,
    audio: AudioPlayer,
    export: Option<ExportProgress>,
    autocaption: Option<ExportProgress>,
    /// The project file, once saved or opened.
    pub file: Option<PathBuf>,
    /// Resolution, frame rate and quality for the next export.
    pub export_options: crate::export::ExportOptions,
    /// The export window is open.
    pub export_dialog: bool,
    /// The edit as last saved (or opened), to tell unsaved changes.
    saved: EditState,
    /// Where this session keeps its unsaved work, once it has written it.
    /// Any other autosave is someone else's: never overwritten or deleted.
    autosave: Option<PathBuf>,
    /// Bumped whenever another project takes this one's place, so work
    /// started for the old one is dropped.
    generation: u64,
    /// Media whose files weren't found when the project was opened.
    pub missing: Vec<MediaId>,
    /// A newer release, if there is one.
    pub update: Option<crate::update::Update>,
    /// A speech model downloading on its own, from the models list.
    model_download: Option<(Quality, ExportProgress)>,
    /// The language automatic captions listen for.
    pub caption_language: Language,
    /// What automatic captions listen to.
    pub caption_source: CaptionSource,
    history: History,
    clipboard: Option<Clipboard>,
    /// The last video exported, to show it in its folder.
    pub exported: Option<PathBuf>,
}

pub(crate) struct ExportProgress {
    pub fraction: f32,
    cancel: Arc<AtomicBool>,
}

impl Project {
    pub(crate) fn new() -> Self {
        Self {
            captions: CaptionTrack::default(),
            texts: CaptionTrack::default(),
            video: VideoTrack::default(),
            selected_transition: None,
            playhead: 0.0,
            thumbnails: HashMap::new(),
            waveforms: HashMap::new(),
            status: None,
            playback: 0,
            playing: false,
            audio: AudioPlayer::new(),
            export: None,
            autocaption: None,
            file: None,
            export_options: crate::export::ExportOptions::default(),
            export_dialog: false,
            saved: EditState {
                captions: CaptionTrack::default(),
                texts: CaptionTrack::default(),
                video: VideoTrack::default(),
            },
            autosave: None,
            generation: 0,
            missing: Vec::new(),
            update: None,
            model_download: None,
            caption_language: Language::from_system(),
            caption_source: CaptionSource::All,
            history: History::default(),
            clipboard: None,
            exported: None,
        }
    }

    pub(crate) fn duration(&self) -> f64 {
        self.video
            .duration()
            .max(self.captions.duration())
            .max(self.texts.duration())
    }

    /// Tells one opened project from the next.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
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

    fn snapshot(&self) -> EditState {
        EditState {
            captions: self.captions.clone(),
            texts: self.texts.clone(),
            video: self.video.clone(),
        }
    }

    /// Call before changing the edit, so the change can be undone.
    pub(crate) fn checkpoint(&mut self) {
        let before = self.snapshot();
        self.history.record(before);
    }

    /// Like `checkpoint`, but quick repeats with the same key (typing in a
    /// field) undo together.
    pub(crate) fn checkpoint_coalesced(&mut self, key: String) {
        let before = self.snapshot();
        self.history.record_coalesced(key, before);
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        let current = self.snapshot();
        if let Some(state) = self.history.undo(current) {
            self.restore(state, cx);
        }
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        let current = self.snapshot();
        if let Some(state) = self.history.redo(current) {
            self.restore(state, cx);
        }
    }

    fn restore(&mut self, state: EditState, cx: &mut Context<Self>) {
        self.captions = state.captions;
        self.texts = state.texts;
        self.video = state.video;
        if self
            .selected_transition
            .is_some_and(|clip| self.video.transition_after(clip).is_none())
        {
            self.selected_transition = None;
        }
        self.playhead = self.playhead.min(self.duration());
        if self.playing {
            self.play(cx);
        }
        cx.notify();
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
            self.checkpoint();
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
            self.checkpoint();
            self.video.set_transition(clip, transition);
            if transition.is_none() {
                self.selected_transition = None;
            }
        }
        cx.notify();
    }

    /// Replaces every caption (an imported .srt, or generated captions).
    pub(crate) fn replace_captions(&mut self, cues: Vec<(f64, f64, String)>, cx: &mut Context<Self>) {
        self.checkpoint();
        self.captions.replace_all(cues);
        cx.notify();
    }

    pub(crate) fn add_caption(&mut self, cx: &mut Context<Self>) {
        self.checkpoint();
        let start = self.playhead;
        let id = self.captions.add_caption(start);
        self.select_item(TextTrack::Captions, id, SelectMode::Replace, cx);
    }

    /// Typing in the inspector: one undo step per burst of typing.
    pub(crate) fn set_item_text(&mut self, track: TextTrack, id: CaptionId, text: String, cx: &mut Context<Self>) {
        if self.track(track).get(id).is_some_and(|item| item.text == text) {
            return;
        }
        self.checkpoint_coalesced(format!("text-{track:?}-{id}"));
        self.track_mut(track).set_text(id, text);
        cx.notify();
    }

    pub(crate) fn add_text(&mut self, preset: TextPreset, cx: &mut Context<Self>) {
        let (style, text, anchor) = preset.style();
        self.checkpoint();
        self.clear_selection(cx);
        let start = self.playhead;
        self.texts.add_text(start, 3.0, text.to_string(), style, anchor);
        cx.notify();
    }

    /// Applies a style change to the selected captions or text items.
    pub(crate) fn apply_style(&mut self, change: crate::captions::StyleChange, cx: &mut Context<Self>) {
        self.checkpoint();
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
        self.checkpoint();
        self.video.move_clip(clip, index);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn split_at_playhead(&mut self, cx: &mut Context<Self>) {
        self.checkpoint();
        // A selected clip on an extra lane splits; otherwise the main track.
        if let Some(clip) = self.video.selected_lane_clip_at(self.playhead) {
            self.video.split_lane_clip(clip, self.playhead);
            return cx.notify();
        }
        if self.video.split_at(self.playhead).is_some() {
            self.captions.clear_selection();
        }
        cx.notify();
    }

    /// Sound and playhead after clips came or went.
    fn clips_changed(&mut self, cx: &mut Context<Self>) {
        self.playhead = self.playhead.min(self.duration());
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    /// Holds the picture under the playhead for a couple of seconds.
    pub(crate) fn freeze_frame(&mut self, cx: &mut Context<Self>) {
        if self.video.clip_at(self.playhead).is_none() {
            self.status = Some("Put the playhead on a main-track clip to freeze its picture".into());
            return cx.notify();
        }
        self.checkpoint();
        self.clear_selection(cx);
        self.video.freeze_at(self.playhead, FREEZE_DURATION);
        self.clips_changed(cx);
    }

    pub(crate) fn copy(&mut self, _: &mut Context<Self>) {
        if let Some(copied) = self.copied() {
            self.clipboard = Some(copied);
        }
    }

    fn copied(&self) -> Option<Clipboard> {
        let items = [TextTrack::Texts, TextTrack::Captions].into_iter().find_map(|which| {
            let items: Vec<_> = self.track(which).selected_captions().cloned().collect();
            (!items.is_empty()).then_some(Clipboard::Items(which, items))
        });
        items.or_else(|| {
            let mut clip = self.video.copy_selected()?;
            let path = self.video.asset(*copied_media(&mut clip))?.path.clone();
            Some(Clipboard::Clip(clip, path))
        })
    }

    /// Points a copied clip at its file in this project. False if the file
    /// isn't here.
    fn find_copied_media(&self, clipboard: &mut Clipboard) -> bool {
        let Clipboard::Clip(clip, path) = clipboard else {
            return true;
        };
        let found = self.video.media().iter().find(|asset| asset.path == *path);
        if let Some(asset) = found {
            *copied_media(clip) = asset.id;
        }
        found.is_some()
    }

    pub(crate) fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.delete_selected(cx);
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(mut clipboard) = self.clipboard.take() else {
            return;
        };
        if !self.find_copied_media(&mut clipboard) {
            self.clipboard = Some(clipboard);
            self.status = Some("The copied clip's file isn't in this project".into());
            return cx.notify();
        }
        self.checkpoint();
        self.clear_selection(cx);
        let at = self.playhead;
        match &clipboard {
            Clipboard::Clip(clip, _) => {
                self.video.paste(clip, at);
            }
            Clipboard::Items(which, items) => self.track_mut(*which).paste(items, at),
        }
        self.clipboard = Some(clipboard);
        self.clips_changed(cx);
    }

    /// Copies what is selected right after itself.
    pub(crate) fn duplicate(&mut self, cx: &mut Context<Self>) {
        if self.video.selected().is_some() {
            self.checkpoint();
            self.video.duplicate_selected();
            return self.clips_changed(cx);
        }
        for which in [TextTrack::Texts, TextTrack::Captions] {
            let items: Vec<_> = self.track(which).selected_captions().cloned().collect();
            if let Some(end) = items.iter().map(|item| item.end).max_by(f64::total_cmp) {
                self.checkpoint();
                self.track_mut(which).paste(&items, end);
                return cx.notify();
            }
        }
    }

    /// Moves the selected video clip's sound to an audio track of its own.
    pub(crate) fn detach_audio(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = self.video.selected().filter(|clip| self.video.can_detach_audio(*clip)) else {
            self.status = Some("Select a video clip with sound to detach its audio".into());
            return cx.notify();
        };
        self.checkpoint();
        self.video.detach_audio(clip);
        self.status = Some("The sound is on its own audio track now".into());
        self.clips_changed(cx);
    }

    /// Placement, color or background of a clip. `new_step` starts an undo
    /// step; the rest of a slider's drag goes without.
    pub(crate) fn set_look(&mut self, clip: ClipId, look: Look, new_step: bool, cx: &mut Context<Self>) {
        if new_step {
            self.checkpoint();
        }
        self.video.set_look(clip, look);
        cx.notify();
    }

    pub(crate) fn colors_to_all(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        self.checkpoint();
        self.video.colors_to_all(clip);
        self.status = Some("Colors applied to every clip (undo to go back)".into());
        cx.notify();
    }

    /// Jumps to the previous or next cut on the main track.
    pub(crate) fn seek_cut(&mut self, forward: bool, cx: &mut Context<Self>) {
        let cuts = self.video.placed().map(|placed| placed.start).chain([0.0, self.duration()]);
        let at = self.playhead;
        let target = if forward {
            cuts.filter(|cut| *cut > at + 0.001).min_by(f64::total_cmp)
        } else {
            cuts.filter(|cut| *cut < at - 0.001).max_by(f64::total_cmp)
        };
        if let Some(target) = target {
            self.seek(target, cx);
        }
    }

    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.checkpoint();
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
        self.checkpoint();
        self.video.append(media);
        cx.notify();
    }

    /// Puts media on an overlay or audio lane at the playhead.
    pub(crate) fn add_to_lane(&mut self, kind: LaneKind, media: MediaId, cx: &mut Context<Self>) {
        self.checkpoint();
        self.clear_selection(cx);
        let at = self.playhead;
        self.video.add_to_lane(kind, media, at);
        cx.notify();
    }

    pub(crate) fn set_speed(&mut self, clip: ClipId, speed: f64, cx: &mut Context<Self>) {
        self.checkpoint_coalesced(format!("speed-{clip}"));
        self.video.set_speed(clip, speed);
        self.playhead = self.playhead.min(self.duration());
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_fades(&mut self, clip: ClipId, fade_in: f64, fade_out: f64, cx: &mut Context<Self>) {
        self.checkpoint_coalesced(format!("fades-{clip}"));
        self.video.set_fades(clip, fade_in, fade_out);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_lane_duck(&mut self, lane: LaneId, duck: bool, cx: &mut Context<Self>) {
        self.checkpoint();
        self.video.set_lane_duck(lane, duck);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_volume(&mut self, clip: ClipId, volume: f32, cx: &mut Context<Self>) {
        self.checkpoint_coalesced(format!("volume-{clip}"));
        self.video.set_volume(clip, volume);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_overlay_layout(&mut self, clip: ClipId, scale: f32, position: (f32, f32), cx: &mut Context<Self>) {
        self.checkpoint_coalesced(format!("layout-{clip}"));
        self.video.set_overlay_layout(clip, scale, position);
        cx.notify();
    }

    pub(crate) fn toggle_lane_mute(&mut self, lane: LaneId, cx: &mut Context<Self>) {
        self.checkpoint();
        self.video.toggle_lane_mute(lane);
        if self.playing {
            self.play(cx);
        }
        cx.notify();
    }

    pub(crate) fn move_lane_clip(&mut self, clip: ClipId, start: f64, cx: &mut Context<Self>) {
        self.video.move_lane_clip(clip, start);
        cx.notify();
    }

    pub(crate) fn trim_lane_clip(&mut self, clip: ClipId, edge: Edge, delta: f64, cx: &mut Context<Self>) {
        self.video.trim_lane_clip(clip, edge, delta);
        cx.notify();
    }

    /// Reads each file in the background, then adds it to the media
    /// library and the end of the video track.
    pub(crate) fn import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.import_to(paths, ImportTarget::Main, cx)
    }

    /// Imports files: videos go to `target` (the end of the main track, or
    /// an audio lane for their sound); sound-only files always go to an
    /// audio lane at the playhead, like music in CapCut.
    pub(crate) fn import_to(&mut self, paths: Vec<PathBuf>, target: ImportTarget, cx: &mut Context<Self>) {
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
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let results = probing.await;
            let _ = this.update(cx, |project, cx| {
                if project.generation != generation {
                    return;
                }
                project.checkpoint();
                let mut imported = 0;
                let mut failed = Vec::new();
                for (path, info) in results {
                    match info {
                        Ok(info) => {
                            let (has_video, still) = (info.video.is_some(), info.still);
                            let id = project.video.add_media(path.clone(), info);
                            let at = project.playhead;
                            match (has_video, target) {
                                (true, _) if still || target == ImportTarget::Main => {
                                    project.video.append(id);
                                }
                                _ => {
                                    project.video.add_to_lane(LaneKind::Audio, id, at);
                                }
                            }
                            project.load_previews(id, path, cx);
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

    /// Whether `id` still means the file at `path`, in the same project.
    fn is_current(&self, generation: u64, id: MediaId, path: &Path) -> bool {
        self.generation == generation && self.video.asset(id).is_none_or(|asset| asset.path == path)
    }

    /// The thumbnail and waveform for a media item, made in the background.
    fn load_previews(&mut self, id: MediaId, path: PathBuf, cx: &mut Context<Self>) {
        let Some(asset) = self.video.asset(id) else {
            return;
        };
        let (has_video, has_audio, duration) =
            (asset.info.video.is_some(), asset.info.has_audio, asset.info.duration);
        if has_video {
            self.load_thumbnail(id, path.clone(), duration, cx);
        }
        if has_audio {
            let generation = self.generation;
            let reading = cx.background_spawn({
                let path = path.clone();
                async move { media::peaks(&path, PEAKS_PER_SECOND).ok() }
            });
            cx.spawn(async move |this, cx| {
                if let Some(peaks) = reading.await {
                    let _ = this.update(cx, |project, cx| {
                        if project.is_current(generation, id, &path) {
                            project.waveforms.insert(id, Arc::new(peaks));
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
    }

    fn load_thumbnail(&mut self, id: MediaId, path: PathBuf, duration: f64, cx: &mut Context<Self>) {
        let generation = self.generation;
        let decoding = cx.background_spawn({
            let path = path.clone();
            async move {
                let mut decoder = media::VideoDecoder::open(&path, 320, 180).ok()?;
                decoder.frame_at((duration / 3.0).min(1.0)).ok().flatten()
            }
        });
        cx.spawn(async move |this, cx| {
            if let Some(frame) = decoding.await {
                let _ = this.update(cx, |project, cx| {
                    if project.is_current(generation, id, &path) {
                        project.thumbnails.insert(id, to_render_image(frame));
                        cx.notify();
                    }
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

    pub(crate) fn set_aspect(&mut self, aspect: crate::video_track::Aspect, cx: &mut Context<Self>) {
        self.checkpoint();
        self.video.set_aspect(aspect);
        cx.notify();
    }

    pub(crate) fn set_fit(&mut self, clip: ClipId, fit: crate::video_track::FitMode, cx: &mut Context<Self>) {
        self.checkpoint();
        self.video.set_fit(clip, fit);
        cx.notify();
    }

    /// Asks where to save, then renders the timeline to an MP4 in the background.
    pub(crate) fn export(&mut self, cx: &mut Context<Self>) {
        self.export_dialog = false;
        if self.export.is_some() {
            return;
        }
        if self.duration() <= 0.0 {
            self.status = Some("Nothing to export: the timeline is empty".into());
            cx.notify();
            return;
        }
        let directory = crate::paths::videos_dir();
        let name = match &self.file {
            Some(_) => format!("{}.mp4", self.name()),
            None => "OpenCut export.mp4".to_string(),
        };
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let mut path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                // No file dialogs on this desktop (Linux without a portal):
                // save under a free name in the videos folder.
                Ok(Err(_)) => crate::paths::unused(directory.join(name)),
                _ => return,
            };
            if path.extension().is_none() {
                path.set_extension("mp4");
                path = crate::paths::unused(path);
            }
            let _ = this.update(cx, |project, cx| {
                if project.generation == generation {
                    project.start_export(path, cx)
                }
            });
        })
        .detach();
    }

    fn is_footage(&self, path: &Path) -> bool {
        // The project as saved counts too: its file still needs those media.
        let mut media = self.video.media().iter().chain(self.saved.video.media());
        media.any(|asset| same_file(&asset.path, path))
    }

    /// Whether writing to `path` would destroy the footage or the project.
    pub(crate) fn uses_file(&self, path: &Path) -> bool {
        self.is_footage(path) || self.file.as_ref().is_some_and(|file| same_file(file, path))
    }

    fn start_export(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.uses_file(&path) {
            self.status = Some(FILE_IN_USE.into());
            return cx.notify();
        }
        if self.playing {
            self.pause(cx);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let job = ExportJob {
            video: self.video.clone(),
            captions: self.captions.clone(),
            texts: self.texts.clone(),
            duration: self.duration(),
            options: self.export_options,
        };
        let events = crate::export::spawn(job, path.clone(), cancel.clone());
        self.export = Some(ExportProgress {
            fraction: 0.0,
            cancel,
        });
        self.exported = None;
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
                            project.exported = Some(path.clone());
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

    /// The chosen source, or `All` if its track or clip is gone.
    pub(crate) fn effective_caption_source(&self) -> CaptionSource {
        let exists = match self.caption_source {
            CaptionSource::All | CaptionSource::Main => true,
            CaptionSource::Lane(lane) => self.video.lanes().iter().any(|l| l.id == lane),
            CaptionSource::Clip(clip) => {
                self.video.lane_clip(clip).is_some()
                    || self.video.placed().any(|placed| placed.clip.id == clip)
            }
        };
        if exists { self.caption_source } else { CaptionSource::All }
    }

    /// A short name for a caption source, for the picker.
    pub(crate) fn caption_source_label(&self, source: CaptionSource) -> String {
        match source {
            CaptionSource::All => "All tracks".into(),
            CaptionSource::Main => "Main track".into(),
            CaptionSource::Lane(lane) => {
                let lanes = self.video.lanes();
                let Some(found) = lanes.iter().find(|l| l.id == lane) else {
                    return "Track".into();
                };
                let number = lanes
                    .iter()
                    .filter(|l| l.kind == found.kind)
                    .position(|l| l.id == lane)
                    .unwrap_or(0)
                    + 1;
                match found.kind {
                    LaneKind::Video => format!("Overlay {number}"),
                    LaneKind::Audio => format!("Audio {number}"),
                }
            }
            CaptionSource::Clip(clip) => {
                let media = self
                    .video
                    .lane_clip(clip)
                    .map(|(_, c)| c.media)
                    .or_else(|| self.video.placed().find(|p| p.clip.id == clip).map(|p| p.clip.media));
                let name = media
                    .and_then(|media| self.video.asset(media))
                    .map_or("clip".to_string(), |asset| asset.name.clone());
                format!("Clip: {name}")
            }
        }
    }

    /// Progress of automatic captions: what it is doing and how far along.
    pub(crate) fn autocaption_progress(&self) -> Option<f32> {
        self.autocaption.as_ref().map(|job| job.fraction)
    }

    pub(crate) fn cancel_autocaption(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.autocaption {
            job.cancel.store(true, Ordering::SeqCst);
        }
        cx.notify();
    }

    /// Transcribes the timeline's sound in the background and replaces the
    /// captions with the result (one undo step brings the old ones back).
    pub(crate) fn auto_captions(&mut self, quality: Quality, cx: &mut Context<Self>) {
        if self.autocaption.is_some() {
            return;
        }
        let source = self.effective_caption_source();
        let Some(plan) = self.video.transcription_plan(source) else {
            self.status = Some("Nothing to listen to there: no sound".into());
            return cx.notify();
        };
        let (offset, end) = (plan.start, plan.end);
        let cancel = Arc::new(AtomicBool::new(false));
        let events = autocaption::spawn(
            plan.sources,
            end - offset,
            quality,
            self.caption_language,
            cancel.clone(),
        );
        self.autocaption = Some(ExportProgress {
            fraction: 0.0,
            cancel,
        });
        self.status = Some("Preparing automatic captions…".into());
        cx.notify();
        let generation = self.generation;

        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                let finished = matches!(event, autocaption::Event::Done(_) | autocaption::Event::Failed(_));
                let _ = this.update(cx, |project, cx| {
                    if project.generation != generation {
                        // Cancelled by opening another project.
                        if finished {
                            project.autocaption = None;
                            cx.notify();
                        }
                        return;
                    }
                    let fraction = match &event {
                        autocaption::Event::Downloading(f) => {
                            project.status =
                                Some(format!("Downloading the speech model… {:.0}%", f * 100.0).into());
                            Some(*f)
                        }
                        autocaption::Event::Reading => {
                            project.status = Some("Reading the sound…".into());
                            Some(0.0)
                        }
                        autocaption::Event::Transcribing(f) => {
                            project.status = Some(format!("Listening… {:.0}%", f * 100.0).into());
                            Some(*f)
                        }
                        _ => None,
                    };
                    match event {
                        autocaption::Event::Done(cues) => {
                            project.autocaption = None;
                            let count = cues.len();
                            // Back to timeline time, kept inside what was heard.
                            let cues: Vec<_> = cues
                                .into_iter()
                                .map(|(a, b, text)| (a + offset, (b + offset).min(end), text))
                                .filter(|(a, b, _)| a < b)
                                .collect();
                            if count == 0 {
                                project.status = Some("No speech found".into());
                            } else {
                                project.checkpoint();
                                if source == CaptionSource::All {
                                    project.captions.replace_all(cues);
                                } else {
                                    project.captions.replace_range(offset, end, cues);
                                }
                                project.status = Some(
                                    format!("Generated {count} captions (Cmd/Ctrl+Z to undo)").into(),
                                );
                            }
                        }
                        autocaption::Event::Failed(error) => {
                            project.autocaption = None;
                            project.status = Some(error.into());
                        }
                        _ => {
                            if let (Some(job), Some(fraction)) = (&mut project.autocaption, fraction) {
                                job.fraction = fraction;
                            }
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

    /// The model downloading from the models list, and how far along.
    pub(crate) fn model_download(&self) -> Option<(Quality, f32)> {
        self.model_download.as_ref().map(|(quality, job)| (*quality, job.fraction))
    }

    pub(crate) fn cancel_model_download(&mut self, cx: &mut Context<Self>) {
        if let Some((_, job)) = &self.model_download {
            job.cancel.store(true, Ordering::SeqCst);
        }
        cx.notify();
    }

    pub(crate) fn download_model(&mut self, quality: Quality, cx: &mut Context<Self>) {
        if self.model_download.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let events = autocaption::spawn_download(quality, cancel.clone());
        self.model_download = Some((quality, ExportProgress { fraction: 0.0, cancel }));
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                let finished = matches!(event, autocaption::Event::Done(_) | autocaption::Event::Failed(_));
                let _ = this.update(cx, |project, cx| {
                    match event {
                        autocaption::Event::Downloading(fraction) => {
                            if let Some((_, job)) = &mut project.model_download {
                                job.fraction = fraction;
                            }
                        }
                        autocaption::Event::Done(_) => {
                            project.model_download = None;
                            project.status = Some(format!("{} speech model ready", quality.label()).into());
                        }
                        autocaption::Event::Failed(error) => {
                            project.model_download = None;
                            project.status = Some(error.into());
                        }
                        _ => {}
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

    // --- Project files -------------------------------------------------

    /// Changes since the last save (or since it was opened).
    pub(crate) fn is_dirty(&self) -> bool {
        !self.snapshot().same_content(&self.saved)
    }

    pub(crate) fn name(&self) -> String {
        self.file
            .as_ref()
            .and_then(|path| path.file_stem())
            .map_or("Untitled".to_string(), |stem| stem.to_string_lossy().into_owned())
    }

    /// Starts the background work: autosave every 30 seconds, and one
    /// check for a newer release.
    pub(crate) fn start_background_tasks(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                let alive = this.update(cx, |project, _| project.autosave());
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let checking = cx.background_spawn(async move { crate::update::check() });
        cx.spawn(async move |this, cx| {
            if let Some(update) = checking.await {
                let _ = this.update(cx, |project, cx| {
                    project.update = Some(update);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Keeps unsaved work in the app data folder; clears it once saved.
    fn autosave(&mut self) {
        if !self.is_dirty() {
            return self.clear_autosave();
        }
        let path = self
            .autosave
            .clone()
            .unwrap_or_else(|| own_autosave_file());
        if crate::project_file::save(&path, &self.snapshot(), self.file.as_deref()).is_ok() {
            self.autosave = Some(path);
        }
    }

    fn clear_autosave(&mut self) {
        if let Some(path) = self.autosave.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Unsaved work another session left behind, the newest first.
    pub(crate) fn leftover_autosave(&self) -> Option<PathBuf> {
        let first = crate::paths::autosave_file();
        std::fs::read_dir(first.parent()?)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            // "autosave.opencut" (older versions), "autosave 1234.opencut"…
            .filter(|path| path.extension() == first.extension())
            .filter(|path| path.file_stem().is_some_and(|stem| stem.to_string_lossy().starts_with("autosave")))
            .filter(|path| self.autosave.as_ref() != Some(path))
            .max_by_key(|path| std::fs::metadata(path).and_then(|file| file.modified()).ok())
    }

    /// Makes a leftover autosave this session's own, under a name that a
    /// session still running won't write to.
    fn adopt_autosave(&mut self, leftover: &Path) {
        self.clear_autosave();
        let path = own_autosave_file();
        if std::fs::rename(leftover, &path).is_ok() {
            self.autosave = Some(path);
        }
    }

    /// Saves the project; false (and a status saying why) if it couldn't.
    fn save_to(&mut self, mut path: PathBuf) -> bool {
        if path.extension().is_none() {
            // The dialog asked about the name without it.
            path.set_extension(crate::project_file::EXTENSION);
            path = crate::paths::unused(path);
        }
        if self.is_footage(&path) {
            self.status = Some(FILE_IN_USE.into());
            return false;
        }
        match crate::project_file::save(&path, &self.snapshot(), None) {
            Ok(()) => {
                self.saved = self.snapshot();
                crate::paths::remember_project(&path);
                self.clear_autosave();
                self.status = Some(format!("Saved {}", path.display()).into());
                self.file = Some(path);
                true
            }
            Err(error) => {
                self.status = Some(error.into());
                false
            }
        }
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        self.save_then(|_, _| {}, cx)
    }

    /// Saves, asking where for a new project, then runs `then`, but only
    /// if the save worked.
    pub(crate) fn save_then(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.file.clone() else {
            return self.save_as_then(then, cx);
        };
        if self.save_to(path) {
            then(self, cx);
        }
        cx.notify();
    }

    pub(crate) fn save_as(&mut self, cx: &mut Context<Self>) {
        self.save_as_then(|_, _| {}, cx)
    }

    fn save_as_then(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let directory = self
            .file
            .as_ref()
            .and_then(|path| path.parent().map(PathBuf::from))
            .unwrap_or_else(crate::paths::videos_dir);
        let name = format!("{}.{}", self.name(), crate::project_file::EXTENSION);
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let (path, asked) = match chosen.await {
                Ok(Ok(Some(path))) => (path, true),
                // No file dialogs on this desktop: a free name, as for exports.
                Ok(Err(_)) => (crate::paths::unused(directory.join(name)), false),
                _ => return,
            };
            let _ = this.update(cx, |project, cx| {
                if project.generation != generation {
                    project.status = Some("Not saved: another project was opened meanwhile".into());
                } else if project.save_to(path) {
                    let saved = project.status.clone();
                    then(project, cx);
                    // Nobody chose that name, so keep saying where it went.
                    if !asked && project.status.is_none() {
                        project.status = saved;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a project file, replacing the current edit.
    pub(crate) fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match crate::project_file::load(&path) {
            Ok(loaded) => {
                self.load(loaded.state, loaded.missing, cx);
                self.saved = self.snapshot();
                crate::paths::remember_project(&path);
                self.status = Some(match self.missing.len() {
                    0 => format!("Opened {}", path.display()).into(),
                    n => format!("Opened; {n} media file(s) not found: locate them in Media").into(),
                });
                self.file = Some(path);
            }
            Err(error) => self.status = Some(error.into()),
        }
        cx.notify();
    }

    /// Brings back a leftover autosave: the edit is unsaved again.
    pub(crate) fn recover_autosave(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match crate::project_file::load(&path) {
            Ok(loaded) => {
                self.load(loaded.state, loaded.missing, cx);
                self.adopt_autosave(&path);
                self.file = loaded.original;
                // Compared with the saved file if there is one, else with nothing.
                self.saved = self
                    .file
                    .as_ref()
                    .and_then(|file| crate::project_file::load(file).ok())
                    .map_or(
                        EditState {
                            captions: CaptionTrack::default(),
                            texts: CaptionTrack::default(),
                            video: VideoTrack::default(),
                        },
                        |saved| saved.state,
                    );
                self.status = Some("Recovered your unsaved changes".into());
            }
            Err(error) => self.status = Some(error.into()),
        }
        cx.notify();
    }

    pub(crate) fn new_project(&mut self, cx: &mut Context<Self>) {
        self.load(
            EditState {
                captions: CaptionTrack::default(),
                texts: CaptionTrack::default(),
                video: VideoTrack::default(),
            },
            Vec::new(),
            cx,
        );
        self.saved = self.snapshot();
        self.file = None;
        self.status = None;
        self.clear_autosave();
        cx.notify();
    }

    fn load(&mut self, state: EditState, missing: Vec<MediaId>, cx: &mut Context<Self>) {
        if self.playing {
            self.pause(cx);
        }
        self.generation += 1;
        self.cancel_autocaption(cx);
        self.captions = state.captions;
        self.texts = state.texts;
        self.video = state.video;
        self.selected_transition = None;
        self.history = History::default();
        self.playhead = 0.0;
        self.missing = missing;
        self.thumbnails.clear();
        self.waveforms.clear();
        let assets: Vec<_> = self
            .video
            .media()
            .iter()
            .filter(|asset| !self.missing.contains(&asset.id))
            .map(|asset| (asset.id, asset.path.clone()))
            .collect();
        for (id, path) in assets {
            self.load_previews(id, path, cx);
        }
        cx.notify();
    }

    /// Points a missing media item at a file the user found.
    pub(crate) fn relink(&mut self, media: MediaId, path: PathBuf, cx: &mut Context<Self>) {
        let probing = cx.background_spawn({
            let path = path.clone();
            async move { media::probe(&path) }
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let info = probing.await;
            let _ = this.update(cx, |project, cx| match info {
                _ if project.generation != generation => {}
                Ok(info) => {
                    project.checkpoint();
                    let old = project.video.asset(media).map(|asset| asset.path.clone());
                    if let Some(Clipboard::Clip(_, copied)) = &mut project.clipboard
                        && Some(&*copied) == old.as_ref()
                    {
                        *copied = path.clone();
                    }
                    project.video.relink(media, path.clone(), info);
                    project.missing.retain(|id| *id != media);
                    project.load_previews(media, path, cx);
                    project.status = Some("Media found".into());
                    cx.notify();
                }
                Err(error) => {
                    project.status = Some(format!("Could not open that file: {error}").into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// A free autosave name no other running window can pick.
fn own_autosave_file() -> PathBuf {
    let name = format!("autosave {}.{}", std::process::id(), crate::project_file::EXTENSION);
    crate::paths::unused(crate::paths::autosave_file().with_file_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opencut-desktop-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn info() -> media::MediaInfo {
        media::MediaInfo {
            duration: 60.0,
            video: Some(media::VideoInfo { width: 160, height: 90, frame_rate: 30.0 }),
            has_audio: true,
            still: false,
        }
    }

    fn with_clip(path: impl Into<PathBuf>) -> Project {
        let mut project = Project::new();
        let media = project.video.add_media(path.into(), info());
        let clip = project.video.append(media);
        project.video.select(clip);
        project
    }

    #[test]
    fn a_projects_own_files_are_not_overwritten() {
        let dir = temp("own-files");
        let footage = dir.join("holiday.mp4");
        std::fs::write(&footage, "footage").unwrap();
        let mut project = with_clip(&footage);
        project.file = Some(dir.join("holiday.opencut"));

        assert!(project.uses_file(&footage));
        assert!(project.uses_file(&dir.join("holiday.opencut")));
        assert!(project.uses_file(&dir.join("../").join(dir.file_name().unwrap()).join("holiday.mp4")));
        assert!(!project.uses_file(&dir.join("new.mp4")));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&footage, dir.join("symlink.mp4")).unwrap();
            std::fs::hard_link(&footage, dir.join("hardlink.mp4")).unwrap();
            assert!(project.uses_file(&dir.join("symlink.mp4")));
            assert!(project.uses_file(&dir.join("hardlink.mp4")));
        }
        // Nor by saving the project over them.
        assert!(!project.save_to(footage.clone()));
        assert_eq!(std::fs::read_to_string(&footage).unwrap(), "footage");
        // An undone import is still in the saved project.
        project.saved = project.snapshot();
        project.video = VideoTrack::default();
        assert!(project.uses_file(&footage));
        let _ = std::fs::remove_dir_all(dir);
    }

    // One test for all of this: the app data folder is set once per process.
    #[test]
    fn autosaves_are_left_to_the_session_that_wrote_them() {
        let dir = temp("autosave");
        crate::paths::set_app_data_dir(dir.clone());
        let leftover = crate::paths::autosave_file();
        crate::project_file::save(&leftover, &with_clip("lost.mp4").snapshot(), None).unwrap();
        let lost = std::fs::read(&leftover).unwrap();
        let untouched = || std::fs::read(&leftover).is_ok_and(|now| now == lost);

        // Neither a clean project nor a changed one touches it.
        let mut project = Project::new();
        project.autosave();
        assert!(untouched());
        let media = project.video.add_media("new.mp4".into(), info());
        project.video.append(media);
        project.autosave();
        let own = project.autosave.clone().unwrap();
        assert!(own != leftover && own.exists() && untouched());
        assert_eq!(project.leftover_autosave(), Some(leftover.clone()));

        // A save that fails says so, and keeps the changes and their autosave.
        std::fs::write(dir.join("blocked"), "").unwrap();
        assert!(!project.save_to(dir.join("blocked/edit.opencut")));
        assert!(project.is_dirty() && project.file.is_none() && own.exists());
        // One that works clears only this session's autosave.
        assert!(project.save_to(dir.join("edit")));
        assert_eq!(project.file, Some(dir.join("edit.opencut")));
        assert!(!project.is_dirty() && !own.exists() && untouched());

        // Recovered, it belongs to this session.
        project.adopt_autosave(&leftover);
        assert!(!leftover.exists());
        assert_eq!(project.leftover_autosave(), None);
        assert_eq!(std::fs::read(project.autosave.clone().unwrap()).unwrap(), lost);
        project.autosave();
        assert!(project.autosave.is_none() && !own.exists());
        let _ = std::fs::remove_dir_all(dir);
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
        let Clipboard::Clip(clip, _) = &mut copied else {
            panic!("a clip was copied");
        };
        assert_eq!(*copied_media(clip), id);
    }
}
