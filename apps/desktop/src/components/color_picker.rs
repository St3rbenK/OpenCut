//! Choosing a color: a field of shades, a strip of hues, ready-made and
//! recent ones, and the hex code.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;

use gpui::{
    App, Bounds, Context, ElementId, Entity, HitboxBehavior, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, Subscription, Window, canvas, div, fill, hsla, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, size,
};

use super::popover::{leave_field, popover, popover_surface};
use super::{Button, ButtonSize, ButtonVariant, FieldDone, TextInput, icon_view};
use crate::assets::Icon;
use crate::theme::ActiveTheme;

const PRESETS: [u32; 18] = [
    0xFFFFFF, 0xC9C9CE, 0x7A7A82, 0x3A3A40, 0x000000, 0xFF3B30, 0xFF7A45, 0xFFB020, 0xFFD60A, 0x9BE15D, 0x34C759,
    0x2DD4BF, 0x32ADE6, 0x0A84FF, 0x5E5CE6, 0xAF52DE, 0xFF5FA2, 0x8E5B3A,
];
const RECENT: usize = 9;

/// The last colors picked, newest first, for every picker.
static RECENTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn remember(color: u32) {
    let mut recent = RECENTS.lock().unwrap();
    recent.retain(|other| *other != color);
    recent.insert(0, color);
    recent.truncate(RECENT);
}

/// Hue, saturation and value, each 0 to 1.
type Hsv = (f32, f32, f32);

fn to_rgb((h, s, v): Hsv) -> u32 {
    let channel = |n: f32| {
        let k = (n + h.fract() * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u32
    };
    channel(5.0) << 16 | channel(3.0) << 8 | channel(1.0)
}

fn to_hsv(color: u32) -> Hsv {
    let [r, g, b] = [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as f32 / 255.0);
    let max = r.max(g).max(b);
    let range = max - r.min(g).min(b);
    if range <= 0.0 {
        return (0.0, 0.0, max);
    }
    let sixth = if max == r {
        (g - b) / range
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    ((sixth / 6.0).rem_euclid(1.0), range / max, max)
}

/// "#FFAA00", "fa0"…
fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(value),
        3 => Some([8, 4, 0].into_iter().fold(0, |color, shift| color << 8 | ((value >> shift) & 0xF) * 0x11)),
        _ => None,
    }
}

type Change = Rc<dyn Fn(Option<u32>, bool, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Shades,
    Hues,
}

struct PickerState {
    open: bool,
    hsv: Hsv,
    hex: Entity<TextInput>,
    drag: Rc<Cell<Option<Part>>>,
    /// The color now, as last drawn.
    color: Option<u32>,
    change: Option<Change>,
    _subscription: Subscription,
}

impl PickerState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hex = cx.new(|cx| TextInput::new("RRGGBB", cx));
        let done = cx.subscribe_in(&hex, window, |this, _, done: &FieldDone, window, cx| {
            let typed = parse_hex(this.hex.read(cx).content()).filter(|_| done.keep);
            if let (Some(color), Some(change)) = (typed, this.change.clone()) {
                window.defer(cx, move |_, cx| change(Some(color), true, cx));
            }
            if !done.keep {
                this.close(window, cx);
            }
        });
        Self {
            open: false,
            hsv: (0.0, 0.0, 1.0),
            hex,
            drag: Rc::default(),
            color: None,
            change: None,
            _subscription: done,
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.open) {
            if let Some(color) = self.color {
                remember(color);
            }
            leave_field(window, cx);
            cx.notify();
        }
    }
}

/// A swatch that opens the picker. `on_change` gets the color as 0xRRGGBB
/// (`None` when "none" is allowed and chosen), and whether this begins a
/// change or goes on with a drag.
#[derive(IntoElement)]
pub(crate) struct ColorPicker {
    id: ElementId,
    value: Option<u32>,
    none: Option<SharedString>,
    on_change: Option<Change>,
}

impl ColorPicker {
    pub(crate) fn new(id: impl Into<ElementId>, value: impl Into<Option<u32>>) -> Self {
        Self { id: id.into(), value: value.into(), none: None, on_change: None }
    }

    /// Offers having no color, called this: "No fill".
    pub(crate) fn allow_none(mut self, name: impl Into<SharedString>) -> Self {
        self.none = Some(name.into());
        self
    }

    pub(crate) fn on_change(mut self, change: impl Fn(Option<u32>, bool, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(change));
        self
    }
}

