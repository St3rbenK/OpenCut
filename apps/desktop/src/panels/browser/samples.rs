//! The pictures on the cards of effects, filters, transitions, texts and
//! shapes: made off the UI thread and kept until what they show changes.

use std::sync::Arc;

use gpui::{AppContext, Context, ImageId, RenderImage, Task};
use image::{Delay, Frame, RgbaImage};
use media::VideoFrame;

use super::Browser;
use crate::captions::{
    Caption, CaptionStyle, CaptionTemplate, CaptionTrack, Shape, ShapeKind, TextPreset,
};
use crate::drag::Dragged;
use crate::frames::to_render_image;
use crate::look::{self, Filter, FilterKind, Look};
use crate::project::Project;
use crate::render::{self, Target};
use crate::video_track::{TransitionKind, VideoTrack};
use editor::caption_render::CaptionPainter;
use editor::effects::{self, Effect, EffectKind};

/// Twice the size of a card.
const SIZE: (u32, u32) = (256, 144);
/// Behind texts and shapes, in both themes: they are mostly white, some
/// with a dark shadow.
const BACKDROP: [u8; 4] = [0x57, 0x47, 0x4A, 0xFF];

/// What a card shows moving.
const FRAMES: usize = 20;
const FRAME_MS: u32 = 80;

/// The pictures of one tab.
#[derive(Default)]
struct Set<K> {
    key: Option<K>,
    pictures: Vec<(Dragged, Arc<RenderImage>)>,
    /// Replacing it drops the work for an older key.
    work: Option<Task<()>>,
}

/// Which pictures the samples were made from; `None` for the drawn one.
type Source = Option<ImageId>;

#[derive(Default)]
pub(super) struct Samples {
    /// Effects and filters on the target clip's picture.
    looks: Set<Source>,
    transitions: Set<[Source; 2]>,
    /// Texts, caption templates and shapes.
    drawn: Set<()>,
    /// The card under the mouse, moving.
    moving: Option<(Dragged, Option<Arc<RenderImage>>)>,
    moving_work: Option<Task<()>>,
}

impl Samples {
    pub(super) fn picture(&self, what: Dragged) -> Option<Arc<RenderImage>> {
        let sets = [&self.looks.pictures, &self.transitions.pictures, &self.drawn.pictures];
        sets.into_iter().flatten().find(|(which, _)| *which == what).map(|(_, picture)| picture.clone())
    }

    /// The moving picture of the card under the mouse, once it is ready.
    pub(super) fn moving(&self, what: Dragged) -> Option<Arc<RenderImage>> {
        self.moving.as_ref().filter(|(which, _)| *which == what).and_then(|(_, picture)| picture.clone())
    }
}

/// Whether hovering over it shows more than its still picture.
fn moves(what: Dragged) -> bool {
    match what {
        Dragged::Transition(_) | Dragged::Template(_) => true,
        Dragged::Effect(kind) => kind.moves(),
        _ => false,
    }
}

/// The pictures of the target clip and of another one.
fn sources(project: &Project) -> [Option<Arc<RenderImage>>; 2] {
    let first = project.picture_target().and_then(|clip| project.clip_media(clip));
    let media = project.video.media().iter().map(|asset| asset.id);
    let second = media.into_iter().find(|id| Some(*id) != first && project.thumbnails.contains_key(id));
    [first, second].map(|id| id.and_then(|id| project.thumbnails.get(&id).cloned()))
}

impl Browser {
    /// Makes the cards of effects and filters, unless they are there.
    pub(super) fn need_looks(&mut self, cx: &mut Context<Self>) {
        let [source, _] = sources(self.project.read(cx));
        let key = source.as_ref().map(|source| source.id);
        if self.samples.looks.key == Some(key) {
            return;
        }
        self.samples.looks.key = Some(key);
        self.samples.looks.work = Some(make(cx, |samples| &mut samples.looks.pictures, move |done| {
            let picture = sample(source.as_deref(), false);
            for kind in FilterKind::ALL {
                done(Dragged::Filter(kind), with_filter(&picture, kind));
            }
            for kind in EffectKind::ALL {
                done(Dragged::Effect(kind), with_effect(&picture, kind, 0.3));
            }
        }));
    }

