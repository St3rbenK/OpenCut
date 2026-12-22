//! What opens from a control, over everything else.

use gpui::{AnyElement, Div, FocusHandle, Global, Window, anchored, deferred, div, prelude::*, px};

use crate::theme::ActiveTheme;

/// The key context of open popovers: the window's shortcuts leave their
/// keys alone.
pub(crate) const POPOVER_CONTEXT: &str = "Popover";

/// Who has the keyboard when no field does.
pub(crate) struct KeyboardHome(pub FocusHandle);

impl Global for KeyboardHome {}

/// Gives the keyboard back to the window, so its shortcuts work again.
pub(crate) fn leave_field(window: &mut Window, cx: &mut gpui::App) {
    match cx.try_global::<KeyboardHome>().map(|home| home.0.clone()) {
        Some(home) => window.focus(&home),
        None => window.blur(),
    }
}

/// Shows `content` under the control whose `relative()` box this is added
/// to, moved to stay inside the window. It can't be used inside `modal`,
/// which is itself drawn last: use `dialog` there.
pub(crate) fn popover(content: impl IntoElement) -> AnyElement {
    div()
        .absolute()
        .left_0()
        .top_full()
        .mt_1()
        .child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(content)).with_priority(3))
        .into_any_element()
}

/// The look of a popover.
pub(crate) fn popover_surface(window: &Window) -> Div {
    let colors = window.theme().colors;
    div()
        .key_context(POPOVER_CONTEXT)
        .occlude()
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.popover)
        .text_color(colors.popover_foreground)
        .text_xs()
        .shadow_lg()
}
