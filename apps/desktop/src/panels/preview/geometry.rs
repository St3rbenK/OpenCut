//! Where things are in the frame: boxes that may be turned, in pixels of
//! the project's frame, and what dragging them settles on.

use crate::look::Look;
use crate::video_track::{ClipId, FitMode, LaneKind, VideoTrack};
use editor::mask::{Mask, MaskShape};

pub(super) type Spot = (f32, f32);

/// A rectangle turned around its center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub center: Spot,
    pub size: Spot,
    /// Degrees clockwise.
    pub rotation: f32,
}

impl Area {
    /// A point measured from the center, turned back.
    pub fn local(&self, spot: Spot) -> Spot {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (x, y) = (spot.0 - self.center.0, spot.1 - self.center.1);
        (x * cos + y * sin, y * cos - x * sin)
    }

    /// The other way: a point of the box, in the frame.
    pub fn spot(&self, local: Spot) -> Spot {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        (self.center.0 + local.0 * cos - local.1 * sin, self.center.1 + local.0 * sin + local.1 * cos)
    }

    /// Top left, top right, bottom right, bottom left, before turning.
    pub fn corners(&self) -> [Spot; 4] {
        let (w, h) = (self.size.0 / 2.0, self.size.1 / 2.0);
        [(-w, -h), (w, -h), (w, h), (-w, h)].map(|corner| self.spot(corner))
    }

    pub fn contains(&self, spot: Spot, slop: f32) -> bool {
        let (x, y) = self.local(spot);
        x.abs() <= self.size.0 / 2.0 + slop && y.abs() <= self.size.1 / 2.0 + slop
    }

    /// How far it reaches from its center, across and down.
    pub fn reach(&self) -> Spot {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (w, h) = (self.size.0 / 2.0, self.size.1 / 2.0);
        ((w * cos).abs() + (h * sin).abs(), (w * sin).abs() + (h * cos).abs())
    }

    pub fn surface(&self) -> f32 {
        self.size.0 * self.size.1
    }
}

/// Where a clip's picture sits with this look, as the engine places it.
pub(super) fn picture_area(video: &VideoTrack, id: ClipId, look: &Look) -> Option<Area> {
    let lane = video.lane_clip(id);
    let main = video.placed().find(|placed| placed.clip.id == id).map(|placed| placed.clip);
    let media = lane.map(|(_, clip)| clip.media).or(main.map(|clip| clip.media))?;
    let shape = video.asset(media)?.info.video?;
    let (width, height) = video.output_size();
    let frame = (width as f32, height as f32);
    let kept = look.crop.kept();
    let whole = (shape.width.max(1) as f32 * kept.0, shape.height.max(1) as f32 * kept.1);
    let (across, down) = (frame.0 / whole.0, frame.1 / whole.1);
    let fill = main.is_some_and(|clip| clip.fit == FitMode::Fill);
    let scale = if fill { across.max(down) } else { across.min(down) };
    let mut size = (whole.0 * scale, whole.1 * scale);
    let mut center = (frame.0 / 2.0, frame.1 / 2.0);
    if let Some((_, clip)) = lane {
        // Overlays rest inside the frame.
        let along = |size: f32, frame: f32, position: f32| {
            let size = (size * clip.scale).min(frame);
            (size, (position * frame).clamp(size / 2.0, frame - size / 2.0))
        };
        (size.0, center.0) = along(size.0, frame.0, clip.position.0);
        (size.1, center.1) = along(size.1, frame.1, clip.position.1);
    }
    Some(Area {
        center: (center.0 + look.offset.0 * frame.0, center.1 + look.offset.1 * frame.1),
        size: (size.0 * look.zoom, size.1 * look.zoom),
        rotation: look.rotation,
    })
}

/// The clips with a picture in the frame now, lowest first.
pub(super) fn clips_shown(video: &VideoTrack, time: f64) -> Vec<ClipId> {
    let pictured = |media| video.asset(media).is_some_and(|asset| asset.info.video.is_some());
    let main = video.clip_at(time).filter(|placed| !video.main_track().hidden && pictured(placed.clip.media));
    let overlays = video
        .lanes()
        .iter()
        .filter(|lane| lane.kind == LaneKind::Video && !lane.hidden)
        .filter_map(|lane| lane.clips.iter().find(|clip| clip.start <= time && time < clip.end()))
        .filter(|clip| pictured(clip.media));
    main.map(|placed| placed.clip.id).into_iter().chain(overlays.map(|clip| clip.id)).collect()
}

/// 1, or -1 where a look mirrors the picture.
pub(super) fn mirrored(look: &Look) -> Spot {
    (if look.flip_h { -1.0 } else { 1.0 }, if look.flip_v { -1.0 } else { 1.0 })
}

/// Where a mask lies on a picture. The two that go on for ever get a width
/// that surely crosses it.
pub(super) fn mask_area(picture: &Area, look: &Look, mask: &Mask) -> Area {
    let flip = mirrored(look);
    let short = picture.size.0.min(picture.size.1);
    let endless = 3.0 * picture.size.0.hypot(picture.size.1);
    let size = match mask.shape {
        MaskShape::Linear => (endless, 0.0),
        MaskShape::Mirror => (endless, mask.size.1 * short),
        _ => (mask.size.0 * short, mask.size.1 * short),
    };
    Area {
        center: picture.spot((
            (mask.center.0 - 0.5) * picture.size.0 * flip.0,
            (mask.center.1 - 0.5) * picture.size.1 * flip.1,
        )),
        size,
        rotation: picture.rotation + mask.rotation * flip.0 * flip.1,
    }
}

