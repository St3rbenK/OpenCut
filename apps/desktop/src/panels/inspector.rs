use gpui::{
    AnyElement, App, Context, ElementId, Entity, SharedString, Window, div, prelude::*, px, rgb,
};

use crate::captions::{CAPTION_COLORS, CaptionPosition, SelectionStyle, Shared, StyleChange};
use crate::panels::format_duration;
use crate::project::Project;
use crate::components::{Button, ButtonSize, ButtonVariant, Label, Separator};
use crate::theme::ActiveTheme;

/// Style editor. Every change applies to all selected captions at once;
/// fields where the selection disagrees show as "Mixed".
pub(crate) struct Inspector {
    track: Entity<Project>,
}

impl Inspector {
    pub(crate) fn new(track: Entity<Project>, cx: &mut Context<Self>) -> Self {
        cx.observe(&track, |_, _, cx| cx.notify()).detach();
        Self { track }
    }
}

fn apply(
    track: &Entity<Project>,
    change: StyleChange,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let track = track.clone();
    move |_, _, cx| {
        track.update(cx, |project, cx| {
            project.captions.apply_style(change);
            cx.notify();
        })
    }
}

fn section(title: &'static str, content: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(Label::new(title).muted())
        .child(content)
}

/// A button that reads as pressed when `on`.
fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    track: &Entity<Project>,
    change: StyleChange,
) -> Button {
    Button::new(id, label)
        .size(ButtonSize::Small)
        .variant(if on {
            ButtonVariant::Default
        } else {
            ButtonVariant::Outline
        })
        .on_click(apply(track, change))
}

impl Inspector {
    fn style_controls(&self, style: SelectionStyle, window: &mut Window) -> Vec<AnyElement> {
        let theme = window.theme();
        let colors = theme.colors;
        let track = &self.track;

        let font_size = match style.font_size {
            Shared::Same(size) => format!("{size:.0} px"),
            Shared::Mixed => "Mixed".to_string(),
        };

        let swatches = CAPTION_COLORS.iter().map(|&color| {
            let active = style.color.is(color);
            div()
                .id(("color", color))
                .size(px(22.))
                .rounded_full()
                .bg(rgb(color))
                .border_2()
                .border_color(if active { colors.ring } else { colors.border })
                .when(active, |this| this.shadow_sm())
                .cursor_pointer()
                .hover(|style| style.border_color(colors.ring))
                .on_click(apply(track, StyleChange::Color(color)))
        });

        // A mixed toggle turns on for everyone on the first click.
        let flag = |value: Shared<bool>| value.is(true);

        vec![
            section(
                "Font size",
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("font-smaller", "−")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Outline)
                            .on_click(apply(track, StyleChange::FontSizeBy(-2.0))),
                    )
                    .child(
                        div()
                            .min_w(px(64.))
                            .text_center()
                            .text_sm()
                            .child(font_size),
                    )
                    .child(
                        Button::new("font-larger", "+")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Outline)
                            .on_click(apply(track, StyleChange::FontSizeBy(2.0))),
                    ),
            )
            .into_any_element(),
            section(
                if matches!(style.color, Shared::Mixed) {
                    "Color (mixed)"
                } else {
                    "Color"
                },
                div().flex().flex_wrap().gap_1p5().children(swatches),
            )
            .into_any_element(),
            section(
                "Text",
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(toggle(
                        "bold",
                        "Bold",
                        flag(style.bold),
                        track,
                        StyleChange::Bold(!flag(style.bold)),
                    ))
                    .child(toggle(
                        "italic",
                        "Italic",
                        flag(style.italic),
                        track,
                        StyleChange::Italic(!flag(style.italic)),
                    ))
                    .child(toggle(
                        "background",
                        "Background",
                        flag(style.background),
                        track,
                        StyleChange::Background(!flag(style.background)),
                    )),
            )
            .into_any_element(),
            section(
                "Position",
                div()
                    .flex()
                    .gap_1()
                    .children(CaptionPosition::ALL.map(|position| {
                        toggle(
                            SharedString::from(format!("position-{}", position.label())),
                            position.label(),
                            style.position.is(position),
                            track,
                            StyleChange::Position(position),
                        )
                    })),
            )
            .into_any_element(),
        ]
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let project = self.track.read(cx);
        let count = project.captions.selection_len();
        let style = project.captions.selection_style();

        // A selected video clip, with its media's name.
        let clip = project.video.selected().and_then(|id| {
            let placed = project.video.placed().find(|placed| placed.clip.id == id)?;
            let asset = project.video.asset(placed.clip.media)?;
            Some((
                asset.name.clone(),
                placed.start,
                placed.clip.source_start,
                placed.clip.duration,
            ))
        });

        let panel = div()
            .id("inspector")
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .w_1_4()
            .h_full()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(colors.border)
            .bg(colors.card)
            .text_color(colors.card_foreground);

        if let Some((name, start, source_start, duration)) = clip {
            let row = |label: &'static str, value: String| {
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(colors.muted_foreground).child(label))
                    .child(value)
            };
            return panel
                .child(Label::new("Video clip"))
                .child(div().text_sm().child(name))
                .child(Separator::horizontal())
                .child(row("Starts at", format_duration(start)))
                .child(row("Duration", format_duration(duration)))
                .child(row("From media time", format_duration(source_start)))
                .child(Separator::horizontal())
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child("S splits at the playhead · Backspace deletes the clip"),
                );
        }

        let header = match count {
            0 => "No caption selected".to_string(),
            1 => "1 caption selected".to_string(),
            n => format!("{n} captions selected"),
        };

        panel
            .child(Label::new("Caption style"))
            .child(Label::new(header).muted())
            .child(Separator::horizontal())
            .map(|this| match style {
                Some(style) => this.children(self.style_controls(style, window)),
                None => this.child(div().text_xs().text_color(colors.muted_foreground).child(
                    "Select a clip or captions in the timeline. Several captions \
                     can be selected and styled together.",
                )),
            })
    }
}
