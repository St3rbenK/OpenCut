use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window,
    canvas, div, prelude::*, px, relative,
};

use crate::captions::format_timestamp;
use crate::components::{Button, ButtonSize, ButtonVariant};
use crate::panels::{on_project, select_caption_on_click};
use crate::project::Project;
use crate::theme::ActiveTheme;

const LABEL_WIDTH: f32 = 72.;

/// The tracks laid out over time. Click or drag anywhere on them to move
/// the playhead; click a clip or caption to select it.
pub(crate) struct Timeline {
    project: Entity<Project>,
    /// Where the time area was last drawn, to turn clicks into times.
    area: Rc<Cell<Bounds<Pixels>>>,
}

impl Timeline {
    pub(crate) fn new(project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        cx.observe(&project, |_, _, cx| cx.notify()).detach();
        Self {
            project,
            area: Rc::new(Cell::new(Bounds::default())),
        }
    }

    fn span(project: &Project) -> f64 {
        // Leave a little room after the end.
        (project.duration() * 1.05).max(10.0)
    }

    fn seek_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let area = self.area.get();
        if area.size.width <= px(0.) {
            return;
        }
        let fraction = ((position.x - area.origin.x) / area.size.width).clamp(0.0, 1.0) as f64;
        self.project.update(cx, |project, cx| {
            let time = fraction * Self::span(project);
            project.seek(time, cx);
        });
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let span = Self::span(project);
        let fraction = |time: f64| relative((time / span) as f32);

        let tick_step = [1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0]
            .into_iter()
            .find(|step| span / step <= 12.0)
            .unwrap_or(1800.0);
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

        let selected_clip = project.video.selected();
        let clips = project.video.placed().map(|placed| {
            let id = placed.clip.id;
            let selected = selected_clip == Some(id);
            let name = project
                .video
                .asset(placed.clip.media)
                .map(|asset| asset.name.clone())
                .unwrap_or_default();
            let thumbnail = project.thumbnails.get(&placed.clip.media).cloned();
            div()
                .id(("clip", id))
                .absolute()
                .top_0()
                .bottom_0()
                .left(fraction(placed.start))
                .w(fraction(placed.clip.duration))
                .flex()
                .items_center()
                .gap_1()
                .overflow_hidden()
                .rounded(theme.radius)
                .border_2()
                .text_xs()
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(colors.chart_1.opacity(0.45))
                .border_color(if selected {
                    colors.foreground
                } else {
                    colors.chart_1.opacity(0.8)
                })
                .when_some(thumbnail, |this, image| {
                    this.child(
                        gpui::img(image)
                            .flex_none()
                            .h_full()
                            .w(px(64.))
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                })
                .child(div().px_1().truncate().child(name))
                .on_click({
                    let project = self.project.clone();
                    move |_, _, cx| {
                        project.update(cx, |project, cx| project.select_clip(id, cx));
                    }
                })
        });

        let captions = project.captions.captions().iter().map(|caption| {
            let selected = project.captions.is_selected(caption.id);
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
                .on_click(select_caption_on_click(&self.project, caption.id))
                .child(caption.text.replace('\n', " "))
        });

        let lane = |height: f32| {
            div()
                .relative()
                .h(px(height))
                .rounded(theme.radius)
                .bg(colors.muted)
        };
        let label = |text: &'static str, height: f32| {
            div()
                .h(px(height))
                .flex()
                .items_center()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(text)
        };
        let area = self.area.clone();
        let playing = project.is_playing();
        let exporting = project.export_progress();

        div()
            .flex()
            .flex_col()
            .h_1_3()
            .p_2()
            .gap_2()
            .bg(colors.card)
            .text_color(colors.card_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("timeline-play", if playing { "Pause" } else { "Play" })
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.toggle_play(cx)
                            })),
                    )
                    .child(
                        Button::new("split", "Split (S)")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.split_at_playhead(cx)
                            })),
                    )
                    .child(
                        Button::new("delete", "Delete")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.delete_selected(cx)
                            })),
                    )
                    .child(div().flex_1())
                    .map(|this| match exporting {
                        Some(fraction) => this
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .child(format!("Exporting {:.0}%", fraction * 100.0))
                                    .child(
                                        div()
                                            .w(px(120.))
                                            .h(px(6.))
                                            .rounded_full()
                                            .bg(colors.muted)
                                            .child(
                                                div()
                                                    .h_full()
                                                    .rounded_full()
                                                    .bg(colors.primary)
                                                    .w(relative(fraction.clamp(0.0, 1.0))),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("cancel-export", "Cancel")
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(on_project(&self.project, |project, cx| {
                                        project.cancel_export(cx)
                                    })),
                            ),
                        None => this.child(
                            Button::new("export", "Export video")
                                .size(ButtonSize::Small)
                                .on_click(on_project(&self.project, |project, cx| {
                                    project.export(cx)
                                })),
                        ),
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .w(px(LABEL_WIDTH))
                            .child(label("", 18.))
                            .child(label("Video", 52.))
                            .child(label("Captions", 36.)),
                    )
                    .child(
                        div()
                            .id("timeline-area")
                            .relative()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| {})
                                    .absolute()
                                    .size_full(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.seek_to(event.position, cx)
                                }),
                            )
                            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                                if event.dragging() {
                                    this.seek_to(event.position, cx)
                                }
                            }))
                            .child(div().relative().h(px(18.)).children(ticks))
                            .child(lane(52.).children(clips))
                            .child(lane(36.).children(captions))
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(fraction(project.playhead))
                                    .w(px(2.))
                                    .bg(colors.destructive),
                            ),
                    ),
            )
    }
}
