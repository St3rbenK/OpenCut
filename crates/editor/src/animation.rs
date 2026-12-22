//! Ready-made motion for a clip: how it comes in, how it goes out, and
//! what it does all along. Worked out from the time into the clip, on top
//! of the look it has at that moment.

use serde::{Deserialize, Serialize};

use crate::keyframes::Easing;
use crate::look::Look;

pub const MIN_ANIMATION: f64 = 0.1;
pub const MAX_ANIMATION: f64 = 10.0;
pub const DEFAULT_ANIMATION: f64 = 0.5;
/// One round of a loop, at first.
pub const DEFAULT_LOOP: f64 = 2.0;

/// Ways to come in or go out. A slide's name says which way it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationKind {
    Fade,
    ZoomIn,
    ZoomOut,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
    Spin,
    Bounce,
    Wipe,
}

impl AnimationKind {
    pub const ALL: [Self; 10] = [
        Self::Fade,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideUp,
        Self::SlideDown,
        Self::Spin,
        Self::Bounce,
        Self::Wipe,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fade => "Fade",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::SlideLeft => "Slide left",
            Self::SlideRight => "Slide right",
            Self::SlideUp => "Slide up",
            Self::SlideDown => "Slide down",
            Self::Spin => "Spin",
            Self::Bounce => "Bounce",
            Self::Wipe => "Wipe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopKind {
    Pulse,
    Swing,
    Float,
}

impl LoopKind {
    pub const ALL: [Self; 3] = [Self::Pulse, Self::Swing, Self::Float];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pulse => "Pulse",
            Self::Swing => "Swing",
            Self::Float => "Float",
        }
    }
}

/// A kind and how long it takes, in timeline seconds: for a loop, one
/// round.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Animation<K> {
    pub kind: K,
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animations {
    pub enter: Option<Animation<AnimationKind>>,
    pub exit: Option<Animation<AnimationKind>>,
    pub repeat: Option<Animation<LoopKind>>,
}

impl Animations {
    pub(crate) fn clamped(self) -> Self {
        fn clamp<K>(animation: Animation<K>) -> Animation<K> {
            Animation { duration: animation.duration.clamp(MIN_ANIMATION, MAX_ANIMATION), ..animation }
        }
        Self {
            enter: self.enter.map(clamp),
            exit: self.exit.map(clamp),
            repeat: self.repeat.map(clamp),
        }
    }

    /// `look` moved the way the animations have it `time` seconds into a
    /// clip `length` long, whose loop had already run for `phase` seconds, and how much of the picture a wipe shows, from
    /// its left edge (1: all). `size` is the picture's before zoom, in frame
    /// widths and heights: slides take it all the way out.
    pub fn apply(&self, mut look: Look, time: f64, phase: f64, length: f64, size: (f32, f32)) -> (Look, f32) {
        let mut shown = 1.0;
        if let Some(repeat) = self.repeat {
            let wave = ((time + phase) / repeat.duration * std::f64::consts::TAU).sin() as f32;
            match repeat.kind {
                LoopKind::Pulse => look.zoom *= 1.0 + 0.06 * wave,
                LoopKind::Swing => look.rotation += 6.0 * wave,
                LoopKind::Float => look.offset.1 += 0.02 * wave,
            }
        }
        // In a clip too short for both, coming in goes first.
        let enter = self.enter.map_or(0.0, |enter| enter.duration.min(length));
        if let Some(animation) = self.enter.filter(|_| time < enter) {
            // Fast at first, settling at the end.
            shown = step(animation.kind, &mut look, (time / enter) as f32, -1.0, size);
        }
        let exit = self.exit.map_or(0.0, |exit| exit.duration.min(length - enter));
        let left = length - time;
        if let Some(animation) = self.exit.filter(|_| left < exit) {
            shown = step(animation.kind, &mut look, (left / exit) as f32, 1.0, size);
        }
        (look, shown)
    }
}

