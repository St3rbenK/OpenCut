use std::sync::Arc;

use gpui::{
    Context, Entity, FontWeight, ObjectFit, RenderImage, Window, div, img, prelude::*, px, rgb,
    rgba,
};

use crate::captions::CaptionPosition;
use crate::components::{Button, ButtonSize, ButtonVariant};
use crate::frames::{FrameRequest, FrameServer, to_render_image};
use crate::panels::{format_duration, on_project, select_caption_on_click};
use crate::project::Project;
use crate::theme::ActiveTheme;

/// The frame under the playhead with its captions, and the transport.
pub(crate) struct Preview {
    project: Entity<Project>,
    frames: FrameServer,
    last_request: Option<FrameRequest>,
    image: Option<Arc<RenderImage>>,
}

/// Preview frame size; caption font sizes are given for a 1080p frame.
const FRAME_WIDTH: f32 = 640.;
const FRAME_HEIGHT: f32 = 360.;
const SCALE: f32 = FRAME_HEIGHT / 1080.;

impl Preview {
    pub(crate) fn new(project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let (frames, decoded) = FrameServer::start();
        cx.observe(&project, |this, _, cx| this.request_frame(cx))
            .detach();
        cx.spawn(async move |this, cx| {
            while let Ok((request, frame)) = decoded.recv_async().await {
                let image = frame.map(to_render_image);
                let alive = this.update(cx, |this, cx| {
                    // Drop answers to requests that are no longer wanted.
                    if this.last_request.as_ref().map(|r| &r.path) != Some(&request.path) {
                        return;
                    }
                    this.set_image(image, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            project,
            frames,
            last_request: None,
            image: None,
        }
    }

    fn set_image(&mut self, image: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        if let Some(old) = std::mem::replace(&mut self.image, image) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    fn request_frame(&mut self, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let wanted = project.video.clip_at(project.playhead).and_then(|placed| {
            let asset = project.video.asset(placed.clip.media)?;
            asset.info.video?;
            Some(FrameRequest {
                path: asset.path.clone(),
                time: placed.source_time(project.playhead),
            })
        });
        match wanted {
            None => {
                self.last_request = None;
                if self.image.is_some() {
                    self.set_image(None, cx);
                }
            }
            Some(request) => {
                let same = self.last_request.as_ref().is_some_and(|last| {
                    last.path == request.path && (last.time - request.time).abs() < 1.0 / 240.0
                });
                if !same {
                    self.frames.request(request.clone());
                    self.last_request = Some(request);
                }
            }
        }
        cx.notify();
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let project = self.project.read(cx);
        let playhead = project.playhead;
        let track = &project.captions;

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
                    .on_click(select_caption_on_click(&self.project, caption.id))
                    .child(caption.text.clone()),
            );
        }
        let [top, middle, bottom] = slots;
        let playing = project.is_playing();
        let duration = project.duration();

        div()
            .flex()
            .flex_col()
            .w_1_2()
            .h_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_3()
            .bg(colors.background)
            .child(
                div()
                    .relative()
                    .w(px(FRAME_WIDTH))
                    .h(px(FRAME_HEIGHT))
                    .max_w_full()
                    .bg(rgb(0x000000))
                    .rounded_md()
                    .overflow_hidden()
                    .when_some(self.image.clone(), |this, image| {
                        this.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_center()
                            .p_4()
                            .child(div().flex().flex_col().items_center().gap_1().children(top))
                            .child(div().flex().flex_col().items_center().gap_1().children(middle))
                            .child(div().flex().flex_col().items_center().gap_1().children(bottom)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("rewind", "⏮")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Ghost)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.seek(0.0, cx)
                            })),
                    )
                    .child(
                        Button::new("play", if playing { "Pause" } else { "Play" })
                            .size(ButtonSize::Small)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.toggle_play(cx)
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(format!(
                                "{} / {}",
                                format_duration(playhead),
                                format_duration(duration)
                            )),
                    ),
            )
    }
}
