use gpui::{App, Context, Entity, FocusHandle, KeyBinding, Window, actions, div, prelude::*};

use crate::captions::CaptionTrack;
use crate::panels::{Browser, Inspector, Preview, Timeline};
use crate::theme::ActiveTheme;

actions!(
    opencut,
    [
        SelectAllCaptions,
        ClearCaptionSelection,
        DeleteSelectedCaptions
    ]
);

const KEY_CONTEXT: &str = "Shell";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-a", SelectAllCaptions, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", ClearCaptionSelection, Some(KEY_CONTEXT)),
        KeyBinding::new("backspace", DeleteSelectedCaptions, Some(KEY_CONTEXT)),
        KeyBinding::new("delete", DeleteSelectedCaptions, Some(KEY_CONTEXT)),
    ]);
}

// Panels are entities created once in `new`, not via `cx.new` inline in
// `render`, so each keeps its own state across renders instead of being
// torn down and rebuilt on every frame. They all share one caption track.
pub(crate) struct Shell {
    focus_handle: FocusHandle,
    track: Entity<CaptionTrack>,
    browser: Entity<Browser>,
    preview: Entity<Preview>,
    inspector: Entity<Inspector>,
    timeline: Entity<Timeline>,
}

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let track = cx.new(|_| CaptionTrack::demo());
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        Self {
            focus_handle,
            browser: cx.new(|cx| Browser::new(track.clone(), cx)),
            preview: cx.new(|cx| Preview::new(track.clone(), cx)),
            inspector: cx.new(|cx| Inspector::new(track.clone(), cx)),
            timeline: cx.new(|cx| Timeline::new(track.clone(), cx)),
            track,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let track = self.track.clone();

        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action({
                let track = track.clone();
                move |_: &SelectAllCaptions, _, cx| {
                    track.update(cx, |track, cx| {
                        track.select_all();
                        cx.notify();
                    })
                }
            })
            .on_action({
                let track = track.clone();
                move |_: &ClearCaptionSelection, _, cx| {
                    track.update(cx, |track, cx| {
                        track.clear_selection();
                        cx.notify();
                    })
                }
            })
            .on_action(move |_: &DeleteSelectedCaptions, _, cx| {
                track.update(cx, |track, cx| {
                    track.delete_selected();
                    cx.notify();
                })
            })
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(
                div()
                    .flex()
                    .h_2_3()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(self.browser.clone())
                    .child(self.preview.clone())
                    .child(self.inspector.clone()),
            )
            .child(self.timeline.clone())
    }
}
