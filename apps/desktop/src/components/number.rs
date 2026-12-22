//! Numbers one can type, alone or beside a slider.

use std::rc::Rc;

use gpui::{
    App, Context, ElementId, Entity, Focusable, KeyDownEvent, SharedString, Subscription, Window, div, prelude::*, px,
};

use super::popover::leave_field;
use super::{FieldDone, SliderDrag, SliderRange, TextInput, Tooltip, icon_view, one_line, slider};
use crate::assets::Icon;
use crate::theme::ActiveTheme;

/// Gets the value and whether this begins a change, as `slider` gives them.
type Change = Rc<dyn Fn(f32, bool, &mut App)>;

struct NumberState {
    input: Entity<TextInput>,
    editing: bool,
    /// As last drawn: what Enter does.
    commit: Option<Rc<dyn Fn(&str, &mut App)>>,
    _subscriptions: [Subscription; 3],
}

impl NumberState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("", cx).bare());
        let done = cx.subscribe_in(&input, window, |this, _, done: &FieldDone, window, cx| {
            this.finish(done.keep, window, cx);
        });
        let focus = input.read(cx).focus_handle(cx);
        let left = cx.on_blur(&focus, window, |this, window, cx| this.finish(true, window, cx));
        // A click that selects something else takes the field away with it,
        // and the field is never told that it lost the keyboard.
        let gone = cx.on_release_in(window, |this, _, cx| {
            if let Some(commit) = this.commit.take().filter(|_| this.editing) {
                let text = this.input.read(cx).content().to_string();
                commit(&text, cx);
            }
        });
        Self { input, editing: false, commit: None, _subscriptions: [done, left, gone] }
    }

    fn begin(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        self.input.update(cx, |input, cx| {
            input.set_content(text, cx);
            input.select_everything(cx);
        });
        window.focus(&self.input.focus_handle(cx));
        cx.notify();
    }

    fn finish(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.editing) {
            return;
        }
        if self.input.focus_handle(cx).is_focused(window) {
            leave_field(window, cx);
        }
        if let Some(commit) = self.commit.clone().filter(|_| keep) {
            let text = self.input.read(cx).content().to_string();
            window.defer(cx, move |_, cx| commit(&text, cx));
        }
        cx.notify();
    }
}

/// "1,5" and "50 %" count as well.
fn parse(text: &str) -> Option<f32> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    let number = text.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').trim();
    number.parse::<f32>().ok().filter(|value| value.is_finite())
}

fn written(value: f32, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    // Not "-0".
    if text.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') {
        return text.trim_start_matches('-').to_string();
    }
    text
}

/// A small box with a number: click to type another. Enter or a click
/// elsewhere keeps it, Escape doesn't, up and down change it by one.
#[derive(IntoElement)]
pub(crate) struct NumberField {
    id: ElementId,
    value: Option<f32>,
    min: f32,
    max: f32,
    scale: f32,
    decimals: usize,
    unit: SharedString,
    width: f32,
    on_change: Option<Change>,
}

impl NumberField {
    /// `None` shows a dash: several values.
    pub(crate) fn new(id: impl Into<ElementId>, value: impl Into<Option<f32>>, min: f32, max: f32) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            min,
            max,
            scale: 1.0,
            decimals: 0,
            unit: "".into(),
            width: 52.,
            on_change: None,
        }
    }

    /// Shows the value times this: 100 for percents.
    pub(crate) fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub(crate) fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub(crate) fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Always a change of its own: the second argument is true.
    pub(crate) fn on_change(mut self, change: impl Fn(f32, bool, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(change));
        self
    }
}

impl RenderOnce for NumberField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let state = window.use_keyed_state(self.id.clone(), cx, NumberState::new);
        let (min, max, scale, decimals) = (self.min, self.max, self.scale, self.decimals);
        let shown = self.value.map(|value| written(value * scale, decimals));
        let (before, change) = (shown.clone(), self.on_change.clone());
        let commit: Rc<dyn Fn(&str, &mut App)> = Rc::new(move |text, cx| {
            // Untouched, or rounded as it was shown: nothing to change.
            if before.as_deref() == Some(text.trim()) {
                return;
            }
            if let (Some(typed), Some(change)) = (parse(text), &change) {
                change((typed / scale).clamp(min, max), true, cx);
            }
        });
        let (editing, input) = state.update(cx, |state, _| {
            state.commit = Some(commit.clone());
            (state.editing, state.input.clone())
        });
        let text = shown.clone().map_or("–".to_string(), |shown| format!("{shown}{}", self.unit));
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .w(px(self.width))
            .h(px(22.))
            .px_1p5()
            .rounded(px(4.))
            .border_1()
            .bg(colors.background)
            .border_color(if editing { colors.ring } else { colors.border.opacity(0.7) })
            .text_xs()
            .overflow_hidden()
            .map(|this| {
                if editing {
                    return this.child(input.clone()).on_key_down(move |event: &KeyDownEvent, _, cx| {
                        let step = match event.keystroke.key.as_str() {
                            "up" => 1.0,
                            "down" => -1.0,
                            _ => return,
                        };
                        cx.stop_propagation();
                        let Some(typed) = parse(input.read(cx).content()) else {
                            return;
                        };
                        let step = if decimals > 0 { step / 10.0 } else { step };
                        let text = written((typed + step).clamp(min * scale, max * scale), decimals);
                        input.update(cx, |input, cx| input.set_content(text.clone(), cx));
                        commit(&text, cx);
                    });
                }
                this.cursor_text().hover(|style| style.border_color(colors.muted_foreground.opacity(0.5))).child(text).on_click(
                    move |_, window, cx| {
                        let text = shown.clone().unwrap_or_default();
                        state.update(cx, |state, cx| state.begin(text, window, cx));
                    },
                )
            })
    }
}

