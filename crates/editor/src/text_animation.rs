//! How text comes in, goes out and moves while it stays: pure functions of
//! the time, so a frame looks the same whenever it is drawn.

use std::f32::consts::TAU;

use serde::{Deserialize, Serialize};

/// A way to come in or go out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextMotion {
    #[default]
    None,
    Fade,
    Typewriter,
    SlideUp,
    SlideDown,
    SlideLeft,
    SlideRight,
    Pop,
    Zoom,
    Blur,
    WordByWord,
}

impl TextMotion {
    pub const ALL: [Self; 11] = [
        Self::None,
        Self::Fade,
        Self::Typewriter,
        Self::SlideUp,
        Self::SlideDown,
        Self::SlideLeft,
        Self::SlideRight,
        Self::Pop,
        Self::Zoom,
        Self::Blur,
        Self::WordByWord,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Fade => "Fade",
            Self::Typewriter => "Typewriter",
            Self::SlideUp => "Slide up",
            Self::SlideDown => "Slide down",
            Self::SlideLeft => "Slide left",
            Self::SlideRight => "Slide right",
            Self::Pop => "Pop",
            Self::Zoom => "Zoom",
            Self::Blur => "Blur",
            Self::WordByWord => "Word by word",
        }
    }
}

/// A movement that repeats for as long as the text is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextLoop {
    #[default]
    None,
    Pulse,
    Wave,
    Shake,
}

impl TextLoop {
    pub const ALL: [Self; 4] = [Self::None, Self::Pulse, Self::Wave, Self::Shake];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Pulse => "Pulse",
            Self::Wave => "Wave",
            Self::Shake => "Shake",
        }
    }
}

/// Seconds an In or Out may take, and one round of a loop.
pub const MIN_MOTION: f32 = 0.1;
pub const MAX_MOTION: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextAnimation {
    pub enter: TextMotion,
    pub enter_length: f32,
    pub exit: TextMotion,
    pub exit_length: f32,
    pub repeat: TextLoop,
    /// Seconds one round takes.
    pub repeat_length: f32,
}

impl Default for TextAnimation {
    fn default() -> Self {
        Self {
            enter: TextMotion::None,
            enter_length: 0.5,
            exit: TextMotion::None,
            exit_length: 0.5,
            repeat: TextLoop::None,
            repeat_length: 1.0,
        }
    }
}

/// How finely a text must be cut up to be animated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Grain {
    Whole,
    Words,
    Letters,
}

/// Where the whole item is at one moment, relative to where it rests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    /// Pixels.
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub opacity: f32,
    /// 0 is sharp, 1 the most blurred.
    pub blur: f32,
}

