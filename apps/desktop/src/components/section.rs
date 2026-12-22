//! A titled part of a panel that folds away, and remembers it.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, prelude::*, px};

use super::icon_view;
use crate::assets::Icon;
use crate::theme::ActiveTheme;

/// The sections opened or closed by hand, for as long as the app runs.
static OPEN: Mutex<Option<HashMap<&'static str, bool>>> = Mutex::new(None);

#[derive(IntoElement)]
pub(crate) struct Section {
    id: &'static str,
    title: SharedString,
    icon: Option<Icon>,
    action: Option<AnyElement>,
    open: bool,
    children: Vec<AnyElement>,
}

impl Section {
    /// Open at first. `id` must be unique in the app.
    pub(crate) fn new(id: &'static str, title: impl Into<SharedString>) -> Self {
        Self { id, title: title.into(), icon: None, action: None, open: true, children: Vec::new() }
    }

    pub(crate) fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Folded until opened by hand.
    pub(crate) fn closed(mut self) -> Self {
        self.open = false;
        self
    }

    /// Something at the right of the title: a reset button, a switch.
    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let colors = window.theme().colors;
        let chosen = OPEN.lock().unwrap().as_ref().and_then(|open| open.get(self.id).copied());
        let open = chosen.unwrap_or(self.open);
        let id = self.id;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .px_3()
                    .gap_2()
                    .child(
                        div()
                            .id((id, 0usize))
                            .flex()
                            .flex_1()
                            .h_full()
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(icon_view(
                                if open { Icon::ChevronDown } else { Icon::ChevronRight },
                                13.,
                                colors.muted_foreground,
                            ))
                            .when_some(self.icon, |this, icon| {
                                this.child(icon_view(icon, 14., colors.muted_foreground))
                            })
                            .child(self.title)
                            .on_click(move |_, window, _| {
                                OPEN.lock().unwrap().get_or_insert_default().insert(id, !open);
                                window.refresh();
                            }),
                    )
                    .children(self.action),
            )
            .when(open, |this| {
                this.child(div().flex().flex_col().gap_2p5().px_3().pt_0p5().pb_3().children(self.children))
            })
    }
}
