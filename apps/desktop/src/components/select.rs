//! A dropdown list: scrolls, searches, and can show each font in itself.

use std::rc::Rc;

use gpui::{
    App, Context, ElementId, Entity, FocusHandle, Focusable, KeyDownEvent, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};

use super::popover::{leave_field, popover, popover_surface};
use super::{FieldDone, TextChanged, TextInput, icon_view, one_line};
use crate::assets::Icon;
use crate::theme::ActiveTheme;

const ROW: f32 = 28.;
const ROWS_SHOWN: usize = 10;

#[derive(Clone, Debug, Default)]
pub(crate) struct SelectOption {
    pub label: SharedString,
    /// Write the label in this font family.
    pub font: Option<SharedString>,
    pub icon: Option<Icon>,
    /// Softer words at the right.
    pub detail: Option<SharedString>,
}

impl<T: Into<SharedString>> From<T> for SelectOption {
    fn from(label: T) -> Self {
        Self { label: label.into(), ..Self::default() }
    }
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

struct SelectState {
    open: bool,
    keys: FocusHandle,
    query: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    /// The row the arrow keys are on, among those found.
    row: usize,
    /// As last drawn, for Enter in the search field.
    found: Rc<Vec<usize>>,
    pick: Option<Pick>,
    _subscriptions: [Subscription; 2],
}

impl SelectState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| TextInput::new("Search", cx));
        let changed = cx.subscribe(&query, |this, _, _: &TextChanged, cx| {
            this.row = 0;
            this.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        });
        let done = cx.subscribe_in(&query, window, |this, _, done: &FieldDone, window, cx| {
            if done.keep { this.choose(this.row, window, cx) } else { this.close(window, cx) }
        });
        Self {
            open: false,
            keys: cx.focus_handle(),
            query,
            scroll: UniformListScrollHandle::new(),
            row: 0,
            found: Rc::default(),
            pick: None,
            _subscriptions: [changed, done],
        }
    }

    fn show(&mut self, selected: Option<usize>, searchable: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.row = selected.unwrap_or(0);
        self.query.update(cx, |query, cx| query.set_content("", cx));
        if searchable {
            window.focus(&self.query.focus_handle(cx));
        } else {
            window.focus(&self.keys);
        }
        self.scroll.scroll_to_item(self.row, ScrollStrategy::Center);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            leave_field(window, cx);
            cx.notify();
        }
    }

    fn choose(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        if let (Some(index), Some(pick)) = (self.found.get(row).copied(), self.pick.clone()) {
            // The change may read this list again.
            window.defer(cx, move |window, cx| pick(index, window, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.found.len().saturating_sub(1);
        match event.keystroke.key.as_str() {
            "down" => self.row = (self.row + 1).min(last),
            "up" => self.row = self.row.saturating_sub(1),
            "enter" => return self.choose(self.row, window, cx),
            "escape" => return self.close(window, cx),
            _ => return,
        }
        self.scroll.scroll_to_item(self.row, ScrollStrategy::Top);
        cx.stop_propagation();
        cx.notify();
    }
}

/// A button that shows the choice and opens the list. Give long lists as an
/// `Rc` kept between draws.
#[derive(IntoElement)]
pub(crate) struct Select {
    id: ElementId,
    options: Rc<[SelectOption]>,
    selected: Option<usize>,
    placeholder: SharedString,
    icon: Option<Icon>,
    searchable: bool,
    width: Option<f32>,
    pick: Option<Pick>,
}

impl Select {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        options: impl Into<Rc<[SelectOption]>>,
        selected: Option<usize>,
    ) -> Self {
        Self {
            id: id.into(),
            options: options.into(),
            selected,
            placeholder: "Mixed".into(),
            icon: None,
            searchable: false,
            width: None,
            pick: None,
        }
    }

    /// Shown when nothing is selected; "Mixed" otherwise.
    pub(crate) fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub(crate) fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// In pixels; the whole width it is given otherwise.
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub(crate) fn on_pick(mut self, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }
}

fn found(options: &[SelectOption], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let matches = |option: &SelectOption| query.is_empty() || option.label.to_lowercase().contains(&query);
    (0..options.len()).filter(|index| matches(&options[*index])).collect()
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let state = window.use_keyed_state(self.id.clone(), cx, SelectState::new);
        let open = state.read(cx).open;
        let (selected, searchable, options) = (self.selected, self.searchable, self.options);
        let chosen = selected.and_then(|index| options.get(index));
        let label = chosen.map_or(self.placeholder.clone(), |option| option.label.clone());
        let icon = self.icon.or(chosen.and_then(|option| option.icon));

        let list = open.then(|| {
            let found = Rc::new(found(&options, state.read(cx).query.read(cx).content()));
            let (scroll, query, keys, row) = state.update(cx, |state, _| {
                state.found = found.clone();
                state.pick = self.pick.clone();
                (state.scroll.clone(), state.query.clone(), state.keys.clone(), state.row)
            });
            let rows = {
                let (state, shown) = (state.clone(), found.clone());
                uniform_list("options", shown.len(), move |range, _, _| {
                    range
                        .map(|at| {
                            let index = shown[at];
                            let option = &options[index];
                            let state = state.clone();
                            div()
                                .id(at)
                                .flex()
                                .items_center()
                                .gap_2()
                                .w_full()
                                .h(px(ROW))
                                .px_2()
                                .rounded(px(5.))
                                .cursor_pointer()
                                .when(at == row, |this| this.bg(colors.accent))
                                .hover(|style| style.bg(colors.accent))
                                .when_some(option.icon, |this, icon| {
                                    this.child(icon_view(icon, 14., colors.muted_foreground))
                                })
                                .child(
                                    one_line(option.label.clone())
                                        .flex_1()
                                        .when_some(option.font.clone(), |this, font| {
                                            this.font_family(font).text_sm()
                                        }),
                                )
                                .when_some(option.detail.clone(), |this, detail| {
                                    this.child(div().text_color(colors.muted_foreground).child(detail))
                                })
                                .when(selected == Some(index), |this| {
                                    this.child(icon_view(Icon::Check, 13., colors.primary))
                                })
                                .on_click(move |_, window, cx| {
                                    state.update(cx, |state, cx| state.choose(at, window, cx));
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .track_scroll(scroll)
                .h(px(ROW * found.len().clamp(1, ROWS_SHOWN) as f32))
                .w_full()
            };
            let nothing = found.is_empty();
            let (outside, keyed) = (state.clone(), state.clone());
            popover(
                popover_surface(window)
                    .track_focus(&keys)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_1()
                    .w(px(self.width.unwrap_or(0.).max(if searchable { 220. } else { 180. })))
                    .on_key_down(move |event, window, cx| {
                        keyed.update(cx, |state, cx| state.key(event, window, cx));
                    })
                    .on_mouse_down_out(move |_, window, cx| {
                        outside.update(cx, |state, cx| state.close(window, cx));
                    })
                    .when(searchable, |this| this.child(query))
                    .child(if nothing {
                        div()
                            .px_2()
                            .py_1p5()
                            .text_color(colors.muted_foreground)
                            .child("Nothing found")
                            .into_any_element()
                    } else {
                        rows.into_any_element()
                    }),
            )
        });

        div()
            .relative()
            .map(|this| match self.width {
                Some(width) => this.w(px(width)).flex_none(),
                None => this.w_full(),
            })
            .child(
                div()
                    .id(self.id)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .w_full()
                    .h(px(28.))
                    .px_2()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(if open { colors.ring } else { colors.border })
                    .bg(colors.background)
                    .text_xs()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.accent))
                    .when_some(icon, |this, icon| this.child(icon_view(icon, 14., colors.muted_foreground)))
                    .child(
                        one_line(label)
                            .flex_1()
                            .when(selected.is_none(), |this| this.text_color(colors.muted_foreground)),
                    )
                    .child(icon_view(Icon::ChevronsUpDown, 12., colors.muted_foreground))
                    .when(!open, |this| {
                        this.on_click(move |_, window, cx| {
                            state.update(cx, |state, cx| state.show(selected, searchable, window, cx));
                        })
                    }),
            )
            .children(list)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_case_and_spaces_around() {
        let options: Vec<SelectOption> = ["Inter", "Noto Sans", "noto serif"].map(Into::into).into();
        assert_eq!(found(&options, " NOTO "), [1, 2]);
        assert_eq!(found(&options, ""), [0, 1, 2]);
        assert!(found(&options, "arial").is_empty());
    }
}
