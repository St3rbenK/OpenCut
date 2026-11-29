use gpui::{Context, Entity, FontWeight, Window, div, prelude::*, px, rgb, rgba};

use crate::captions::{CaptionPosition, CaptionTrack};
use crate::panels::select_caption_on_click;
use crate::theme::ActiveTheme;

/// Shows the captions under the playhead in a 16:9 frame.
pub(crate) struct Preview {
    track: Entity<CaptionTrack>,
}

impl Preview {
    pub(crate) fn new(track: Entity<CaptionTrack>, cx: &mut Context<Self>) -> Self {
        cx.observe(&track, |_, _, cx| cx.notify()).detach();
        Self { track }
    }
}

/// Preview frame size; caption font sizes are scaled from a 1080p frame.
const FRAME_WIDTH: f32 = 640.;
const FRAME_HEIGHT: f32 = 360.;
const SCALE: f32 = FRAME_HEIGHT / 1080.;

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let track = self.track.read(cx);
        let playhead = track.playhead;

        let mut slots: [Vec<_>; 3] = Default::default();
        for caption in track.active_at(playhead) {
            let style = caption.style;
            let slot = match style.position {
                CaptionPosition::Top => 0,
                CaptionPosition::Middle => 1,
                CaptionPosition::Bottom => 2,
            };
            let selected = track.is_selected(caption.id);
            slots[slot].push(
                div()
                    .id(("preview-caption", caption.id))
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .text_center()
                    .text_size(px((style.font_size * SCALE * 2.).max(10.)))
                    .text_color(rgb(style.color))
                    .when(style.bold, |this| this.font_weight(FontWeight::BOLD))
                    .when(style.italic, |this| this.italic())
                    .when(style.background, |this| this.bg(rgba(0x000000b3)))
                    .border_1()
                    .border_dashed()
                    .border_color(if selected {
                        colors.ring
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .on_click(select_caption_on_click(&self.track, caption.id))
                    .child(caption.text.clone()),
            );
        }
        let [top, middle, bottom] = slots;

        div()
            .flex()
            .flex_col()
            .w_1_2()
            .h_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(colors.background)
            .child(
                div()
                    .w(px(FRAME_WIDTH))
                    .h(px(FRAME_HEIGHT))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .items_center()
                    .p_4()
                    .bg(rgb(0x111111))
                    .rounded_md()
                    .overflow_hidden()
                    .child(div().flex().flex_col().items_center().gap_1().children(top))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .children(middle),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .children(bottom),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(crate::captions::format_timestamp(playhead)),
            )
    }
}
