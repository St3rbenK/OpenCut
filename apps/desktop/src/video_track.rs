//! The video track: imported media and the clips cut from it.
//!
//! The track is magnetic: clips sit end to end with no gaps, so deleting
//! one pulls the rest back and splitting one keeps everything in place.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::captions::Edge;

pub(crate) type MediaId = u64;
pub(crate) type ClipId = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MediaAsset {
    pub id: MediaId,
    pub path: PathBuf,
    pub name: String,
    pub info: media::MediaInfo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Clip {
    pub id: ClipId,
    pub media: MediaId,
    /// Where the clip starts in its media, in seconds.
    pub source_start: f64,
    pub duration: f64,
    /// Sound level, 1.0 as recorded.
    #[serde(default = "full_volume")]
    pub volume: f32,
    /// How the picture sits in the frame when their shapes differ.
    #[serde(default)]
    pub fit: FitMode,
    /// Playback speed: 2.0 plays twice as fast (and lasts half as long).
    #[serde(default = "normal_speed")]
    pub speed: f64,
    /// Sound fade-in and fade-out lengths, in timeline seconds.
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
}

fn full_volume() -> f32 {
    1.0
}

fn normal_speed() -> f64 {
    1.0
}

pub(crate) const MIN_SPEED: f64 = 0.25;
pub(crate) const MAX_SPEED: f64 = 4.0;
/// Longest fade, in seconds.
pub(crate) const MAX_FADE: f64 = 10.0;

/// How a clip's picture fills a frame of another shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum FitMode {
    /// All of the picture, with bars where shapes differ.
    #[default]
    Fit,
    /// The whole frame, cropping what overflows.
    Fill,
}

/// The video's shape, like CapCut's ratio menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Aspect {
    /// The first clip's own shape.
    #[default]
    Original,
    Landscape16x9,
    Portrait9x16,
    Square,
    Portrait4x5,
    Landscape4x3,
}

impl Aspect {
    pub(crate) const ALL: [Self; 6] = [
        Self::Original,
        Self::Landscape16x9,
        Self::Portrait9x16,
        Self::Square,
        Self::Portrait4x5,
        Self::Landscape4x3,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Landscape16x9 => "16:9",
            Self::Portrait9x16 => "9:16",
            Self::Square => "1:1",
            Self::Portrait4x5 => "4:5",
            Self::Landscape4x3 => "4:3",
        }
    }

    /// Where it's used, as a hint in the menu.
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Original => "Same as the first clip",
            Self::Landscape16x9 => "YouTube",
            Self::Portrait9x16 => "TikTok, Reels, Shorts",
            Self::Square => "Instagram post",
            Self::Portrait4x5 => "Instagram portrait",
            Self::Landscape4x3 => "Classic",
        }
    }

    /// The 1080p frame for this shape.
    fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::Original => None,
            Self::Landscape16x9 => Some((1920, 1080)),
            Self::Portrait9x16 => Some((1080, 1920)),
            Self::Square => Some((1080, 1080)),
            Self::Portrait4x5 => Some((1080, 1350)),
            Self::Landscape4x3 => Some((1440, 1080)),
        }
    }
}

pub(crate) type LaneId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum LaneKind {
    /// Pictures laid over the main track (picture in picture, overlays).
    Video,
    /// Sound only: music, narration, effects.
    Audio,
}

/// A clip on an extra lane, placed freely in time (gaps allowed).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LaneClip {
    pub id: ClipId,
    pub media: MediaId,
    /// Timeline seconds where it starts.
    pub start: f64,
    pub source_start: f64,
    pub duration: f64,
    pub volume: f32,
    /// Overlays only: size relative to the frame, and center (0..1).
    pub scale: f32,
    pub position: (f32, f32),
    /// Playback speed: 2.0 plays twice as fast (and lasts half as long).
    #[serde(default = "normal_speed")]
    pub speed: f64,
    /// Sound fade-in and fade-out lengths, in timeline seconds.
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
}

impl LaneClip {
    pub(crate) fn end(&self) -> f64 {
        self.start + self.duration
    }

    fn source_time(&self, time: f64) -> f64 {
        self.source_start + (time - self.start).clamp(0.0, self.duration) * self.speed
    }
}

/// An extra track. Its clips never overlap and stay sorted by start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lane {
    pub id: LaneId,
    pub kind: LaneKind,
    pub muted: bool,
    /// Lowers this track while the other tracks have sound (music under
    /// a voice).
    #[serde(default)]
    pub duck: bool,
    pub clips: Vec<LaneClip>,
}

/// A picture to lay over the main track.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Overlay {
    pub source: FrameSource,
    pub scale: f32,
    pub position: (f32, f32),
}

pub(crate) const MAX_VOLUME: f32 = 2.0;

/// What automatic captions listen to, like Kdenlive's speech-to-text
/// scope: everything as you hear it, one track, or one clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptionSource {
    All,
    Main,
    Lane(LaneId),
    Clip(ClipId),
}

/// Sound to transcribe: sources timed from `start`, covering `start..end`
/// of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TranscriptionPlan {
    pub sources: Vec<AudioSource>,
    pub start: f64,
    pub end: f64,
}

/// A clip placed on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlacedClip<'a> {
    pub clip: &'a Clip,
    /// Timeline seconds where the clip starts.
    pub start: f64,
}

impl PlacedClip<'_> {
    pub(crate) fn end(&self) -> f64 {
        self.start + self.clip.duration
    }

    /// The media time shown at timeline `time`.
    pub(crate) fn source_time(&self, time: f64) -> f64 {
        self.clip.source_start + (time - self.start).clamp(0.0, self.clip.duration) * self.clip.speed
    }
}

/// Shortest clip a split may leave behind, in seconds.
const MIN_CLIP: f64 = 0.05;
/// Shortest clip a trim may leave, in seconds.
const MIN_TRIM: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TransitionKind {
    Dissolve,
    FadeBlack,
    WipeLeft,
    SlideLeft,
}