/// Where one word or letter is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PiecePose {
    /// Pixels.
    pub dy: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl PiecePose {
    pub const REST: Self = Self { dy: 0.0, scale: 1.0, opacity: 1.0 };
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

/// Overshoots a little before settling.
fn ease_back(x: f32) -> f32 {
    let x = x - 1.0;
    1.0 + 2.7 * x * x * x + 1.7 * x * x
}

impl TextAnimation {
    pub(crate) fn grain(&self) -> Grain {
        let of = |motion| match motion {
            TextMotion::Typewriter => Grain::Letters,
            TextMotion::WordByWord => Grain::Words,
            _ => Grain::Whole,
        };
        let repeat = if self.repeat == TextLoop::Wave { Grain::Letters } else { Grain::Whole };
        of(self.enter).max(of(self.exit)).max(repeat)
    }

    pub(crate) fn uses(&self, motion: TextMotion) -> bool {
        self.enter == motion || self.exit == motion
    }

    /// The In and Out under way `t` seconds into an item `length` long: the
    /// motion, how much of the text has arrived (0..1), and whether it is
    /// leaving. On an item too short for both, they share it.
    fn under_way(&self, t: f32, length: f32) -> [(TextMotion, f32, bool); 2] {
        let seconds = |motion, seconds: f32| if motion == TextMotion::None { 0.0 } else { seconds.max(0.0) };
        let (enter, exit) = (seconds(self.enter, self.enter_length), seconds(self.exit, self.exit_length));
        let fit = (length / (enter + exit).max(1e-6)).min(1.0);
        let done = |elapsed: f32, takes: f32| {
            if takes <= 0.0 { 1.0 } else { (elapsed / (takes * fit).max(1e-6)).clamp(0.0, 1.0) }
        };
        [(self.enter, done(t, enter), false), (self.exit, done(length - t, exit), true)]
    }

    /// Where the item is `t` seconds in; its loop had already run for `phase`
    /// seconds at its start.
    pub(crate) fn pose(&self, t: f32, phase: f32, length: f32, em: f32, height: f32) -> Pose {
        let mut pose = Pose { dx: 0.0, dy: 0.0, scale: 1.0, opacity: 1.0, blur: 0.0 };
        for (motion, p, leaving) in self.under_way(t, length) {
            if p >= 1.0 {
                continue;
            }
            // Slides keep their direction: in from one side, out the other.
            let away = (1.0 - ease_out(p)) * height * 0.15 * if leaving { -1.0 } else { 1.0 };
            let quick = (p * 2.0).min(1.0);
            match motion {
                TextMotion::None | TextMotion::Typewriter | TextMotion::WordByWord => {}
                TextMotion::Fade => pose.opacity *= p,
                TextMotion::SlideUp => pose.dy += away,
                TextMotion::SlideDown => pose.dy -= away,
                TextMotion::SlideLeft => pose.dx += away,
                TextMotion::SlideRight => pose.dx -= away,
                TextMotion::Pop => pose.scale *= ease_back(p).max(0.0),
                TextMotion::Zoom => pose.scale *= 0.4 + 0.6 * ease_out(p),
                TextMotion::Blur => {
                    pose.blur = pose.blur.max(1.0 - p);
                    pose.opacity *= quick;
                }
            }
            if matches!(
                motion,
                TextMotion::SlideUp | TextMotion::SlideDown | TextMotion::SlideLeft | TextMotion::SlideRight
                    | TextMotion::Pop | TextMotion::Zoom
            ) {
                pose.opacity *= quick;
            }
        }
        let turn = TAU * (t + phase) / self.repeat_length.max(MIN_MOTION);
        match self.repeat {
            TextLoop::None | TextLoop::Wave => {}
            TextLoop::Pulse => pose.scale *= 1.0 + 0.06 * turn.sin(),
            // Two uneven beats look like shaking, yet repeat exactly.
            TextLoop::Shake => {
                pose.dx += em * 0.05 * (turn * 5.0).sin();
                pose.dy += em * 0.05 * (turn * 7.0).sin();
            }
        }
        pose
    }

    /// Where a word or letter is; `word` and `letter` are its place and how
    /// many there are.
    pub(crate) fn piece_pose(
        &self,
        t: f32,
        phase: f32,
        length: f32,
        em: f32,
        word: (usize, usize),
        letter: (usize, usize),
    ) -> PiecePose {
        let mut pose = PiecePose::REST;
        for (motion, p, _) in self.under_way(t, length) {
            match motion {
                TextMotion::Typewriter if letter.0 as f32 + 1.0 > p * letter.1 as f32 + 1e-3 => {
                    pose.opacity = 0.0;
                }
                TextMotion::WordByWord => {
                    let arrived = ease_out((p * word.1 as f32 - word.0 as f32).clamp(0.0, 1.0));
                    pose.opacity *= arrived;
                    pose.dy += (1.0 - arrived) * em * 0.3;
                }
                _ => {}
            }
        }
        if self.repeat == TextLoop::Wave {
            let turn = (t + phase) / self.repeat_length.max(MIN_MOTION) - letter.0 as f32 * 0.08;
            pose.dy += em * 0.12 * (TAU * turn).sin();
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_motion_starts_away_and_ends_at_rest() {
        let rest = Pose { dx: 0.0, dy: 0.0, scale: 1.0, opacity: 1.0, blur: 0.0 };
        for motion in TextMotion::ALL.into_iter().skip(1) {
            let animation = TextAnimation { enter: motion, exit: motion, ..Default::default() };
            let at = |t| (animation.pose(t, 0.0, 4.0, 40.0, 1000.0), animation.piece_pose(t, 0.0, 4.0, 40.0, (1, 3), (4, 9)));
            assert_eq!(at(2.0), (rest, PiecePose::REST), "{motion:?}");
            for edge in [0.0, 4.0] {
                let (whole, piece) = at(edge);
                assert_eq!(whole.opacity * piece.opacity, 0.0, "{motion:?} at {edge}");
            }
        }
    }

    #[test]
    fn a_short_item_still_arrives() {
        let animation = TextAnimation {
            enter: TextMotion::Fade,
            enter_length: 2.0,
            exit: TextMotion::Fade,
            exit_length: 2.0,
            ..Default::default()
        };
        assert!(animation.pose(0.5, 0.0, 1.0, 40.0, 1000.0).opacity > 0.99);
    }

    #[test]
    fn loops_repeat_exactly() {
        for repeat in TextLoop::ALL {
            let animation = TextAnimation { repeat, repeat_length: 0.5, ..Default::default() };
            let (a, b) = (animation.pose(0.1, 0.0, 9.0, 40.0, 1000.0), animation.pose(0.1, 1.0, 9.0, 40.0, 1000.0));
            assert!((a.dx - b.dx).abs() < 0.01 && (a.scale - b.scale).abs() < 0.01);
        }
    }
}