/// A round color to click.
pub(crate) fn swatch(id: impl Into<ElementId>, color: u32, selected: bool, window: &Window) -> gpui::Stateful<gpui::Div> {
    let colors = window.theme().colors;
    div()
        .id(id)
        .flex_none()
        .size(px(20.))
        .rounded_full()
        .border_2()
        .border_color(if selected { colors.primary } else { colors.border })
        .bg(rgb(color))
        .cursor_pointer()
        .hover(|style| style.border_color(colors.muted_foreground))
}

/// A surface that gives where in it the mouse is dragged, 0 to 1 each way.
fn pad(
    part: Part,
    height: f32,
    drag: Rc<Cell<Option<Part>>>,
    paint: impl Fn(Bounds<Pixels>, &mut Window) + 'static,
    moved: impl Fn(f32, f32, bool, &mut App) + 'static,
) -> impl IntoElement {
    let moved = Rc::new(moved);
    div().h(px(height)).w_full().cursor_crosshair().child(
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                paint(bounds, window);
                let place = move |at: gpui::Point<Pixels>| {
                    let across = (at.x - bounds.left()) / bounds.size.width;
                    let down = (at.y - bounds.top()) / bounds.size.height;
                    (across.clamp(0., 1.), down.clamp(0., 1.))
                };
                window.on_mouse_event({
                    let (drag, moved) = (drag.clone(), moved.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                            drag.set(Some(part));
                            let (x, y) = place(event.position);
                            moved(x, y, true, cx);
                            cx.stop_propagation();
                        }
                    }
                });
                window.on_mouse_event({
                    let drag = drag.clone();
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.capture() || drag.get() != Some(part) {
                            return;
                        }
                        if event.pressed_button == Some(MouseButton::Left) {
                            let (x, y) = place(event.position);
                            moved(x, y, false, cx);
                        } else {
                            drag.set(None);
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                    if phase.capture() && drag.get() == Some(part) {
                        drag.set(None);
                    }
                });
            },
        )
        .size_full(),
    )
}

/// The ring that marks a place on a pad.
fn ring(at: gpui::Point<Pixels>, color: Hsla, window: &mut Window) {
    for (side, color) in [(14., gpui::white()), (10., color)] {
        let place = Bounds::centered_at(at, size(px(side), px(side)));
        window.paint_quad(fill(place, color).corner_radii(px(side / 2.)));
    }
}

fn paint_shades(bounds: Bounds<Pixels>, (h, s, v): Hsv, window: &mut Window) {
    let pure = hsla(h, 1., 0.5, 1.);
    let across = linear_gradient(90., linear_color_stop(gpui::white(), 0.), linear_color_stop(pure, 1.));
    let down = linear_gradient(
        180.,
        linear_color_stop(gpui::black().opacity(0.), 0.),
        linear_color_stop(gpui::black(), 1.),
    );
    window.paint_quad(fill(bounds, across).corner_radii(px(4.)));
    window.paint_quad(fill(bounds, down).corner_radii(px(4.)));
    let at = point(bounds.left() + bounds.size.width * s, bounds.top() + bounds.size.height * (1. - v));
    ring(at, rgb(to_rgb((h, s, v))).into(), window);
}