impl TransitionKind {
    pub(crate) const ALL: [Self; 4] = [
        Self::Dissolve,
        Self::FadeBlack,
        Self::WipeLeft,
        Self::SlideLeft,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Dissolve => "Dissolve",
            Self::FadeBlack => "Fade to black",
            Self::WipeLeft => "Wipe",
            Self::SlideLeft => "Slide",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Transition {
    pub kind: TransitionKind,
    /// Seconds, centered on the cut.
    pub duration: f64,
}

pub(crate) const DEFAULT_TRANSITION: f64 = 0.6;
/// How far before a cut the outgoing side of a transition holds, in seconds:
/// under one frame even at 120 fps, but past the decoder's 1 ms tolerance.
const HOLD_BEFORE_CUT: f64 = 0.005;
pub(crate) const MAX_TRANSITION: f64 = 3.0;

/// Where a frame comes from: a time in a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameSource {
    pub path: PathBuf,
    pub time: f64,
    /// Cover the frame (cropping) instead of fitting inside it.
    pub fill: bool,
}

/// What to show at one moment of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FramePlan {
    Black,
    Single(FrameSource),
    /// Inside a transition: `from` gives way to `to` as `progress` goes 0 → 1.
    /// A side is `None` when its clip has no picture.
    Blend {
        from: Option<FrameSource>,
        to: Option<FrameSource>,
        kind: TransitionKind,
        progress: f32,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct VideoTrack {
    media: Vec<MediaAsset>,
    clips: Vec<Clip>,
    #[serde(skip)]
    selected: Option<ClipId>,
    /// Transitions at cuts, keyed by the clip before the cut.
    transitions: BTreeMap<ClipId, Transition>,
    /// Extra video and audio tracks, bottom to top.
    #[serde(default)]
    lanes: Vec<Lane>,
    /// The video's shape.
    #[serde(default)]
    aspect: Aspect,
    next_id: u64,
}

impl VideoTrack {
    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Same media, clips and transitions, ignoring the selection.
    pub(crate) fn content_eq(&self, other: &Self) -> bool {
        self.media == other.media
            && self.clips == other.clips
            && self.transitions == other.transitions
            && self.lanes == other.lanes
            && self.aspect == other.aspect
    }

    pub(crate) fn media(&self) -> &[MediaAsset] {
        &self.media
    }

    pub(crate) fn asset(&self, id: MediaId) -> Option<&MediaAsset> {
        self.media.iter().find(|asset| asset.id == id)
    }

    /// Points a media item at another file (it moved, or was relinked).
    pub(crate) fn set_media_path(&mut self, id: MediaId, path: PathBuf) {
        if let Some(asset) = self.media.iter_mut().find(|asset| asset.id == id) {
            asset.path = path;
        }
    }

    /// Relinks a media item to a new file, with that file's details.
    pub(crate) fn relink(&mut self, id: MediaId, path: PathBuf, info: media::MediaInfo) {
        if let Some(asset) = self.media.iter_mut().find(|asset| asset.id == id) {
            asset.name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            asset.path = path;
            asset.info = info;
        }
    }

    pub(crate) fn add_media(&mut self, path: PathBuf, info: media::MediaInfo) -> MediaId {
        let id = self.next_id();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.media.push(MediaAsset {
            id,
            path,
            name,
            info,
        });
        id
    }

    /// Puts the whole of a media file at the end of the track.
    pub(crate) fn append(&mut self, media: MediaId) -> Option<ClipId> {
        let duration = self.asset(media)?.info.duration;
        if duration <= 0.0 {
            return None;
        }
        let id = self.next_id();
        self.clips.push(Clip {
            id,
            media,
            source_start: 0.0,
            duration,
            volume: 1.0,
            fit: FitMode::Fit,
            speed: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
        });
        Some(id)
    }

    pub(crate) fn placed(&self) -> impl Iterator<Item = PlacedClip<'_>> {
        self.clips.iter().scan(0.0, |start, clip| {
            let placed = PlacedClip {
                clip,
                start: *start,
            };
            *start += clip.duration;
            Some(placed)
        })
    }

    /// The main track's length.
    pub(crate) fn main_duration(&self) -> f64 {
        self.clips.iter().map(|clip| clip.duration).sum()
    }

    /// Where the last thing on any track ends.
    pub(crate) fn duration(&self) -> f64 {
        self.lanes
            .iter()
            .flat_map(|lane| lane.clips.iter().map(LaneClip::end))
            .fold(self.main_duration(), f64::max)
    }

    /// The clip under timeline `time`.
    pub(crate) fn clip_at(&self, time: f64) -> Option<PlacedClip<'_>> {
        self.placed()
            .find(|placed| placed.start <= time && time < placed.end())
    }

    pub(crate) fn selected(&self) -> Option<ClipId> {
        self.selected
    }

    pub(crate) fn select(&mut self, clip: Option<ClipId>) {
        self.selected = clip;
    }

    /// Splits the clip under `time` in two. Returns the new right-hand clip.
    pub(crate) fn split_at(&mut self, time: f64) -> Option<ClipId> {
        let (index, offset) = self.placed().enumerate().find_map(|(index, placed)| {
            let offset = time - placed.start;
            (offset > MIN_CLIP && offset < placed.clip.duration - MIN_CLIP)
                .then_some((index, offset))
        })?;
        let id = self.next_id();
        let left = &mut self.clips[index];
        let right = Clip {
            id,
            media: left.media,
            source_start: left.source_start + offset * left.speed,
            duration: left.duration - offset,
            volume: left.volume,
            fit: left.fit,
            speed: left.speed,
            // The fade-in stays at the start, the fade-out at the end.
            fade_in: 0.0,
            fade_out: left.fade_out.min((left.duration - offset) / 2.0),
        };
        left.duration = offset;
        left.fade_out = 0.0;
        left.fade_in = left.fade_in.min(offset / 2.0);
        let left_id = left.id;
        self.clips.insert(index + 1, right);
        // A transition at the end of the old clip now ends the right half.
        if let Some(transition) = self.transitions.remove(&left_id) {
            self.transitions.insert(id, transition);
        }
        self.selected = Some(id);
        Some(id)
    }

