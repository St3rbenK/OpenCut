use gpui::{Context, Entity, Window, div, prelude::*, px, relative};

use crate::captions::{CaptionTrack, format_timestamp};
use crate::panels::select_caption_on_click;
use crate::theme::ActiveTheme;

/// Caption track laid out over time. Clicking blocks selects them the same
/// way as the caption list.
pub(crate) struct Timeline {
    track: Entity<CaptionTrack>,
}

impl Timeline {
    pub(crate) fn new(track: Entity<CaptionTrack>, cx: &mut Context<Self>) -> Self {
        cx.observe(&track, |_, _, cx| cx.notify()).detach();
        Self { track }
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let track = self.track.read(cx);
        // Leave a little room after the last caption.
        let span = (track.duration() * 1.05).max(10.0);
        let fraction = |time: f64| relative((time / span) as f32);

        let tick_step = [1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0]
            .into_iter()
            .find(|step| span / step <= 12.0)
            .unwrap_or(600.0);
        let ticks = (0..=(span / tick_step) as usize).map(|index| {
            let time = index as f64 * tick_step;
            div()
                .absolute()
                .left(fraction(time))
                .top_0()
                .h_full()
                .pl_1()
                .border_l_1()
                .border_color(colors.border)
                .text_size(px(10.))
                .text_color(colors.muted_foreground)
                .child(format_timestamp(time))
        });

        let blocks = track.captions().iter().map(|caption| {
            let selected = track.is_selected(caption.id);
            div()
                .id(("timeline-caption", caption.id))
                .absolute()
                .top_0()
                .bottom_0()
                .left(fraction(caption.start))
                .w(fraction(caption.end - caption.start))
                .px_1()
                .overflow_hidden()
                .rounded(theme.radius)
                .border_1()
                .text_xs()
                .whitespace_nowrap()
                .cursor_pointer()
                .map(|block| {
                    if selected {
                        block
                            .bg(colors.chart_2)
                            .border_color(colors.ring)
                            .text_color(colors.primary_foreground)
                    } else {
                        block
                            .bg(colors.chart_2.opacity(0.35))
                            .border_color(colors.chart_2.opacity(0.6))
                            .hover(|style| style.bg(colors.chart_2.opacity(0.5)))
                    }
                })
                .on_click(select_caption_on_click(&self.track, caption.id))
                .child(caption.text.replace('\n', " "))
        });

        div()
            .flex()
            .flex_col()
            .h_1_3()
            .p_2()
            .gap_1()
            .bg(colors.card)
            .text_color(colors.card_foreground)
            .child(div().relative().h(px(18.)).children(ticks))
            .child(
                div()
                    .relative()
                    .h(px(44.))
                    .rounded(theme.radius)
                    .bg(colors.muted)
                    .children(blocks)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(fraction(track.playhead))
                            .w(px(2.))
                            .bg(colors.destructive),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("Captions"),
            )
    }
}
