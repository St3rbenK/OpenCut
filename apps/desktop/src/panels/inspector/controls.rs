//! The pieces the inspector's pages are made of.

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement, SharedString, Window, div, prelude::*, px,
};

use crate::assets::Icon;
use crate::captions::Shared;
use crate::components::{
    Button, ButtonSize, ButtonVariant, ColorPicker, NumberField, SliderRange, SliderRow, icon_view, keyframe_button,
    one_line,
};
use crate::keyframes::Property;
use crate::project::Project;
use crate::theme::ActiveTheme;
use crate::video_track::ClipId;

/// Room for the keyframe buttons at the end of a row.
const KEYS_WIDTH: f32 = 52.;

pub(super) const fn range(min: f32, max: f32, rest: f32) -> SliderRange {
    SliderRange { min, max, rest }
}

/// The value all of `ids` have; `None` when they differ.
pub(super) fn shared<T: PartialEq>(ids: &[ClipId], get: impl Fn(ClipId) -> Option<T>) -> Option<T> {
    let mut values = ids.iter().filter_map(|id| get(*id));
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

pub(super) fn same<T>(value: Shared<T>) -> Option<T> {
    match value {
        Shared::Same(value) => Some(value),
        Shared::Mixed => None,
    }
}

/// One choice of `Page::chips`.
pub(super) struct Chip {
    pub label: SharedString,
    pub icon: Option<Icon>,
}

impl Chip {
    pub(super) fn new(label: impl Into<SharedString>, icon: impl Into<Option<Icon>>) -> Self {
        Self { label: label.into(), icon: icon.into() }
    }
}

/// What a page is drawn with.
#[derive(Clone, Copy)]
pub(super) struct Page<'a> {
    pub entity: &'a Entity<Project>,
    pub project: &'a Project,
    /// Too little width for a slider and keyframe buttons in one row.
    pub narrow: bool,
}