    pub(super) fn need_transitions(&mut self, cx: &mut Context<Self>) {
        let [from, to] = sources(self.project.read(cx));
        let key = [&from, &to].map(|source| source.as_ref().map(|source| source.id));
        if self.samples.transitions.key == Some(key) {
            return;
        }
        self.samples.transitions.key = Some(key);
        self.samples.transitions.work = Some(make(cx, |samples| &mut samples.transitions.pictures, move |done| {
            let (from, to) = (sample(from.as_deref(), false), sample(to.as_deref(), true));
            for kind in TransitionKind::ALL {
                // Halfway, a fade is only its color.
                let fades = matches!(kind, TransitionKind::FadeBlack | TransitionKind::FadeWhite);
                done(Dragged::Transition(kind), between(&from, &to, kind, if fades { 0.32 } else { 0.4 }));
            }
        }));
    }

    pub(super) fn need_drawn(&mut self, cx: &mut Context<Self>) {
        if self.samples.drawn.key.replace(()).is_some() {
            return;
        }
        self.samples.drawn.work = Some(make(cx, |samples| &mut samples.drawn.pictures, |done| {
            let painter = CaptionPainter::new();
            for kind in ShapeKind::ALL {
                done(Dragged::Shape(kind), draw(&painter, shape_item(kind), None));
            }
            for preset in TextPreset::ALL {
                let item = text_item(preset.label(), preset.style());
                done(Dragged::Text(preset), draw(&painter, item, None));
            }
            for template in CaptionTemplate::ALL {
                done(Dragged::Template(template), draw(&painter, spoken(template), Some(1.0)));
            }
        }));
    }

    /// The mouse came over a card or left it.
    pub(super) fn hover_sample(&mut self, what: Dragged, hovered: bool, cx: &mut Context<Self>) {
        let current = self.samples.moving.as_ref().map(|(which, _)| *which);
        if hovered == (current == Some(what)) || !moves(what) {
            return;
        }
        // Leaving a card may be told after entering the next.
        if !hovered && current != Some(what) {
            return;
        }
        self.samples.moving_work = None;
        if let Some((_, Some(old))) = self.samples.moving.take() {
            cx.drop_image(old, None);
        }
        cx.notify();
        if !hovered {
            return;
        }
        self.samples.moving = Some((what, None));
        let [from, to] = sources(self.project.read(cx));
        let making = cx.background_spawn(async move { animated(what, from.as_deref(), to.as_deref()) });
        self.samples.moving_work = Some(cx.spawn(async move |this, cx| {
            let made = making.await;
            let _ = this.update(cx, |this, cx| {
                this.samples.moving = Some((what, Some(made)));
                cx.notify();
            });
        }));
    }
}

/// Runs `work` in the background and shows each picture as it is done, in
/// place of the one there was.
fn make(
    cx: &mut Context<Browser>,
    pictures: fn(&mut Samples) -> &mut Vec<(Dragged, Arc<RenderImage>)>,
    work: impl FnOnce(&mut dyn FnMut(Dragged, VideoFrame)) + Send + 'static,
) -> Task<()> {
    let (send, made) = flume::unbounded();
    cx.background_spawn(async move {
        work(&mut |what, frame| {
            let _ = send.send((what, to_render_image(frame)));
        })
    })
    .detach();
    cx.spawn(async move |this, cx| {
        while let Ok(first) = made.recv_async().await {
            let batch: Vec<_> = std::iter::once(first).chain(made.drain()).collect();
            let alive = this.update(cx, |this, cx| {
                let pictures = pictures(&mut this.samples);
                for (what, picture) in batch {
                    match pictures.iter_mut().find(|(which, _)| *which == what) {
                        Some((_, old)) => cx.drop_image(std::mem::replace(old, picture), None),
                        None => pictures.push((what, picture)),
                    }
                }
                cx.notify();
            });
            if alive.is_err() {
                break;
            }
        }
    })
}