/// A line something lined up with: across the frame at this height, or down
/// it at this distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Guide {
    Down(f32),
    Across(f32),
}

/// Moves a center so that the thing sits in the middle of the frame or
/// against its edges, if it nearly does, with the lines to show for it.
pub(super) fn settle(center: Spot, reach: Spot, frame: Spot, slack: f32) -> (Spot, Vec<Guide>) {
    let along = |center: f32, reach: f32, frame: f32| {
        [(frame / 2.0, frame / 2.0), (reach, 0.0), (frame - reach, frame)]
            .into_iter()
            .filter(|(at, _)| (at - center).abs() <= slack)
            .min_by(|a, b| (a.0 - center).abs().total_cmp(&(b.0 - center).abs()))
    };
    let (x, y) = (along(center.0, reach.0, frame.0), along(center.1, reach.1, frame.1));
    let lines = [x.map(|(_, line)| Guide::Down(line)), y.map(|(_, line)| Guide::Across(line))];
    ((x.map_or(center.0, |(at, _)| at), y.map_or(center.1, |(at, _)| at)), lines.into_iter().flatten().collect())
}

/// Settles on eighths of a turn nearby, or every 15 degrees with `steps`.
pub(super) fn settle_turn(degrees: f32, steps: bool) -> f32 {
    let (step, slack) = if steps { (15.0, 7.5) } else { (45.0, 2.5) };
    let near = (degrees / step).round() * step;
    if (near - degrees).abs() <= slack { near } else { degrees }
}

/// The way from one angle to another, the short way round.
pub(super) fn turn_between(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// The pointer's direction from a center, in degrees.
pub(super) fn direction(center: Spot, spot: Spot) -> f32 {
    (spot.1 - center.1).atan2(spot.0 - center.0).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use media::{MediaInfo, VideoInfo};

    fn near(a: Spot, b: Spot) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    fn square_in_landscape() -> (VideoTrack, u64) {
        let mut video = VideoTrack::default();
        let info = |width, height| MediaInfo {
            duration: 10.0,
            video: Some(VideoInfo { width, height, frame_rate: 30.0 }),
            has_audio: false,
            still: false,
        };
        let wide = video.add_media("wide.mp4".into(), info(1920, 1080));
        video.append(wide);
        let square = video.add_media("square.mp4".into(), info(500, 500));
        (video, square)
    }

    #[test]
    fn a_turned_box_is_hit_where_it_is() {
        let area = Area { center: (100.0, 100.0), size: (80.0, 20.0), rotation: 90.0 };
        assert!(area.contains((100.0, 135.0), 0.0) && !area.contains((135.0, 100.0), 0.0));
        assert!(near(area.corners()[0], (110.0, 60.0)));
        assert!(near(area.local(area.spot((7.0, -3.0))), (7.0, -3.0)));
        assert!(near(area.reach(), (10.0, 40.0)));
    }

    #[test]
    fn pictures_fit_the_frame_or_fill_it() {
        let (mut video, square) = square_in_landscape();
        let clip = video.append(square).unwrap();
        let area = picture_area(&video, clip, &Look::default()).unwrap();
        assert!(near(area.size, (1080.0, 1080.0)) && near(area.center, (960.0, 540.0)));
        video.set_fit(clip, FitMode::Fill);
        let area = picture_area(&video, clip, &Look { zoom: 0.5, offset: (0.1, 0.0), ..Look::default() }).unwrap();
        assert!(near(area.size, (960.0, 960.0)) && near(area.center, (1152.0, 540.0)));
        assert_eq!(clips_shown(&video, 12.0), [clip]);
    }

    #[test]
    fn overlays_rest_inside_the_frame() {
        let (mut video, square) = square_in_landscape();
        let clip = video.add_to_lane(LaneKind::Video, square, 0.0).unwrap();
        video.set_overlay_layout(clip, 0.5, (1.0, 0.0));
        let area = picture_area(&video, clip, &Look::default()).unwrap();
        assert!(near(area.size, (540.0, 540.0)) && near(area.center, (1650.0, 270.0)));
        assert_eq!(clips_shown(&video, 1.0).len(), 2);
    }

    #[test]
    fn a_mask_turns_and_mirrors_with_its_picture() {
        let picture = Area { center: (500.0, 500.0), size: (400.0, 200.0), rotation: 90.0 };
        let mask = Mask { center: (0.75, 0.5), rotation: 10.0, ..Mask::new(MaskShape::Circle) };
        let area = mask_area(&picture, &Look::default(), &mask);
        assert!(near(area.center, (500.0, 600.0)) && near(area.size, (120.0, 120.0)));
        let area = mask_area(&picture, &Look { flip_h: true, ..Look::default() }, &mask);
        assert!(near(area.center, (500.0, 400.0)) && (area.rotation - 80.0).abs() < 0.01);
    }

    #[test]
    fn dragging_settles_on_the_middle_and_the_edges() {
        let frame = (1920.0, 1080.0);
        let (center, guides) = settle((955.0, 300.0), (100.0, 50.0), frame, 10.0);
        assert_eq!((center, guides), ((960.0, 300.0), vec![Guide::Down(960.0)]));
        let (center, guides) = settle((1815.0, 45.0), (100.0, 50.0), frame, 10.0);
        assert_eq!((center, guides), ((1820.0, 50.0), vec![Guide::Down(1920.0), Guide::Across(0.0)]));
    }

    #[test]
    fn turning_goes_the_short_way_and_settles() {
        assert_eq!(turn_between(170.0, -170.0), 20.0);
        assert_eq!((settle_turn(43.5, false), settle_turn(40.0, false), settle_turn(40.0, true)), (45.0, 40.0, 45.0));
    }
}