    /// Removes the selected clip; later clips move back to fill the gap.
    pub(crate) fn delete_selected(&mut self) -> bool {
        let Some(selected) = self.selected.take() else {
            return false;
        };
        if let Some((lane, index)) = self.lane_position(selected) {
            self.lanes[lane].clips.remove(index);
            self.lanes.retain(|lane| !lane.clips.is_empty());
            return true;
        }
        let before = self.clips.len();
        self.clips.retain(|clip| clip.id != selected);
        self.transitions.remove(&selected);
        self.clips.len() != before
    }

    pub(crate) fn clip_index(&self, id: ClipId) -> Option<usize> {
        self.clips.iter().position(|clip| clip.id == id)
    }

    /// Moves a clip to `index` among the clips (the track stays packed).
    pub(crate) fn move_clip(&mut self, id: ClipId, index: usize) {
        let Some(from) = self.clip_index(id) else {
            return;
        };
        let clip = self.clips.remove(from);
        let index = index.min(self.clips.len());
        self.clips.insert(index, clip);
    }

    /// Where a clip dropped with its start at `time` lands, as an index
    /// among the other clips: after every clip whose middle is before the
    /// dropped clip's middle.
    pub(crate) fn drop_index(&self, id: ClipId, time: f64) -> usize {
        let duration = self
            .clips
            .iter()
            .find(|clip| clip.id == id)
            .map_or(0.0, |clip| clip.duration);
        let center = time + duration / 2.0;
        // Lay the other clips out as if the dragged one were gone.
        let mut start = 0.0;
        let mut index = 0;
        for clip in self.clips.iter().filter(|clip| clip.id != id) {
            if start + clip.duration / 2.0 < center {
                index += 1;
            }
            start += clip.duration;
        }
        index
    }

    /// Moves one edge of a clip by `delta` seconds, within its media.
    pub(crate) fn trim(&mut self, id: ClipId, edge: Edge, delta: f64) {
        let Some(index) = self.clip_index(id) else {
            return;
        };
        let media_duration = self
            .asset(self.clips[index].media)
            .map_or(f64::INFINITY, |asset| asset.info.duration);
        let clip = &mut self.clips[index];
        match edge {
            Edge::Start => {
                let delta = delta
                    .max(-clip.source_start / clip.speed)
                    .min(clip.duration - MIN_TRIM);
                clip.source_start += delta * clip.speed;
                clip.duration -= delta;
            }
            Edge::End => {
                let longest = ((media_duration - clip.source_start) / clip.speed).max(MIN_TRIM);
                clip.duration = (clip.duration + delta).clamp(MIN_TRIM, longest);
            }
        }
        clip.fade_in = clip.fade_in.min(clip.duration / 2.0);
        clip.fade_out = clip.fade_out.min(clip.duration / 2.0);
    }

    /// The transition after `clip`, if it has one and a clip follows it.
    pub(crate) fn transition_after(&self, clip: ClipId) -> Option<Transition> {
        let index = self.clip_index(clip)?;
        if index + 1 < self.clips.len() {
            self.transitions.get(&clip).copied()
        } else {
            None
        }
    }

    pub(crate) fn set_transition(&mut self, clip: ClipId, transition: Option<Transition>) {
        match transition {
            Some(transition) => {
                let duration = transition.duration.clamp(0.1, MAX_TRANSITION);
                self.transitions.insert(clip, Transition { duration, ..transition });
            }
            None => {
                self.transitions.remove(&clip);
            }
        }
    }

    pub(crate) fn aspect(&self) -> Aspect {
        self.aspect
    }

    pub(crate) fn set_aspect(&mut self, aspect: Aspect) {
        self.aspect = aspect;
    }

    pub(crate) fn set_fit(&mut self, clip: ClipId, fit: FitMode) {
        if let Some(clip) = self.clips.iter_mut().find(|c| c.id == clip) {
            clip.fit = fit;
        }
    }

    /// The first picture's frame rate, or 30.
    pub(crate) fn frame_rate(&self) -> f64 {
        let main = self.clips.iter().map(|clip| clip.media);
        let lanes = self.lanes.iter().flat_map(|lane| lane.clips.iter().map(|clip| clip.media));
        main.chain(lanes)
            .find_map(|media| self.asset(media).and_then(|asset| asset.info.video))
            .map_or(30.0, |video| video.frame_rate)
    }

    /// The frame size at 1080p-class resolution: the chosen shape, or the
    /// first clip with a picture, or 1080p.
    pub(crate) fn output_size(&self) -> (u32, u32) {
        if let Some(size) = self.aspect.size() {
            return size;
        }
        let main = self.clips.iter().map(|clip| clip.media);
        let lanes = self.lanes.iter().flat_map(|lane| lane.clips.iter().map(|clip| clip.media));
        main.chain(lanes)
            .find_map(|media| self.asset(media).and_then(|asset| asset.info.video))
            .map_or((1920, 1080), |video| (video.width, video.height))
    }

    fn frame_source(&self, placed: &PlacedClip, time: f64) -> Option<FrameSource> {
        let asset = self.asset(placed.clip.media)?;
        asset.info.video?;
        Some(FrameSource {
            path: asset.path.clone(),
            time: placed.source_time(time),
            fill: placed.clip.fit == FitMode::Fill,
        })
    }

    /// What to show at timeline `time`. A transition holds the outgoing
    /// clip's last frame and the incoming clip's first frame past the cut,
    /// so it never needs media beyond the clips' edges.
    pub(crate) fn frame_plan(&self, time: f64) -> FramePlan {
        let placed: Vec<PlacedClip> = self.placed().collect();
        for pair in placed.windows(2) {
            let (from, to) = (&pair[0], &pair[1]);
            let Some(transition) = self.transitions.get(&from.clip.id) else {
                continue;
            };
            let duration = transition
                .duration
                .min(from.clip.duration)
                .min(to.clip.duration);
            let cut = to.start;
            let begin = cut - duration / 2.0;
            if duration > 0.0 && time >= begin && time < cut + duration / 2.0 {
                return FramePlan::Blend {
                    // Just inside the outgoing clip: its last frame, never the
                    // frame at the cut itself, which belongs to what was cut away.
                    from: self.frame_source(from, time.min(cut - HOLD_BEFORE_CUT)),
                    to: self.frame_source(to, time.max(cut)),
                    kind: transition.kind,
                    progress: ((time - begin) / duration) as f32,
                };
            }
        }
        match self.clip_at(time) {
            Some(placed) => self
                .frame_source(&placed, time)
                .map_or(FramePlan::Black, FramePlan::Single),
            None => FramePlan::Black,
        }
    }

