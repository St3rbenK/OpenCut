mod browser;
mod inspector;
mod preview;
mod timeline;

pub(crate) use browser::Browser;
pub(crate) use inspector::Inspector;
pub(crate) use preview::Preview;
pub(crate) use timeline::Timeline;

use gpui::{App, ClickEvent, Entity, Window};

use crate::captions::{CaptionId, CaptionTrack, SelectMode};

/// Click handler that selects a caption: plain click selects it alone,
/// Cmd/Ctrl-click toggles it, Shift-click selects the range up to it.
pub(crate) fn select_caption_on_click(
    track: &Entity<CaptionTrack>,
    id: CaptionId,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let track = track.clone();
    move |event, _, cx| {
        let modifiers = event.modifiers();
        let mode = SelectMode::from_modifiers(modifiers.shift, modifiers.secondary());
        cx.stop_propagation();
        track.update(cx, |track, cx| {
            track.select(id, mode);
            cx.notify();
        });
    }
}