fn animated(what: Dragged, from: Option<&RenderImage>, to: Option<&RenderImage>) -> Arc<RenderImage> {
    let first = sample(from, false);
    let frames: Vec<VideoFrame> = match what {
        Dragged::Transition(kind) => {
            let second = sample(to, true);
            // Rests on both sides, to be read.
            let at = |frame: usize| ((frame as f32 - 3.0) / (FRAMES as f32 - 7.0)).clamp(0.0, 1.0);
            (0..FRAMES).map(|frame| between(&first, &second, kind, at(frame))).collect()
        }
        Dragged::Template(template) => {
            let (painter, item) = (CaptionPainter::new(), spoken(template));
            let step = item.end / FRAMES as f64;
            (0..FRAMES).map(|frame| draw(&painter, item.clone(), Some(frame as f64 * step))).collect()
        }
        Dragged::Effect(kind) => {
            let step = f64::from(FRAME_MS) / 1000.0;
            (0..FRAMES).map(|frame| with_effect(&first, kind, frame as f64 * step)).collect()
        }
        _ => vec![first],
    };
    let delay = Delay::from_numer_denom_ms(FRAME_MS, 1);
    let frames: Vec<Frame> = frames
        .into_iter()
        .filter_map(|frame| RgbaImage::from_raw(frame.width, frame.height, frame.bgra))
        .map(|picture| Frame::from_parts(picture, 0, 0, delay))
        .collect();
    Arc::new(RenderImage::new(frames))
}

/// A card's picture before anything is done to it: the thumbnail filling
/// it, or a drawn landscape while there is none.
fn sample(thumbnail: Option<&RenderImage>, night: bool) -> VideoFrame {
    let (width, height) = SIZE;
    let Some((bytes, size)) = thumbnail.and_then(|image| Some((image.as_bytes(0)?, image.size(0)))) else {
        return landscape(night);
    };
    let frame = VideoFrame {
        width: i32::from(size.width) as u32,
        height: i32::from(size.height) as u32,
        bgra: bytes.to_vec(),
        time: 0.0,
    };
    let scale = (width as f32 / frame.width as f32).max(height as f32 / frame.height as f32);
    let target = Target {
        center: (width as f32 / 2.0, height as f32 / 2.0),
        size: (frame.width as f32 * scale, frame.height as f32 * scale),
    };
    let mut bgra = [0, 0, 0, 255].repeat((width * height) as usize);
    render::paste(&mut bgra, width, height, &frame, target, &Look::default());
    VideoFrame { width, height, bgra, time: 0.0 }
}

/// Sky, sun and hills: colors, lines and plain areas for a filter to change.
fn landscape(night: bool) -> VideoFrame {
    let (width, height) = SIZE;
    let (top, low, disc, hills) = if night {
        ([38, 32, 84], [214, 108, 122], [250, 236, 214], [[92, 58, 112], [58, 40, 82], [30, 24, 48]])
    } else {
        ([74, 144, 206], [246, 214, 172], [255, 246, 214], [[122, 158, 164], [76, 128, 104], [44, 86, 62]])
    };
    let mix = |a: [i32; 3], b: [i32; 3], t: f32| -> [i32; 3] {
        std::array::from_fn(|i| a[i] + ((b[i] - a[i]) as f32 * t) as i32)
    };
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let mut color = mix(top, low, (v * 1.5).min(1.0));
            let (dx, dy) = ((u - 0.68) * 16.0 / 9.0, v - 0.34);
            let away = (dx * dx + dy * dy).sqrt();
            color = mix(color, disc, ((0.125 - away) * 90.0).clamp(0.0, 1.0));
            // From far to near.
            let edges = [
                0.52 + 0.13 * ((u * 9.0 + 1.0).sin() * 0.6 + (u * 23.0).sin() * 0.25),
                0.66 + 0.09 * (u * 6.0 + 2.6).sin(),
                0.82 + 0.06 * (u * 4.2 + 0.4).sin(),
            ];
            for (edge, hill) in edges.into_iter().zip(hills) {
                color = mix(color, hill, ((v - edge) * 80.0).clamp(0.0, 1.0));
            }
            bgra.extend([color[2] as u8, color[1] as u8, color[0] as u8, 255]);
        }
    }
    VideoFrame { width, height, bgra, time: 0.0 }
}