    pub(crate) fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    /// Lane and index of a lane clip.
    fn lane_position(&self, id: ClipId) -> Option<(usize, usize)> {
        self.lanes.iter().enumerate().find_map(|(lane, l)| {
            l.clips.iter().position(|clip| clip.id == id).map(|index| (lane, index))
        })
    }

    pub(crate) fn lane_clip(&self, id: ClipId) -> Option<(&Lane, &LaneClip)> {
        let (lane, index) = self.lane_position(id)?;
        Some((&self.lanes[lane], &self.lanes[lane].clips[index]))
    }

    /// Puts a whole media file on a lane of `kind` at `start`: the first
    /// lane where it fits, or a new one on top. Selects it.
    pub(crate) fn add_to_lane(&mut self, kind: LaneKind, media: MediaId, start: f64) -> Option<ClipId> {
        let duration = self.asset(media)?.info.duration;
        if duration <= 0.0 {
            return None;
        }
        let start = start.max(0.0);
        let end = start + duration;
        let free = |lane: &Lane| {
            lane.kind == kind
                && lane
                    .clips
                    .iter()
                    .all(|clip| clip.end() <= start + 1e-9 || clip.start >= end - 1e-9)
        };
        let lane = match self.lanes.iter().position(free) {
            Some(lane) => lane,
            None => {
                let id = self.next_id();
                self.lanes.push(Lane {
                    id,
                    kind,
                    muted: false,
                    duck: false,
                    clips: Vec::new(),
                });
                self.lanes.len() - 1
            }
        };
        let id = self.next_id();
        let clips = &mut self.lanes[lane].clips;
        clips.push(LaneClip {
            id,
            media,
            start,
            source_start: 0.0,
            duration,
            volume: 1.0,
            scale: 1.0,
            position: (0.5, 0.5),
            speed: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
        });
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        self.selected = Some(id);
        Some(id)
    }

    /// The room a lane clip has: from the previous clip's end to the next
    /// clip's start.
    fn room(&self, lane: usize, index: usize) -> (f64, f64) {
        let clips = &self.lanes[lane].clips;
        let before = if index > 0 { clips[index - 1].end() } else { 0.0 };
        let after = clips.get(index + 1).map_or(f64::INFINITY, |clip| clip.start);
        (before, after)
    }

    /// Moves a lane clip to start at `start`, stopping at its neighbors.
    pub(crate) fn move_lane_clip(&mut self, id: ClipId, start: f64) {
        let Some((lane, index)) = self.lane_position(id) else {
            return;
        };
        let (before, after) = self.room(lane, index);
        let clip = &mut self.lanes[lane].clips[index];
        let latest = (after - clip.duration).max(before);
        clip.start = start.clamp(before, latest);
    }

    /// Moves one edge of a lane clip, within its media and its neighbors.
    pub(crate) fn trim_lane_clip(&mut self, id: ClipId, edge: Edge, delta: f64) {
        let Some((lane, index)) = self.lane_position(id) else {
            return;
        };
        let (before, after) = self.room(lane, index);
        let media_duration = self
            .asset(self.lanes[lane].clips[index].media)
            .map_or(f64::INFINITY, |asset| asset.info.duration);
        let clip = &mut self.lanes[lane].clips[index];
        match edge {
            Edge::Start => {
                let delta = delta
                    .max(-clip.source_start / clip.speed)
                    .max(before - clip.start)
                    .min(clip.duration - MIN_TRIM);
                clip.start += delta;
                clip.source_start += delta * clip.speed;
                clip.duration -= delta;
            }
            Edge::End => {
                let longest = ((media_duration - clip.source_start) / clip.speed)
                    .min(after - clip.start)
                    .max(MIN_TRIM);
                clip.duration = (clip.duration + delta).clamp(MIN_TRIM, longest);
            }
        }
        clip.fade_in = clip.fade_in.min(clip.duration / 2.0);
        clip.fade_out = clip.fade_out.min(clip.duration / 2.0);
    }

    /// Splits the lane clip `id` at `time`. Returns the new right half.
    pub(crate) fn split_lane_clip(&mut self, id: ClipId, time: f64) -> Option<ClipId> {
        let (lane, index) = self.lane_position(id)?;
        let clip = self.lanes[lane].clips[index].clone();
        let offset = time - clip.start;
        if offset <= MIN_CLIP || offset >= clip.duration - MIN_CLIP {
            return None;
        }
        let right_id = self.next_id();
        let clips = &mut self.lanes[lane].clips;
        clips[index].duration = offset;
        clips[index].fade_out = 0.0;
        clips[index].fade_in = clip.fade_in.min(offset / 2.0);
        let rest = clip.duration - offset;
        clips.insert(
            index + 1,
            LaneClip {
                id: right_id,
                start: clip.start + offset,
                source_start: clip.source_start + offset * clip.speed,
                duration: rest,
                fade_in: 0.0,
                fade_out: clip.fade_out.min(rest / 2.0),
                ..clip
            },
        );
        self.selected = Some(right_id);
        Some(right_id)
    }

    /// The lane clip under `time` that is selected, if any.
    pub(crate) fn selected_lane_clip_at(&self, time: f64) -> Option<ClipId> {
        let (_, clip) = self.lane_clip(self.selected?)?;
        (clip.start < time && time < clip.end()).then_some(clip.id)
    }