/// Puts `look` at `progress` between gone (0) and in place (1). `way` is 1
/// going out and -1 coming in, which arrives from the opposite side.
/// Returns how much a wipe shows.
fn step(kind: AnimationKind, look: &mut Look, progress: f32, way: f32, size: (f32, f32)) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    // A frame's width or height, and more for what is off center or larger
    // than it sits.
    let zoom = look.zoom;
    let far = |size: f32, offset: f32| 1.0 + offset.abs() + (size * zoom - size.min(1.0)).max(0.0) / 2.0;
    let (across, down) = (far(size.0, look.offset.0), far(size.1, look.offset.1));
    let gone = 1.0 - Easing::EaseOut.apply(progress);
    let slide = |look: &mut Look, x: f32, y: f32| {
        look.offset.0 += x * across * gone * way;
        look.offset.1 += y * down * gone * way;
    };
    match kind {
        AnimationKind::Fade => look.opacity *= progress,
        // Growing: from small when coming in, past the viewer going out.
        AnimationKind::ZoomIn | AnimationKind::ZoomOut => {
            let growing = kind == AnimationKind::ZoomIn;
            let far = if growing == (way < 0.0) { 0.3 } else { 1.8 };
            look.zoom *= 1.0 + (far - 1.0) * gone;
            look.opacity *= progress;
        }
        AnimationKind::SlideLeft => slide(look, -1.0, 0.0),
        AnimationKind::SlideRight => slide(look, 1.0, 0.0),
        AnimationKind::SlideUp => slide(look, 0.0, -1.0),
        AnimationKind::SlideDown => slide(look, 0.0, 1.0),
        AnimationKind::Spin => {
            look.rotation += 180.0 * gone * way;
            look.zoom *= 1.0 - gone;
        }
        AnimationKind::Bounce => look.offset.1 -= down * (1.0 - bounced(progress)),
        AnimationKind::Wipe => return 1.0 - gone,
    }
    1.0
}

/// A ball let go at 0 and at rest at 1, touching the ground on the way.
fn bounced(t: f32) -> f32 {
    let arc = |t: f32, middle: f32, height: f32| 7.5625 * (t - middle).powi(2) + height;
    match t * 2.75 {
        s if s < 1.0 => arc(t, 0.0, 0.0),
        s if s < 2.0 => arc(t, 1.5 / 2.75, 0.75),
        s if s < 2.5 => arc(t, 2.25 / 2.75, 0.9375),
        _ => arc(t, 2.625 / 2.75, 0.984375).min(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Look, b: Look) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        near(a.zoom, b.zoom) && near(a.opacity, b.opacity) && near(a.rotation, b.rotation)
            && near(a.offset.0, b.offset.0) && near(a.offset.1, b.offset.1)
    }

    #[test]
    fn clips_come_from_away_and_settle_in_place() {
        let look = Look { zoom: 0.8, ..Look::default() };
        for kind in AnimationKind::ALL {
            let animation = Some(Animation { kind, duration: 1.0 });
            let both = Animations { enter: animation, exit: animation, repeat: None };
            let at = |time| both.apply(look, time, 0.0, 4.0, (1.0, 1.0));
            for away in [0.0, 4.0] {
                let (moved, shown) = at(away);
                assert!(shown < 0.01 || !close(moved, look), "{kind:?} at {away}");
            }
            for settled in [1.0, 2.0, 3.0] {
                let (moved, shown) = at(settled);
                assert!(shown > 0.999 && close(moved, look), "{kind:?} at {settled}: {moved:?}");
            }
        }
    }

    #[test]
    fn a_slide_keeps_its_direction() {
        let animation = Some(Animation { kind: AnimationKind::SlideLeft, duration: 1.0 });
        let both = Animations { enter: animation, exit: animation, repeat: None };
        let x = |time| both.apply(Look::default(), time, 0.0, 4.0, (1.0, 1.0)).0.offset.0;
        assert!(x(0.0) > 0.99 && x(0.5) > 0.0 && x(3.5) < 0.0 && x(4.0) < -0.99);
    }

    #[test]
    fn a_slide_starts_out_of_view_whatever_the_size() {
        let animation = Some(Animation { kind: AnimationKind::SlideLeft, duration: 1.0 });
        let both = Animations { enter: animation, exit: animation, repeat: None };
        for (size, zoom, offset) in [(1.0, 1.0, 0.0), (3.2, 1.0, 0.0), (1.0, 2.5, 0.3), (0.3, 4.0, -0.4)] {
            let look = Look { zoom, offset: (offset, 0.0), ..Look::default() };
            let x = |time| both.apply(look, time, 0.0, 4.0, (size, 1.0)).0.offset.0;
            let half = size * zoom / 2.0;
            assert!(0.5 + x(0.0) - half >= 0.999 && 0.5 + x(4.0) + half <= 0.001, "{size} {zoom} {offset}");
        }
    }

    #[test]
    fn a_short_clip_fits_both_ends() {
        let animation = Some(Animation { kind: AnimationKind::Fade, duration: 1.0 });
        let both = Animations { enter: animation, exit: animation, repeat: None };
        let opacity = |time| both.apply(Look::default(), time, 0.0, 1.5, (1.0, 1.0)).0.opacity;
        assert!((opacity(0.5) - 0.5).abs() < 1e-6 && opacity(1.0) > 0.99 && (opacity(1.25) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn loops_come_back_around() {
        for kind in LoopKind::ALL {
            let animations = Animations { repeat: Some(Animation { kind, duration: 2.0 }), ..Default::default() };
            let at = |time| animations.apply(Look::default(), time, 0.0, 10.0, (1.0, 1.0)).0;
            assert!(close(at(0.0), at(4.0)) && !close(at(0.5), at(0.0)), "{kind:?}");
        }
    }
}