impl Page<'_> {
    /// For sliders and fields: gets the value and whether an undo step
    /// begins. A number may arrive as its field goes away: not in the
    /// project opened next.
    pub(super) fn live<T, F>(&self, change: F) -> impl Fn(T, bool, &mut App) + 'static + use<T, F>
    where
        T: 'static,
        F: Fn(&mut Project, T, bool, &mut Context<Project>) + 'static,
    {
        let (entity, generation) = (self.entity.clone(), self.project.generation());
        move |value, begins, cx| {
            entity.update(cx, |project, cx| {
                if project.generation() == generation {
                    change(project, value, begins, cx)
                }
            })
        }
    }

    /// For choices, by their place in the list.
    pub(super) fn pick<F>(&self, change: F) -> impl Fn(usize, &mut Window, &mut App) + 'static + use<F>
    where
        F: Fn(&mut Project, usize, &mut Context<Project>) + 'static,
    {
        let entity = self.entity.clone();
        move |index, _, cx| entity.update(cx, |project, cx| change(project, index, cx))
    }

    pub(super) fn toggle<F>(&self, change: F) -> impl Fn(bool, &mut Window, &mut App) + 'static + use<F>
    where
        F: Fn(&mut Project, bool, &mut Context<Project>) + 'static,
    {
        let entity = self.entity.clone();
        move |on, _, cx| entity.update(cx, |project, cx| change(project, on, cx))
    }

    pub(super) fn click<F>(&self, change: F) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<F>
    where
        F: Fn(&mut Project, &mut Context<Project>) + 'static,
    {
        let entity = self.entity.clone();
        move |_, _, cx| entity.update(cx, |project, cx| change(project, cx))
    }

    fn label_width(&self) -> f32 {
        if self.narrow { 64. } else { 76. }
    }

    /// A slider with its name and number; `keys` goes at the end of the
    /// row, or beside the name when the panel is narrow.
    pub(super) fn slider(
        &self,
        id: (&'static str, u64),
        label: &'static str,
        value: Option<f32>,
        range: SliderRange,
        keys: Option<AnyElement>,
        window: &Window,
        set: impl FnOnce(SliderRow) -> SliderRow,
    ) -> AnyElement {
        let Some(keys) = keys else {
            return set(SliderRow::new(id, label, value, range).label_width(self.label_width())).into_any_element();
        };
        if self.narrow {
            let row = set(SliderRow::new(id, "", value, range).label_width(0.));
            return div()
                .flex()
                .flex_col()
                .child(self.named(label, window).justify_between().child(keys))
                // Over the gap after the empty name.
                .child(div().ml(px(-8.)).child(row))
                .into_any_element();
        }
        let row = set(SliderRow::new(id, label, value, range).label_width(self.label_width()));
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(row))
            .child(keys)
            .into_any_element()
    }

    /// A row that begins with the name of a setting.
    pub(super) fn named(&self, label: &'static str, window: &Window) -> gpui::Div {
        div().flex().items_center().gap_2().w_full().min_h(px(24.)).text_xs().child(
            one_line(label)
                .flex_none()
                .w(px(self.label_width()))
                .text_color(window.theme().colors.muted_foreground),
        )
    }

    /// Two numbers side by side, in percent: a place, or a size.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pair(
        &self,
        id: (&'static str, u64),
        label: &'static str,
        names: [&'static str; 2],
        values: [Option<f32>; 2],
        limits: (f32, f32),
        keys: Option<AnyElement>,
        window: &Window,
        change: impl Fn(usize, f32, &mut App) + Clone + 'static,
    ) -> AnyElement {
        let muted = window.theme().colors.muted_foreground;
        let fields = div().flex().flex_1().justify_end().items_center().gap_1p5().children([0, 1].map(|axis| {
            let change = change.clone();
            let number = SharedString::from(format!("{}-{}-{axis}", id.0, id.1));
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(muted).child(names[axis]))
                .child(
                    NumberField::new(number, values[axis], limits.0, limits.1)
                        .scale(100.)
                        .unit("%")
                        .width(if self.narrow { 48. } else { 56. })
                        .on_change(move |value, _, cx| change(axis, value, cx)),
                )
        }));
        if self.narrow {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(self.named(label, window).justify_between().children(keys))
                .child(div().flex().text_xs().child(fields))
                .into_any_element();
        }
        self.named(label, window).child(fields).children(keys.map(|keys| div().ml(px(-4.)).child(keys))).into_any_element()
    }

    /// Previous keyframe, the diamond, next keyframe.
    pub(super) fn keys(&self, clip: ClipId, property: Property, window: &Window) -> AnyElement {
        let any = self.project.is_keyframed(clip, property);
        let colors = window.theme().colors;
        let jump = |forward: bool| {
            let (icon, name) =
                if forward { (Icon::ChevronRight, "Next keyframe") } else { (Icon::ChevronLeft, "Previous keyframe") };
            let at = self.project.time_in(clip);
            let video = &self.project.video;
            let there = if forward {
                video.next_keyframe(clip, Some(property), at)
            } else {
                video.previous_keyframe(clip, Some(property), at)
            };
            let id = SharedString::from(format!("{forward}-{property:?}"));
            let button = div().id(id).flex().flex_none().items_center().justify_center().w(px(16.)).h(px(20.));
            if there.is_none() {
                return button.when(any, |this| this.child(icon_view(icon, 12., colors.muted_foreground.opacity(0.35))));
            }
            button
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|style| style.bg(colors.accent))
                .child(icon_view(icon, 12., colors.muted_foreground))
                .tooltip(move |_, cx| crate::components::Tooltip::view(name.into(), None, cx))
                .on_click(self.click(move |project, cx| project.seek_keyframe(clip, Some(property), forward, cx)))
        };
        let entity = self.entity.clone();
        let diamond = keyframe_button(
            SharedString::from(format!("key-{property:?}")),
            self.project.keyframe_here(clip, property),
            any,
            window,
            move |_, cx| entity.update(cx, |project, cx| project.toggle_keyframe(clip, property, cx)),
        );
        div()
            .flex()
            .flex_none()
            .w(px(KEYS_WIDTH))
            .child(jump(false))
            .child(diamond)
            .child(jump(true))
            .into_any_element()
    }

    /// Keeps a row as long as its neighbours that have keyframe buttons.
    pub(super) fn no_keys(&self) -> Option<AnyElement> {
        (!self.narrow).then(|| div().flex_none().w(px(KEYS_WIDTH)).into_any_element())
    }

    /// A grid of choices, one of them on.
    pub(super) fn chips(
        &self,
        id: &'static str,
        chips: Vec<Chip>,
        selected: Option<usize>,
        window: &Window,
        pick: impl Fn(&mut Project, usize, &mut Context<Project>) + 'static,
    ) -> AnyElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let pick = std::rc::Rc::new(pick);
        div()
            .grid()
            .grid_cols(if self.narrow { 2 } else { 3 })
            .gap_1p5()
            .children(chips.into_iter().enumerate().map(|(index, chip)| {
                let on = selected == Some(index);
                let pick = pick.clone();
                div()
                    .id((id, index))
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap_1p5()
                    .h(px(28.))
                    .map(|this| if self.narrow { this.px_1p5().text_size(px(11.)) } else { this.px_2().text_xs() })
                    .rounded(theme.radius)
                    .border_1()
                    .cursor_pointer()
                    .map(|this| {
                        if on {
                            this.bg(colors.primary.opacity(0.16))
                                .border_color(colors.primary)
                                .font_weight(FontWeight::MEDIUM)
                        } else {
                            this.bg(colors.secondary)
                                .border_color(gpui::transparent_black())
                                .hover(|style| style.bg(colors.accent))
                        }
                    })
                    .when_some(chip.icon, |this, icon| {
                        this.child(icon_view(icon, 13., if on { colors.primary } else { colors.muted_foreground }))
                    })
                    .child(one_line(chip.label).flex_1())
                    // The one already on would only leave an empty undo step.
                    .when(!on, |this| this.on_click(self.click(move |project, cx| pick(project, index, cx))))
            }))
            .into_any_element()
    }

    /// The name of a color, and the picker at the right.
    pub(super) fn color(
        &self,
        id: (&'static str, u64),
        label: &'static str,
        value: Option<u32>,
        none: Option<&'static str>,
        window: &Window,
        change: impl Fn(&mut Project, Option<u32>, bool, &mut Context<Project>) + 'static,
    ) -> AnyElement {
        let picker = ColorPicker::new(id, value).on_change(self.live(change));
        self.named(label, window)
            .justify_between()
            .child(match none {
                Some(none) => picker.allow_none(none),
                None => picker,
            })
            .into_any_element()
    }
}