    /// The speed and fades of any clip: (speed, fade in, fade out, length).
    pub(crate) fn timing(&self, id: ClipId) -> Option<(f64, f64, f64, f64)> {
        if let Some((_, c)) = self.lane_clip(id) {
            return Some((c.speed, c.fade_in, c.fade_out, c.duration));
        }
        self.clips
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.speed, c.fade_in, c.fade_out, c.duration))
    }

    /// Changes a clip's speed, keeping the same stretch of media: it gets
    /// shorter when faster. On a lane it stops at the next clip.
    pub(crate) fn set_speed(&mut self, id: ClipId, speed: f64) {
        let speed = speed.clamp(MIN_SPEED, MAX_SPEED);
        if let Some((lane, index)) = self.lane_position(id) {
            let (_, after) = self.room(lane, index);
            let clip = &mut self.lanes[lane].clips[index];
            let span = clip.duration * clip.speed;
            clip.speed = speed;
            clip.duration = (span / speed).min(after - clip.start).max(MIN_TRIM);
            clip.fade_in = clip.fade_in.min(clip.duration / 2.0);
            clip.fade_out = clip.fade_out.min(clip.duration / 2.0);
        } else if let Some(clip) = self.clips.iter_mut().find(|c| c.id == id) {
            let span = clip.duration * clip.speed;
            clip.speed = speed;
            clip.duration = (span / speed).max(MIN_TRIM);
            clip.fade_in = clip.fade_in.min(clip.duration / 2.0);
            clip.fade_out = clip.fade_out.min(clip.duration / 2.0);
        }
    }

    /// Sets a clip's sound fades, each at most half the clip.
    pub(crate) fn set_fades(&mut self, id: ClipId, fade_in: f64, fade_out: f64) {
        let fit = |duration: f64, fade: f64| fade.clamp(0.0, (duration / 2.0).min(MAX_FADE));
        if let Some((lane, index)) = self.lane_position(id) {
            let clip = &mut self.lanes[lane].clips[index];
            clip.fade_in = fit(clip.duration, fade_in);
            clip.fade_out = fit(clip.duration, fade_out);
        } else if let Some(clip) = self.clips.iter_mut().find(|c| c.id == id) {
            clip.fade_in = fit(clip.duration, fade_in);
            clip.fade_out = fit(clip.duration, fade_out);
        }
    }

    pub(crate) fn set_lane_duck(&mut self, lane: LaneId, duck: bool) {
        if let Some(lane) = self.lanes.iter_mut().find(|l| l.id == lane) {
            lane.duck = duck;
        }
    }

    pub(crate) fn set_volume(&mut self, id: ClipId, volume: f32) {
        let volume = volume.clamp(0.0, MAX_VOLUME);
        if let Some((lane, index)) = self.lane_position(id) {
            self.lanes[lane].clips[index].volume = volume;
        } else if let Some(clip) = self.clips.iter_mut().find(|clip| clip.id == id) {
            clip.volume = volume;
        }
    }

    pub(crate) fn set_overlay_layout(&mut self, id: ClipId, scale: f32, position: (f32, f32)) {
        if let Some((lane, index)) = self.lane_position(id) {
            let clip = &mut self.lanes[lane].clips[index];
            clip.scale = scale.clamp(0.1, 1.0);
            clip.position = (position.0.clamp(0.0, 1.0), position.1.clamp(0.0, 1.0));
        }
    }

    pub(crate) fn toggle_lane_mute(&mut self, lane: LaneId) {
        if let Some(lane) = self.lanes.iter_mut().find(|l| l.id == lane) {
            lane.muted = !lane.muted;
        }
    }

    /// Pictures from video lanes at `time`, bottom lane first.
    pub(crate) fn overlays(&self, time: f64) -> Vec<Overlay> {
        self.lanes
            .iter()
            .filter(|lane| lane.kind == LaneKind::Video)
            .filter_map(|lane| {
                let clip = lane.clips.iter().find(|clip| clip.start <= time && time < clip.end())?;
                let asset = self.asset(clip.media)?;
                asset.info.video?;
                Some(Overlay {
                    source: FrameSource {
                        path: asset.path.clone(),
                        time: clip.source_time(time),
                        fill: false,
                    },
                    scale: clip.scale,
                    position: clip.position,
                })
            })
            .collect()
    }

    /// The sound of `source` for transcription. A chosen track or clip is
    /// heard at full volume even if muted, since it was picked on purpose;
    /// `All` is the mix as it plays. `None` when it has no sound.
    pub(crate) fn transcription_plan(&self, source: CaptionSource) -> Option<TranscriptionPlan> {
        let pieces: Vec<Piece> = match source {
            CaptionSource::All => {
                let end = self.duration();
                let sources = self.audio_plan(0.0);
                return sources
                    .iter()
                    .any(|source| source.has_audio)
                    .then_some(TranscriptionPlan { sources, start: 0.0, end });
            }
            CaptionSource::Main => self.placed().map(|p| Piece::main(&p)).collect(),
            CaptionSource::Lane(lane) => {
                let lane = self.lanes.iter().find(|l| l.id == lane)?;
                lane.clips.iter().map(|c| Piece::lane(c, lane)).collect()
            }
            CaptionSource::Clip(id) => {
                if let Some((lane, clip)) = self.lane_clip(id) {
                    vec![Piece::lane(clip, lane)]
                } else {
                    vec![Piece::main(&self.placed().find(|p| p.clip.id == id)?)]
                }
            }
        };
        let start = pieces.iter().map(|p| p.start).fold(f64::INFINITY, f64::min);
        let end = pieces.iter().map(|p| p.start + p.duration).fold(0.0, f64::max);
        let sources: Vec<AudioSource> = pieces
            .into_iter()
            .filter_map(|piece| {
                // Heard plainly: no fades, ducking or volume.
                let piece = Piece {
                    volume: 1.0,
                    fade_in: 0.0,
                    fade_out: 0.0,
                    duck: false,
                    ..piece
                };
                self.source(&piece, start, true)
            })
            .collect();
        sources
            .iter()
            .any(|source| source.has_audio)
            .then_some(TranscriptionPlan { sources, start, end })
    }

    /// `piece` as a sound to mix from timeline `time` on, or `None` if it
    /// is over by then. `heard` ignores the volume when deciding if it has
    /// sound (transcription listens to muted clips).
    fn source(&self, piece: &Piece, time: f64, heard: bool) -> Option<AudioSource> {
        if piece.start + piece.duration <= time {
            return None;
        }
        let asset = self.asset(piece.media)?;
        let skip = (time - piece.start).max(0.0);
        Some(AudioSource {
            path: asset.path.clone(),
            has_audio: asset.info.has_audio && (heard || piece.volume > 0.0),
            start: (piece.start - time).max(0.0),
            source_start: piece.source_start + skip * piece.speed,
            duration: piece.duration - skip,
            volume: piece.volume,
            speed: piece.speed,
            fade_in: piece.fade_in,
            fade_out: piece.fade_out,
            clip_offset: skip,
            clip_length: piece.duration,
            duck: piece.duck,
        })
    }

    /// Every sound to mix from timeline `time` on: the main track, then
    /// the lanes. Starts are measured from `time`.
    pub(crate) fn audio_plan(&self, time: f64) -> Vec<AudioSource> {
        let main = self.placed().map(|placed| Piece::main(&placed));
        let lanes = self
            .lanes
            .iter()
            .filter(|lane| !lane.muted)
            .flat_map(|lane| lane.clips.iter().map(move |clip| Piece::lane(clip, lane)));
        main.chain(lanes)
            .collect::<Vec<_>>()
            .iter()
            .filter_map(|piece| self.source(piece, time, false))
            .collect()
    }
}

