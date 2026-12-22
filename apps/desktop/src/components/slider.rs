//! A horizontal slider: click or drag to set, double-click to go back to
//! its resting value.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::theme::ActiveTheme;

/// The slider being dragged; shared by the sliders of one panel, since
/// they are drawn anew on every frame.
pub(crate) type SliderDrag = Rc<Cell<Option<&'static str>>>;

const KNOB: f32 = 12.;

pub(crate) struct SliderRange {
    pub min: f32,
    pub max: f32,
    /// Where the fill starts, and what a double-click returns to.
    pub rest: f32,
}

/// `on_change` gets the value, and whether this begins a change (the mouse
/// went down) or goes on with one: a drag, or the click before a double-click.
pub(crate) fn slider(
    id: &'static str,
    value: f32,
    range: SliderRange,
    drag: &SliderDrag,
    window: &mut Window,
    on_change: impl Fn(f32, bool, &mut App) + 'static,
) -> impl IntoElement {
    let colors = window.theme().colors;
    let SliderRange { min, max, rest } = range;
    let along = move |value: f32| ((value - min) / (max - min)).clamp(0., 1.);
    let drag = drag.clone();
    let on_change = Rc::new(on_change);

    div().h(px(18.)).w_full().cursor_pointer().child(
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window, _| {
                let travel = bounds.size.width - px(KNOB);
                let x = |value: f32| bounds.left() + px(KNOB / 2.) + travel * along(value);
                let middle = bounds.center().y;
                let track = |from: Pixels, to: Pixels| {
                    Bounds::new(point(from, middle - px(2.)), size(to - from, px(4.)))
                };
                let line = track(bounds.left(), bounds.right());
                window.paint_quad(fill(line, colors.muted_foreground.opacity(0.3)).corner_radii(px(2.)));
                // Resting at full, like opacity: filled up to the knob.
                let (a, b) = (x(if rest >= max { min } else { rest }), x(value));
                window.paint_quad(fill(track(a.min(b), a.max(b)), colors.primary).corner_radii(px(2.)));
                let knob = Bounds::centered_at(point(b, middle), size(px(KNOB), px(KNOB)));
                window.paint_quad(fill(knob, colors.primary).corner_radii(px(KNOB / 2.)));

                let value_at = move |position: Pixels| {
                    let part = (position - bounds.left() - px(KNOB / 2.)) / travel;
                    let value = min + part.clamp(0., 1.) * (max - min);
                    // Settles on the resting value nearby.
                    if (value - rest).abs() < (max - min) * 0.015 { rest } else { value }
                };
                window.on_mouse_event({
                    let (drag, on_change) = (drag.clone(), on_change.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                            return;
                        }
                        if event.click_count == 2 {
                            drag.set(None);
                            on_change(rest, false, cx);
                        } else {
                            drag.set(Some(id));
                            on_change(value_at(event.position.x), true, cx);
                        }
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event({
                    let drag = drag.clone();
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.capture() || drag.get() != Some(id) {
                            return;
                        }
                        if event.pressed_button == Some(MouseButton::Left) {
                            on_change(value_at(event.position.x), false, cx);
                        } else {
                            drag.set(None);
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                    if phase.capture() && drag.get() == Some(id) {
                        drag.set(None);
                    }
                });
            },
        )
        .size_full(),
    )
}
