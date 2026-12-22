//! How loud it is right now.

use gpui::{IntoElement, Window, div, prelude::*, px, relative};

use crate::theme::ActiveTheme;

/// How much of a meter a level fills: in decibels, from -60 up.
fn filled(level: f32) -> f32 {
    if level <= 0.0 { 0.0 } else { (1.0 + 20.0 * level.log10() / 60.0).clamp(0.0, 1.0) }
}

/// Bars for the left and right level (0 to 1), as large as its parent: side
/// by side when `upright`, or one above the other.
pub(crate) fn level_meter(levels: (f32, f32), upright: bool, window: &Window) -> impl IntoElement {
    let colors = window.theme().colors;
    let bar = |level: f32| {
        let part = filled(level);
        let color = if level >= 0.98 {
            colors.destructive
        } else if part > 0.85 {
            gpui::rgb(0xFFB020).into()
        } else {
            gpui::rgb(0x34C759).into()
        };
        let track = div().relative().flex_1().rounded(px(2.)).overflow_hidden().bg(colors.input);
        let fill = div().absolute().left_0().bottom_0().rounded(px(2.)).bg(color);
        track.child(if upright { fill.w_full().h(relative(part)) } else { fill.h_full().w(relative(part)) })
    };
    div()
        .size_full()
        .flex()
        .gap(px(2.))
        .when(!upright, |this| this.flex_col())
        .child(bar(levels.0))
        .child(bar(levels.1))
}

#[cfg(test)]
mod tests {
    use super::filled;

    #[test]
    fn the_meter_counts_in_decibels() {
        assert_eq!((filled(0.0), filled(1.0), filled(2.0), filled(0.0001)), (0.0, 1.0, 1.0, 0.0));
        assert!((filled(0.1) - 2.0 / 3.0).abs() < 1e-5);
    }
}