/// A sentence that explains.
pub(super) fn note(text: impl Into<SharedString>, window: &Window) -> AnyElement {
    let colors = window.theme().colors;
    div().text_size(px(11.)).text_color(colors.muted_foreground).child(text.into()).into_any_element()
}

/// The quiet button most actions of the inspector use.
pub(super) fn action(id: &'static str, icon: Icon, label: impl Into<SharedString>) -> Button {
    Button::new(id, label).with_icon(icon).size(ButtonSize::Small).variant(ButtonVariant::Secondary)
}

/// The small reset button in the title of a section.
pub(super) fn reset(id: &'static str, name: &'static str, needed: bool) -> Button {
    Button::icon(id, Icon::RotateCcw, name).size(ButtonSize::IconXSmall).disabled(!needed)
}

/// Buttons side by side, wrapping where they don't fit.
pub(super) fn buttons(children: impl IntoIterator<Item = impl IntoElement>) -> AnyElement {
    div().flex().flex_wrap().gap_1p5().children(children).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_shared_only_when_all_have_it() {
        assert_eq!(shared(&[1, 2], |_| Some(5)), Some(5));
        assert_eq!(shared(&[1, 2], Some), None);
        // What doesn't apply to a clip doesn't count.
        assert_eq!(shared(&[1, 2], |id| (id == 2).then_some(7)), Some(7));
        assert_eq!(shared(&[], |_| Some(1)), None);
    }
}
