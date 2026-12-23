//! The pictures on the cards of filters, effects and transitions, made
//! from the user's own thumbnails. They need no open edit.

use std::fmt::Debug;

use editor::effects::{self, Effect, EffectKind};
use editor::look::{self, Filter, FilterKind, Look};
use editor::render::{self, Target};
use editor::video_track::TransitionKind;
use media::VideoFrame;

use crate::session::to_rgba;

/// Reads what `picture` in lib.rs wrote: width, height and RGBA.
fn frame(bytes: &[u8]) -> Option<VideoFrame> {
    let side = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (side(0)?, side(4)?);
    let mut bgra = bytes[8..].to_vec();
    if width == 0 || height == 0 || bgra.len() != width as usize * height as usize * 4 {
        return None;
    }
    // The same swap both ways.
    to_rgba(&mut bgra);
    Some(VideoFrame { width, height, bgra, time: 0.0 })
}

fn named<T: Debug + Copy>(name: &str, all: &[T]) -> Option<T> {
    all.iter().copied().find(|value| format!("{value:?}") == name)
}

/// `value` of the catalog's `list` shown on `from`. A transition goes on
/// to `to`, or without one to a changed `from`: both sides of a split look
/// the same, and nothing would show.
pub fn sample(list: &str, value: &str, from: &[u8], to: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut picture = frame(from)?;
    match list {
        "filters" => {
            let filter = Filter { kind: named(value, &FilterKind::ALL)?, strength: 1.0 };
            let look = Look { filter: Some(filter), ..Look::default() };
            look::apply(&look, &mut picture.bgra, picture.width as usize);
        }
        "effects" => {
            // Stronger than it is first added with: a card is small.
            let effect = Effect { kind: named(value, &EffectKind::ALL)?, intensity: 0.8 };
            effects::apply(&[effect], 0.3, &mut picture);
        }
        "transitions" => {
            let kind = named(value, &TransitionKind::ALL)?;
            let next = match frame(to) {
                Some(next) => filling(&next, picture.width, picture.height, &Look::default()),
                None => {
                    let mut next = picture.clone();
                    let filter = Some(Filter { kind: FilterKind::Noir, strength: 1.0 });
                    look::apply(&Look { filter, ..Look::default() }, &mut next.bgra, next.width as usize);
                    filling(&next, picture.width, picture.height, &Look { flip_h: true, ..Look::default() })
                }
            };
            // Halfway, a fade is only its color.
            let fades = matches!(kind, TransitionKind::FadeBlack | TransitionKind::FadeWhite);
            let progress = if fades { 0.32 } else { 0.4 };
            picture.bgra = render::blend(kind, progress, &picture.bgra, &next, picture.width, picture.height);
        }
        _ => return None,
    }
    to_rgba(&mut picture.bgra);
    Some((picture.width, picture.height, picture.bgra))
}

/// A picture covering a frame of another shape.
fn filling(picture: &VideoFrame, width: u32, height: u32, look: &Look) -> Vec<u8> {
    let (w, h) = (width as f32, height as f32);
    let scale = (w / picture.width as f32).max(h / picture.height as f32);
    let size = (picture.width as f32 * scale, picture.height as f32 * scale);
    let mut bgra = [0, 0, 0, 255].repeat(width as usize * height as usize);
    render::paste(&mut bgra, width, height, picture, Target { center: (w / 2.0, h / 2.0), size }, look);
    bgra
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Colors changing both ways, with a dark block to one side.
    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = [width.to_le_bytes(), height.to_le_bytes()].concat();
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            let block = x < width / 4 && y > height / 3;
            let (across, down) = ((x * 255 / width) as u8, (y * 255 / height) as u8);
            bytes.extend(if block { [20, 30, 60, 255] } else { [across, 120, down, 255] });
        }
        bytes
    }

    #[test]
    fn every_card_gets_a_picture_of_its_own() {
        let (from, to) = (picture(96, 54), picture(40, 80));
        let names = |all: &[&dyn Debug]| all.iter().map(|value| format!("{value:?}")).collect::<Vec<_>>();
        let lists = [
            ("filters", names(&FilterKind::ALL.each_ref().map(|kind| kind as &dyn Debug))),
            ("effects", names(&EffectKind::ALL.each_ref().map(|kind| kind as &dyn Debug))),
            ("transitions", names(&TransitionKind::ALL.each_ref().map(|kind| kind as &dyn Debug))),
        ];
        for (list, names) in lists {
            let mut seen = vec![from[8..].to_vec()];
            for name in names {
                let (width, height, rgba) = sample(list, &name, &from, &to).unwrap();
                assert_eq!((width, height, rgba.len()), (96, 54, 96 * 54 * 4), "{list} {name}");
                assert!(!seen.contains(&rgba), "{list} {name}");
                seen.push(rgba);
            }
        }
        // Both sides of a split: still something to see.
        let split = sample("transitions", "Dissolve", &from, &[]).unwrap();
        assert_ne!(split.2, from[8..]);
    }

    #[test]
    fn nonsense_makes_no_picture() {
        let from = picture(16, 16);
        assert!(sample("filters", "Nope", &from, &[]).is_none());
        assert!(sample("nope", "Blur", &from, &[]).is_none());
        assert!(sample("filters", "Warm", &from[..100], &[]).is_none());
        assert!(sample("filters", "Warm", &[], &[]).is_none());
    }
}