type Click = Box<dyn Fn(&mut Window, &mut App)>;

/// Diamond button: filled where there is a keyframe, colored where the
/// value has any.
pub(crate) fn keyframe_button(
    id: impl Into<ElementId>,
    here: bool,
    any: bool,
    window: &Window,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let colors = window.theme().colors;
    let color = if here || any { colors.primary } else { colors.muted_foreground };
    let name = if here { "Remove the keyframe here" } else { "Add a keyframe here" };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|style| style.bg(colors.accent))
        .child(icon_view(if here { Icon::DiamondFill } else { Icon::Diamond }, 11., color))
        .tooltip(move |_, cx| Tooltip::view(name.into(), None, cx))
        .on_click(move |_, window, cx| on_click(window, cx))
}

/// One setting: its name, a slider, the number (which can be typed) and,
/// if wanted, a keyframe diamond. A double click on the name or the slider
/// goes back to `range.rest`.
#[derive(IntoElement)]
pub(crate) struct SliderRow {
    id: ElementId,
    label: SharedString,
    value: Option<f32>,
    range: SliderRange,
    limits: Option<(f32, f32)>,
    scale: f32,
    decimals: usize,
    unit: SharedString,
    label_width: f32,
    keyframe: Option<(bool, bool, Click)>,
    on_change: Option<Change>,
}

impl SliderRow {
    /// `None` as the value means several: it shows a dash.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<Option<f32>>,
        range: SliderRange,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            range,
            limits: None,
            scale: 1.0,
            decimals: 0,
            unit: "".into(),
            label_width: 76.,
            keyframe: None,
            on_change: None,
        }
    }

    /// Shows 0..1 as 0 % to 100 %.
    pub(crate) fn percent(mut self) -> Self {
        (self.scale, self.unit) = (100.0, "%".into());
        self
    }

    /// Shows the value times this.
    pub(crate) fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub(crate) fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub(crate) fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// Typed numbers may go further than the slider.
    pub(crate) fn limits(mut self, min: f32, max: f32) -> Self {
        self.limits = Some((min, max));
        self
    }

    pub(crate) fn label_width(mut self, width: f32) -> Self {
        self.label_width = width;
        self
    }

    /// `here`: a keyframe at the playhead. `any`: keyframes somewhere.
    pub(crate) fn keyframe(
        mut self,
        here: bool,
        any: bool,
        toggle: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.keyframe = Some((here, any, Box::new(toggle)));
        self
    }

    /// Gets the value, and whether this begins a change (start an undo
    /// step) or goes on with one.
    pub(crate) fn on_change(mut self, change: impl Fn(f32, bool, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(change));
        self
    }
}

impl RenderOnce for SliderRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = window.theme().colors;
        let SliderRange { min, max, rest } = self.range;
        let change = self.on_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        window.with_id(self.id.clone(), |window| {
            let drag = window.use_keyed_state("drag", cx, |_, _| SliderDrag::default()).read(cx).clone();
            let (reset, slide) = (change.clone(), change.clone());
            let range = SliderRange { min, max, rest };
            let (low, high) = self.limits.unwrap_or((min, max));
            div()
                .id(self.id)
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .h(px(24.))
                .text_xs()
                .child(
                    one_line(self.label)
                        .id("name")
                        .flex_none()
                        .w(px(self.label_width))
                        .text_color(colors.muted_foreground)
                        .on_click(move |event, _, cx| {
                            if event.click_count() == 2 {
                                reset(rest, true, cx);
                            }
                        }),
                )
                .child(div().flex_1().min_w(px(40.)).child(slider(
                    "slider",
                    self.value.unwrap_or(rest),
                    range,
                    &drag,
                    window,
                    move |value, begins, cx| slide(value, begins, cx),
                )))
                .child(
                    NumberField::new("number", self.value, low, high)
                        .scale(self.scale)
                        .decimals(self.decimals)
                        .unit(self.unit)
                        .on_change(move |value, begins, cx| change(value, begins, cx)),
                )
                .when_some(self.keyframe, |this, (here, any, toggle)| {
                    this.child(keyframe_button("keyframe", here, any, window, toggle))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_are_read_kindly() {
        assert_eq!(parse(" 1,5 "), Some(1.5));
        assert_eq!(parse("-30°"), Some(-30.0));
        assert_eq!(parse("80 %"), Some(80.0));
        assert_eq!(parse("fast"), None);
        assert_eq!(parse(""), None);
        assert_eq!(written(-0.001, 1), "0.0");
        assert_eq!(written(-12.34, 1), "-12.3");
    }
}
