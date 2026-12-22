//! The cards of a library: a picture with a name under it.

use gpui::{Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px};

use super::{Button, ButtonSize, ButtonVariant, one_line};
use crate::assets::Icon;
use crate::theme::ActiveTheme;

const GROUP: &str = "tile";

/// Rows of equal tiles, as many to a row as `columns`.
pub(crate) fn tile_grid(columns: u16) -> Div {
    div().grid().grid_cols(columns).gap_2().w_full()
}

/// A card: `picture` fills the frame at its top, `height` pixels high, and
/// `overlay` (`tile_action`, `tile_badge`) lies over it. Add `on_click`,
/// `on_drag` and a tooltip to what it returns.
pub(crate) fn tile(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    height: f32,
    picture: impl IntoElement,
    overlay: Vec<gpui::AnyElement>,
    selected: bool,
    window: &Window,
) -> Stateful<Div> {
    let colors = window.theme().colors;
    div()
        .id(id)
        .group(GROUP)
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(8.))
                .bg(colors.secondary)
                .border_2()
                .border_color(if selected { colors.primary } else { gpui::transparent_black() })
                .when(!selected, |this| {
                    this.group_hover(GROUP, |style| style.border_color(colors.muted_foreground.opacity(0.5)))
                })
                .child(picture)
                .children(overlay),
        )
        .child(
            one_line(label)
                .w_full()
                .px_0p5()
                .text_size(px(11.))
                .text_color(if selected { colors.foreground } else { colors.muted_foreground })
                .group_hover(GROUP, |style| style.text_color(colors.foreground)),
        )
}

/// A round button in a tile's lower right corner, there only under the
/// mouse: add to the timeline.
pub(crate) fn tile_action(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    div()
        .absolute()
        .right(px(4.))
        .bottom(px(4.))
        .invisible()
        .group_hover(GROUP, |style| style.visible())
        .child(
            Button::icon(id, icon, name)
                .size(ButtonSize::IconXSmall)
                .variant(ButtonVariant::Default)
                .on_click(move |_, window, cx| on_click(window, cx)),
        )
        .into_any_element()
}

/// Small words over a tile's lower left corner: how long a video is.
pub(crate) fn tile_badge(text: impl Into<SharedString>) -> gpui::AnyElement {
    div()
        .absolute()
        .left(px(4.))
        .bottom(px(4.))
        .px_1()
        .rounded(px(3.))
        .bg(gpui::black().opacity(0.65))
        .text_color(gpui::white())
        .text_size(px(10.))
        .child(text.into())
        .into_any_element()
}
