//! The video track: imported media and the clips cut from it.
//!
//! The track is magnetic: clips sit end to end with no gaps, so deleting
//! one pulls the rest back and splitting one keeps everything in place.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::captions::Edge;

pub(crate) type MediaId = u64;
pub(crate) type ClipId = u64;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MediaAsset {
    pub id: MediaId,
    pub path: PathBuf,
    pub name: String,
    pub info: media::MediaInfo,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Clip {
    pub id: ClipId,
    pub media: MediaId,
    /// Where the clip starts in its media, in seconds.
    pub source_start: f64,
    pub duration: f64,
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
        self.clip.source_start + (time - self.start).clamp(0.0, self.clip.duration)
    }
}

/// Shortest clip a split may leave behind, in seconds.
const MIN_CLIP: f64 = 0.05;
/// Shortest clip a trim may leave, in seconds.
const MIN_TRIM: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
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

#[derive(Clone, Debug, Default)]
pub(crate) struct VideoTrack {
    media: Vec<MediaAsset>,
    clips: Vec<Clip>,
    selected: Option<ClipId>,
    /// Transitions at cuts, keyed by the clip before the cut.
    transitions: BTreeMap<ClipId, Transition>,
    next_id: u64,
}

impl VideoTrack {
    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Same media, clips and transitions, ignoring the selection.
    pub(crate) fn content_eq(&self, other: &Self) -> bool {
        self.media == other.media && self.clips == other.clips && self.transitions == other.transitions
    }

    pub(crate) fn media(&self) -> &[MediaAsset] {
        &self.media
    }

    pub(crate) fn asset(&self, id: MediaId) -> Option<&MediaAsset> {
        self.media.iter().find(|asset| asset.id == id)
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

    pub(crate) fn duration(&self) -> f64 {
        self.clips.iter().map(|clip| clip.duration).sum()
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
            source_start: left.source_start + offset,
            duration: left.duration - offset,
        };
        left.duration = offset;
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
                let delta = delta.max(-clip.source_start).min(clip.duration - MIN_TRIM);
                clip.source_start += delta;
                clip.duration -= delta;
            }
            Edge::End => {
                let longest = (media_duration - clip.source_start).max(MIN_TRIM);
                clip.duration = (clip.duration + delta).clamp(MIN_TRIM, longest);
            }
        }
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

    /// The picture size: the first clip with a picture, or 1080p.
    pub(crate) fn output_size(&self) -> (u32, u32) {
        self.placed()
            .find_map(|placed| self.asset(placed.clip.media).and_then(|asset| asset.info.video))
            .map_or((1920, 1080), |video| (video.width, video.height))
    }

    fn frame_source(&self, placed: &PlacedClip, time: f64) -> Option<FrameSource> {
        let asset = self.asset(placed.clip.media)?;
        asset.info.video?;
        Some(FrameSource {
            path: asset.path.clone(),
            time: placed.source_time(time),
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

    /// Everything audio playback needs to follow the track from `time`.
    pub(crate) fn audio_plan(&self, time: f64) -> Vec<AudioSegment> {
        self.placed()
            .filter(|placed| placed.end() > time)
            .filter_map(|placed| {
                let asset = self.asset(placed.clip.media)?;
                let skip = (time - placed.start).max(0.0);
                Some(AudioSegment {
                    path: asset.path.clone(),
                    has_audio: asset.info.has_audio,
                    source_start: placed.clip.source_start + skip,
                    duration: placed.clip.duration - skip,
                })
            })
            .collect()
    }
}

/// One stretch of the track to play, in order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AudioSegment {
    pub path: PathBuf,
    pub has_audio: bool,
    pub source_start: f64,
    pub duration: f64,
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
        assert_eq!((plan[0].source_start, plan[0].duration), (8.0, 2.0));
        assert_eq!((plan[1].source_start, plan[1].duration), (0.0, 4.0));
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
}