fn paint_hues(bounds: Bounds<Pixels>, h: f32, window: &mut Window) {
    let step = bounds.size.width / 6.;
    for part in 0..6 {
        let color = |at: i32| hsla((part + at) as f32 / 6., 1., 0.5, 1.);
        let place = Bounds::new(
            point(bounds.left() + step * part as f32, bounds.top() + px(2.)),
            size(step + px(0.5), bounds.size.height - px(4.)),
        );
        let shades = linear_gradient(90., linear_color_stop(color(0), 0.), linear_color_stop(color(1), 1.));
        window.paint_quad(fill(place, shades));
    }
    ring(point(bounds.left() + bounds.size.width * h, bounds.center().y), hsla(h, 1., 0.5, 1.), window);
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let state = window.use_keyed_state(self.id.clone(), cx, PickerState::new);
        let change = self.on_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let value = self.value;
        let hex_text = value.map(|value| format!("{value:06X}"));
        state.update(cx, |state, cx| {
            state.change = Some(change.clone());
            if state.color != value {
                state.color = value;
                // The hue of a gray is lost in its code: keep the one here.
                if let Some(value) = value.filter(|value| to_rgb(state.hsv) != *value) {
                    let hue = state.hsv.0;
                    state.hsv = to_hsv(value);
                    if state.hsv.1 == 0. || state.hsv.2 == 0. {
                        state.hsv.0 = hue;
                    }
                }
                if let Some(text) = hex_text.clone() {
                    state.hex.update(cx, |hex, cx| hex.set_content(text, cx));
                }
            }
        });
        let (open, hsv, hex, drag) = {
            let state = state.read(cx);
            (state.open, state.hsv, state.hex.clone(), state.drag.clone())
        };

        let panel = open.then(|| {
            let set = {
                let (state, change) = (state.clone(), change.clone());
                move |hsv: Hsv, begins: bool, cx: &mut App| {
                    state.update(cx, |state, cx| {
                        state.hsv = hsv;
                        cx.notify();
                    });
                    change(Some(to_rgb(hsv)), begins, cx);
                }
            };
            let current = state.clone();
            let shades = pad(
                Part::Shades,
                120.,
                drag.clone(),
                move |bounds, window| paint_shades(bounds, hsv, window),
                {
                    let (set, current) = (set.clone(), current.clone());
                    move |x, y, begins, cx| {
                        let hue = current.read(cx).hsv.0;
                        set((hue, x, 1. - y), begins, cx)
                    }
                },
            );
            let hues = pad(
                Part::Hues,
                14.,
                drag,
                move |bounds, window| paint_hues(bounds, hsv.0, window),
                move |x, _, begins, cx| {
                    let (_, s, v) = current.read(cx).hsv;
                    // On a gray no hue would show.
                    let (s, v) = if s < 0.05 || v < 0.05 { (1., 1.) } else { (s, v) };
                    set((x.min(0.999), s, v), begins, cx)
                },
            );
            let row = |name: &'static str, list: Vec<u32>, window: &Window| {
                div().flex().flex_wrap().gap(px(5.)).children(list.into_iter().enumerate().map(|(index, color)| {
                    let change = change.clone();
                    swatch((name, index), color, value == Some(color), window)
                        .on_click(move |_, _, cx| change(Some(color), true, cx))
                }))
            };
            let recent = RECENTS.lock().unwrap().clone();
            let outside = state.clone();
            let no_color = self.none.clone().map(|name| {
                let change = change.clone();
                Button::new("none", name)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, _, cx| change(None, true, cx))
            });
            popover(
                popover_surface(window)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2p5()
                    .w(px(244.))
                    .on_mouse_down_out(move |_, window, cx| {
                        outside.update(cx, |state, cx| state.close(window, cx));
                    })
                    .child(shades)
                    .child(hues)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_color(colors.muted_foreground).child("#"))
                            .child(div().flex_1().child(hex))
                            .children(no_color),
                    )
                    .child(row("preset", PRESETS.to_vec(), window))
                    .when(!recent.is_empty(), |this| {
                        this.child(div().text_color(colors.muted_foreground).child("Recent"))
                            .child(row("recent", recent, window))
                    }),
            )
        });

        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id(self.id)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(26.))
                    .px_1p5()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(if open { colors.ring } else { colors.border })
                    .bg(colors.background)
                    .text_xs()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.accent))
                    .child(match value {
                        Some(value) => div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(colors.border)
                            .bg(rgb(value))
                            .into_any_element(),
                        None => icon_view(Icon::Palette, 15., colors.muted_foreground).into_any_element(),
                    })
                    .child(match (hex_text, self.none) {
                        (Some(text), _) => SharedString::from(text),
                        (None, Some(none)) => none,
                        (None, None) => "Mixed".into(),
                    })
                    .when(!open, |this| {
                        this.on_click(move |_, _, cx| {
                            state.update(cx, |state, cx| {
                                state.open = true;
                                cx.notify();
                            })
                        })
                    }),
            )
            .children(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_way_there_and_back() {
        for color in PRESETS.into_iter().chain([0x123456, 0xFF00FF, 0x00FF00, 0x010203]) {
            assert_eq!(to_rgb(to_hsv(color)), color, "{color:06X}");
        }
        assert_eq!(parse_hex(" #fa0 "), Some(0xFFAA00));
        assert_eq!(parse_hex("0a84ff"), Some(0x0A84FF));
        assert_eq!(parse_hex("+a84ff"), None);
        assert_eq!(parse_hex("12"), None);
    }
}