fn with_effect(picture: &VideoFrame, kind: EffectKind, time: f64) -> VideoFrame {
    let mut frame = picture.clone();
    // Stronger than it is first added with: a card is small.
    effects::apply(&[Effect { kind, intensity: 0.8 }], time, &mut frame);
    frame
}

fn with_filter(picture: &VideoFrame, kind: FilterKind) -> VideoFrame {
    let mut frame = picture.clone();
    let look = Look { filter: Some(Filter { kind, strength: 1.0 }), ..Look::default() };
    look::apply(&look, &mut frame.bgra, frame.width as usize);
    frame
}

fn between(from: &VideoFrame, to: &VideoFrame, kind: TransitionKind, progress: f32) -> VideoFrame {
    let bgra = render::blend(kind, progress, &from.bgra, &to.bgra, from.width, from.height);
    VideoFrame { bgra, ..*from }
}

fn text_item(text: &str, style: CaptionStyle) -> Caption {
    let mut track = CaptionTrack::default();
    let style = CaptionStyle { font_size: 28.0, wrap_width: 1.0, ..style };
    track.add_text(0.0, 2.0, text.into(), style, (0.5, 0.5));
    track.captions()[0].clone()
}

fn spoken(template: CaptionTemplate) -> Caption {
    text_item("Say it loud", template.style())
}

fn shape_item(kind: ShapeKind) -> Caption {
    let mut track = CaptionTrack::default();
    track.add_shape(0.0, 2.0, Shape::new(kind), (0.5, 0.5));
    track.captions()[0].clone()
}

/// A text or shape as large as a card allows, at rest or at `time`.
fn draw(painter: &CaptionPainter, mut item: Caption, time: Option<f64>) -> VideoFrame {
    let (width, height) = SIZE;
    let mut bgra = BACKDROP.repeat((width * height) as usize);
    let room = if item.shape.is_some() { (0.6, 0.6) } else { (0.76, 0.42) };
    if let Some(Some(size)) = painter.boxes(width, height, std::iter::once(&item)).first() {
        let fit = (width as f32 * room.0 / size.width.max(1.0)).min(height as f32 * room.1 / size.height.max(1.0));
        item.style.scale *= fit;
    }
    match time {
        Some(time) => painter.draw_at(&mut bgra, width, height, std::iter::once(&item), time),
        None => painter.draw(&mut bgra, width, height, std::iter::once(&item)),
    }
    VideoFrame { width, height, bgra, time: 0.0 }
}

/// The sound of one file alone, for listening to it in the library.
pub(super) fn sound_of(path: std::path::PathBuf, info: media::MediaInfo) -> Vec<crate::video_track::AudioSource> {
    let mut track = VideoTrack::default();
    let media = track.add_media(path, info);
    track.add_to_lane(crate::video_track::LaneKind::Audio, media, 0.0);
    track.audio_plan(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_gets_a_picture_of_its_own() {
        let (day, night) = (sample(None, false), sample(None, true));
        for kind in FilterKind::ALL {
            assert_ne!(with_filter(&day, kind).bgra, day.bgra, "{kind:?}");
        }
        for kind in EffectKind::ALL {
            assert_ne!(with_effect(&day, kind, 0.3).bgra, day.bgra, "{kind:?}");
        }
        for kind in TransitionKind::ALL {
            let middle = between(&day, &night, kind, 0.4).bgra;
            assert!(middle != day.bgra && middle != night.bgra, "{kind:?}");
        }
        let painter = CaptionPainter::new();
        let empty = BACKDROP.repeat((SIZE.0 * SIZE.1) as usize);
        for kind in ShapeKind::ALL {
            assert_ne!(draw(&painter, shape_item(kind), None).bgra, empty, "{kind:?}");
        }
    }

    #[test]
    fn a_thumbnail_of_any_shape_fills_the_card() {
        let tall = to_render_image(VideoFrame { width: 9, height: 16, bgra: [10, 20, 30, 255].repeat(144), time: 0.0 });
        let card = sample(Some(&tall), false);
        assert_eq!((card.width, card.height), SIZE);
        assert!(card.bgra.chunks(4).all(|pixel| pixel[..3] != [0, 0, 0]));
    }
}