/// A clip's sound, wherever it sits.
struct Piece {
    media: MediaId,
    start: f64,
    source_start: f64,
    duration: f64,
    volume: f32,
    speed: f64,
    fade_in: f64,
    fade_out: f64,
    duck: bool,
}

impl Piece {
    fn main(placed: &PlacedClip) -> Self {
        let clip = placed.clip;
        Self {
            media: clip.media,
            start: placed.start,
            source_start: clip.source_start,
            duration: clip.duration,
            volume: clip.volume,
            speed: clip.speed,
            fade_in: clip.fade_in,
            fade_out: clip.fade_out,
            duck: false,
        }
    }

    fn lane(clip: &LaneClip, lane: &Lane) -> Self {
        Self {
            media: clip.media,
            start: clip.start,
            source_start: clip.source_start,
            duration: clip.duration,
            volume: clip.volume,
            speed: clip.speed,
            fade_in: clip.fade_in,
            fade_out: clip.fade_out,
            duck: lane.duck,
        }
    }
}

/// One sound to mix: a stretch of a file placed in time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AudioSource {
    pub path: PathBuf,
    /// False for a clip without sound (or muted): it only keeps time.
    pub has_audio: bool,
    /// Seconds from the start of playback.
    pub start: f64,
    pub source_start: f64,
    /// Timeline seconds it plays for, from `start`.
    pub duration: f64,
    pub volume: f32,
    /// Media seconds per timeline second.
    pub speed: f64,
    /// Fades, in timeline seconds, measured on the whole clip.
    pub fade_in: f64,
    pub fade_out: f64,
    /// How far into its clip this source begins (playback started midway),
    /// and the clip's whole length: where the fades fall.
    pub clip_offset: f64,
    pub clip_length: f64,
    /// Lowered while the other sources have sound.
    pub duck: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(duration: f64) -> media::MediaInfo {
        media::MediaInfo {
            duration,
            video: None,
            has_audio: true,
        }
    }

    fn track() -> (VideoTrack, MediaId, MediaId) {
        let mut track = VideoTrack::default();
        let a = track.add_media("a.mp4".into(), info(10.0));
        let b = track.add_media("b.mp4".into(), info(4.0));
        track.append(a);
        track.append(b);
        (track, a, b)
    }

    #[test]
    fn clips_sit_end_to_end() {
        let (track, _, b) = track();
        assert_eq!(track.duration(), 14.0);
        let at = track.clip_at(12.0).unwrap();
        assert_eq!(at.clip.media, b);
        assert_eq!(at.start, 10.0);
        assert_eq!(at.source_time(12.0), 2.0);
        assert!(track.clip_at(14.0).is_none());
    }

    #[test]
    fn split_keeps_the_picture_in_place() {
        let (mut track, a, _) = track();
        let right = track.split_at(3.0).unwrap();
        assert_eq!(track.duration(), 14.0);
        let placed: Vec<_> = track.placed().map(|p| (p.start, p.clip.duration)).collect();
        assert_eq!(placed, [(0.0, 3.0), (3.0, 7.0), (10.0, 4.0)]);
        let at = track.clip_at(5.0).unwrap();
        assert_eq!((at.clip.id, at.clip.media), (right, a));
        assert_eq!(at.source_time(5.0), 5.0);
        // Too close to an edge.
        assert!(track.split_at(3.01).is_none());
    }

    #[test]
    fn delete_ripples_later_clips_back() {
        let (mut track, _, b) = track();
        track.split_at(3.0);
        assert!(track.delete_selected());
        assert_eq!(track.duration(), 7.0);
        assert_eq!(track.clip_at(4.0).unwrap().clip.media, b);
        assert!(!track.delete_selected());
    }

    #[test]
    fn audio_plan_starts_mid_clip() {
        let (track, _, _) = track();
        let plan = track.audio_plan(8.0);
        assert_eq!(plan.len(), 2);
        assert_eq!((plan[0].start, plan[0].source_start, plan[0].duration), (0.0, 8.0, 2.0));
        assert_eq!((plan[1].start, plan[1].source_start, plan[1].duration), (2.0, 0.0, 4.0));
    }

    #[test]
    fn reorder_by_dropping() {
        let (mut track, a, b) = track();
        let clip_b = track.clip_at(12.0).unwrap().clip.id;
        // Drop b near the start: it goes first.
        let index = track.drop_index(clip_b, 0.5);
        assert_eq!(index, 0);
        track.move_clip(clip_b, index);
        let order: Vec<_> = track.placed().map(|p| p.clip.media).collect();
        assert_eq!(order, [b, a]);
        assert_eq!(track.duration(), 14.0);
    }

    #[test]
    fn trimming_stays_inside_the_media() {
        let (mut track, _, _) = track();
        let first = track.clip_at(0.0).unwrap().clip.id;
        track.trim(first, Edge::Start, 2.0);
        let clip = track.clip_at(0.0).unwrap().clip.clone();
        assert_eq!((clip.source_start, clip.duration), (2.0, 8.0));
        track.trim(first, Edge::Start, -5.0);
        let clip = track.clip_at(0.0).unwrap().clip.clone();
        assert_eq!((clip.source_start, clip.duration), (0.0, 10.0));
        track.trim(first, Edge::End, 5.0);
        assert_eq!(track.clip_at(0.0).unwrap().clip.duration, 10.0);
        track.trim(first, Edge::End, -100.0);
        assert!((track.clip_at(0.0).unwrap().clip.duration - MIN_TRIM).abs() < 1e-9);
    }

    fn with_video(duration: f64) -> media::MediaInfo {
        media::MediaInfo {
            duration,
            video: Some(media::VideoInfo {
                width: 640,
                height: 360,
                frame_rate: 30.0,
            }),
            has_audio: false,
        }
    }

    #[test]
    fn transitions_blend_across_the_cut() {
        let mut track = VideoTrack::default();
        let a = track.add_media("a.mp4".into(), with_video(4.0));
        let b = track.add_media("b.mp4".into(), with_video(4.0));
        let first = track.append(a).unwrap();
        track.append(b);
        assert!(matches!(track.frame_plan(3.9), FramePlan::Single(_)));
        track.set_transition(
            first,
            Some(Transition {
                kind: TransitionKind::Dissolve,
                duration: 1.0,
            }),
        );
        assert_eq!(track.duration(), 8.0, "transitions don't change the length");

        let FramePlan::Blend { from, to, progress, .. } = track.frame_plan(3.75) else {
            panic!("expected a blend");
        };
        assert!((progress - 0.25).abs() < 1e-6);
        let (from, to) = (from.unwrap(), to.unwrap());
        assert_eq!((from.path.to_str(), to.path.to_str()), (Some("a.mp4"), Some("b.mp4")));
        assert!((from.time - 3.75).abs() < 1e-9);
        assert_eq!(to.time, 0.0, "the incoming clip holds its first frame");

        let FramePlan::Blend { from, to, progress, .. } = track.frame_plan(4.25) else {
            panic!("expected a blend");
        };
        assert!((progress - 0.75).abs() < 1e-6);
        let held = from.unwrap().time;
        assert!(held > 3.99 && held <= 4.0 - HOLD_BEFORE_CUT, "the outgoing clip holds its last frame: {held}");
        assert!((to.unwrap().time - 0.25).abs() < 1e-9);
        assert!(matches!(track.frame_plan(4.6), FramePlan::Single(_)));

        // The last clip's transition has nothing to lead into.
        let last = track.clip_at(5.0).unwrap().clip.id;
        track.set_transition(last, Some(Transition { kind: TransitionKind::WipeLeft, duration: 1.0 }));
        assert!(track.transition_after(last).is_none());
    }

    #[test]
    fn split_moves_the_transition_to_the_right_half() {
        let mut track = VideoTrack::default();
        let a = track.add_media("a.mp4".into(), with_video(4.0));
        let b = track.add_media("b.mp4".into(), with_video(4.0));
        let first = track.append(a).unwrap();
        track.append(b);
        let fade = Transition { kind: TransitionKind::FadeBlack, duration: 0.5 };
        track.set_transition(first, Some(fade));
        let right = track.split_at(2.0).unwrap();
        assert_eq!(track.transition_after(first), None);
        assert_eq!(track.transition_after(right), Some(fade));
    }

    #[test]
    fn overlapping_adds_open_new_lanes() {
        let (mut track, a, b) = track();
        let music = track.add_to_lane(LaneKind::Audio, b, 1.0).unwrap();
        let second = track.add_to_lane(LaneKind::Audio, b, 6.0).unwrap();
        assert_eq!(track.lanes().len(), 1, "6..10 fits after 1..5 on the same lane");
        track.add_to_lane(LaneKind::Audio, a, 2.0).unwrap();
        assert_eq!(track.lanes().len(), 2, "an overlap opens a new lane");
        track.add_to_lane(LaneKind::Video, b, 0.0).unwrap();
        assert_eq!(track.lanes().len(), 3, "kinds don't share lanes");
        assert_eq!(track.duration(), 14.0);
        let _ = (music, second);
    }

    #[test]
    fn lane_clips_stop_at_their_neighbors() {
        let (mut track, _, b) = track();
        let first = track.add_to_lane(LaneKind::Audio, b, 0.0).unwrap();
        let second = track.add_to_lane(LaneKind::Audio, b, 10.0).unwrap();
        track.move_lane_clip(first, 8.0);
        assert_eq!(track.lane_clip(first).unwrap().1.start, 6.0, "stops against the next clip");
        track.move_lane_clip(second, 0.0);
        assert_eq!(track.lane_clip(second).unwrap().1.start, 10.0, "stops against the previous clip");
        track.trim_lane_clip(second, Edge::End, 10.0);
        assert_eq!(track.lane_clip(second).unwrap().1.duration, 4.0, "within its media");
        track.trim_lane_clip(second, Edge::Start, -10.0);
        let (_, clip) = track.lane_clip(second).unwrap();
        assert_eq!((clip.start, clip.source_start), (10.0, 0.0), "the media has nothing before 0");
        let right = track.split_lane_clip(second, 12.0).unwrap();
        assert_eq!(track.lane_clip(right).unwrap().1.source_start, 2.0);
        track.select(Some(right));
        track.delete_selected();
        assert!(track.lane_clip(right).is_none());
    }

    #[test]
    fn audio_plan_mixes_every_track() {
        let (mut track, _, b) = track();
        let music = track.add_to_lane(LaneKind::Audio, b, 3.0).unwrap();
        track.set_volume(music, 0.3);
        let plan = track.audio_plan(4.0);
        let lane = plan.iter().find(|s| (s.volume - 0.3).abs() < 1e-6).unwrap();
        assert_eq!((lane.start, lane.source_start, lane.duration), (0.0, 1.0, 3.0));
        let lane_id = track.lanes()[0].id;
        track.toggle_lane_mute(lane_id);
        assert!(track.audio_plan(4.0).iter().all(|s| (s.volume - 0.3).abs() > 1e-6));
    }

    #[test]
    fn overlays_come_from_video_lanes() {
        let mut track = VideoTrack::default();
        let a = track.add_media("a.mp4".into(), with_video(4.0));
        track.append(a);
        let pip = track.add_to_lane(LaneKind::Video, a, 1.0).unwrap();
        track.set_overlay_layout(pip, 0.4, (0.8, 0.2));
        assert!(track.overlays(0.5).is_empty());
        let overlays = track.overlays(2.0);
        assert_eq!(overlays.len(), 1);
        assert_eq!((overlays[0].scale, overlays[0].position), (0.4, (0.8, 0.2)));
        assert_eq!(overlays[0].source.time, 1.0);
    }

    #[test]
    fn transcription_can_listen_to_one_track_or_clip() {
        let (mut track, a, b) = track();
        let music = track.add_to_lane(LaneKind::Audio, b, 3.0).unwrap();
        let lane = track.lanes()[0].id;
        track.set_volume(music, 0.2);
        track.toggle_lane_mute(lane);

        // All: what you hear, so the muted lane is left out.
        let all = track.transcription_plan(CaptionSource::All).unwrap();
        assert_eq!((all.start, all.end, all.sources.len()), (0.0, 14.0, 2));

        // One lane: heard at full volume despite the mute, timed from its start.
        let plan = track.transcription_plan(CaptionSource::Lane(lane)).unwrap();
        assert_eq!((plan.start, plan.end), (3.0, 7.0));
        assert_eq!(plan.sources.len(), 1);
        assert_eq!((plan.sources[0].start, plan.sources[0].volume), (0.0, 1.0));

        // One main-track clip.
        let second = track.clip_at(12.0).unwrap().clip.id;
        let plan = track.transcription_plan(CaptionSource::Clip(second)).unwrap();
        assert_eq!((plan.start, plan.end), (10.0, 14.0));
        assert_eq!(plan.sources[0].source_start, 0.0);

        let main = track.transcription_plan(CaptionSource::Main).unwrap();
        assert_eq!((main.start, main.end, main.sources.len()), (0.0, 14.0, 2));
        assert!(track.transcription_plan(CaptionSource::Lane(9999)).is_none());
        let _ = a;
    }

    #[test]
    fn the_format_sets_the_frame() {
        let mut track = VideoTrack::default();
        let a = track.add_media("a.mp4".into(), with_video(4.0));
        let clip = track.append(a).unwrap();
        assert_eq!(track.output_size(), (640, 360), "original: the first clip's size");
        track.set_aspect(Aspect::Portrait9x16);
        assert_eq!(track.output_size(), (1080, 1920));
        track.set_fit(clip, FitMode::Fill);
        let FramePlan::Single(source) = track.frame_plan(1.0) else { panic!() };
        assert!(source.fill);
        // A split keeps how the halves fill the frame.
        let right = track.split_at(2.0).unwrap();
        let FramePlan::Single(source) = track.frame_plan(3.0) else { panic!() };
        assert!(source.fill);
        let _ = right;
    }

    #[test]
    fn speed_changes_length_but_not_the_media_used() {
        let (mut track, a, b) = track();
        let first = track.clip_at(0.0).unwrap().clip.id;
        track.set_speed(first, 2.0);
        assert_eq!(track.duration(), 5.0 + 4.0, "10 s of media at 2× takes 5 s");
        // Halfway through the clip is 5 s into the media.
        let at = track.clip_at(2.5).unwrap();
        assert_eq!((at.clip.media, at.source_time(2.5)), (a, 5.0));
        // Splitting keeps the media where it was.
        let right = track.split_at(2.5).unwrap();
        let right_clip = track.placed().find(|p| p.clip.id == right).unwrap();
        assert_eq!((right_clip.clip.source_start, right_clip.clip.speed), (5.0, 2.0));
        // Trimming can't reach past the media's end at this speed.
        track.trim(right, Edge::End, 100.0);
        let right_clip = track.placed().find(|p| p.clip.id == right).unwrap();
        assert_eq!(right_clip.clip.duration, 2.5);
        // Speed limits.
        track.set_speed(first, 100.0);
        assert_eq!(track.timing(first).unwrap().0, MAX_SPEED);
        let _ = b;
    }

    #[test]
    fn a_slower_lane_clip_stops_at_its_neighbor() {
        let (mut track, _, b) = track();
        let first = track.add_to_lane(LaneKind::Audio, b, 0.0).unwrap();
        track.add_to_lane(LaneKind::Audio, b, 6.0).unwrap();
        track.set_speed(first, 0.5); // would be 8 s, but the next starts at 6
        assert_eq!(track.lane_clip(first).unwrap().1.duration, 6.0);
    }

    #[test]
    fn fades_stay_within_the_clip_and_reach_the_mix() {
        let (mut track, _, _) = track();
        let first = track.clip_at(0.0).unwrap().clip.id;
        track.set_fades(first, 1.0, 20.0);
        let (_, fade_in, fade_out, _) = track.timing(first).unwrap();
        assert_eq!((fade_in, fade_out), (1.0, 5.0), "at most half the clip");
        // Starting playback mid-clip still knows where the fades fall.
        let plan = track.audio_plan(3.0);
        assert_eq!((plan[0].clip_offset, plan[0].clip_length, plan[0].fade_in), (3.0, 10.0, 1.0));
        // A split leaves the fade-in on the left and the fade-out on the right.
        let right = track.split_at(4.0).unwrap();
        assert_eq!(track.timing(first).unwrap().1..track.timing(first).unwrap().2, 1.0..0.0);
        assert_eq!(track.timing(right).unwrap().2, 3.0, "6 s right half: at most 3 s");
    }
}
