//! Rows of tabs: icons with their names for a panel, words for its pages.

use std::rc::Rc;

use gpui::{App, FontWeight, SharedString, Stateful, Window, div, prelude::*, px};

use super::icon_view;
use crate::assets::Icon;
use crate::theme::ActiveTheme;

/// A panel's tabs: an icon over its name. They scroll sideways when the
/// panel is narrow.
pub(crate) fn icon_tabs(
    id: &'static str,
    tabs: &[(Icon, SharedString)],
    selected: usize,
    window: &Window,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let theme = *window.theme();
    let colors = theme.colors;
    let pick = Rc::new(pick);
    div().id(id).flex().flex_none().gap_0p5().px_1p5().py_1p5().overflow_x_scroll().children(
        tabs.iter().enumerate().map(|(index, (icon, name))| {
            let pick = pick.clone();
            let on = index == selected;
            let color = if on { colors.primary } else { colors.muted_foreground };
            div()
                .id((id, index))
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .h(px(46.))
                .min_w(px(58.))
                .px_1()
                .rounded(theme.radius)
                .text_size(px(11.))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(if on { colors.foreground } else { colors.muted_foreground })
                .when(on, |this| this.bg(colors.accent.opacity(0.7)).font_weight(FontWeight::MEDIUM))
                .when(!on, |this| this.hover(|style| style.bg(colors.muted.opacity(0.6))))
                .child(icon_view(*icon, 17., color))
                .child(name.clone())
                .on_click(move |_, window, cx| pick(index, window, cx))
        }),
    )
}

/// The pages of a panel: words, the open one underlined.
pub(crate) fn text_tabs(
    id: &'static str,
    tabs: &[SharedString],
    selected: usize,
    window: &Window,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let colors = window.theme().colors;
    let pick = Rc::new(pick);
    div()
        .id(id)
        .flex()
        .flex_none()
        .h(px(38.))
        .px_2()
        .gap_1()
        .border_b_1()
        .border_color(colors.border)
        .overflow_x_scroll()
        .children(tabs.iter().enumerate().map(|(index, name)| {
            let pick = pick.clone();
            let on = index == selected;
            div()
                .id((id, index))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .px_2()
                .text_xs()
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(if on { colors.foreground } else { colors.muted_foreground })
                .hover(|style| style.text_color(colors.foreground))
                .child(name.clone())
                .when(on, |this| {
                    this.child(
                        div().absolute().bottom_0().left_2().right_2().h(px(2.)).rounded_full().bg(colors.primary),
                    )
                })
                .on_click(move |_, window, cx| pick(index, window, cx))
        }))
}
