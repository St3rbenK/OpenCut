//! The video track: imported media and the clips cut from it.
//!
//! The track is magnetic: clips sit end to end with no gaps, so deleting
//! one pulls the rest back and splitting one keeps everything in place.

use std::path::PathBuf;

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

#[derive(Clone, Debug, Default)]
pub(crate) struct VideoTrack {
    media: Vec<MediaAsset>,
    clips: Vec<Clip>,
    selected: Option<ClipId>,
    next_id: u64,
}

impl VideoTrack {
    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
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
        self.clips.insert(index + 1, right);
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
        self.clips.len() != before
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
}
