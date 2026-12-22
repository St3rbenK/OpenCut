use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Entity, FocusHandle, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, RenderImage, Window,
    canvas, div, img, prelude::*, px, rgb, rgba,
};

use crate::captions::{Caption, CaptionId, CaptionPosition, SelectMode};
use crate::components::{Button, ButtonSize, ButtonVariant};
use crate::frames::{FrameRequest, FrameServer, preview_size, to_render_image};
use crate::panels::{format_duration, on_project, select_caption_on_click};
use crate::project::{Project, TextTrack};
use crate::theme::ActiveTheme;

/// Caption sizes are given for a frame this high, and scale with it.
const REFERENCE_HEIGHT: f32 = 360.;
/// Kept clear around the frame: padding, and the transport below it.
const ROOM: (f32, f32) = (24., 130.);

struct TextDrag {
    id: CaptionId,
    origin: Point<Pixels>,
    anchor: (f32, f32),
}

/// A clip's picture being moved around the frame.
struct ClipDrag {
    id: crate::video_track::ClipId,
    origin: Point<Pixels>,
    /// Its look's offset.
    from: (f32, f32),
    /// The move has begun (a plain click changes nothing).
    moved: bool,
}

/// The frame under the playhead with its captions and text, and the
/// transport. Text items and the selected clip can be dragged around it.
pub(crate) struct Preview {
    project: Entity<Project>,
    focus: FocusHandle,
    frames: FrameServer,
    last_request: Option<FrameRequest>,
    image: Option<Arc<RenderImage>>,
    frame_bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<TextDrag>,
    clip_drag: Option<ClipDrag>,
    /// The format menu is open.
    choosing_format: bool,
}

impl Preview {
    pub(crate) fn new(project: Entity<Project>, focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        let (frames, decoded) = FrameServer::start();
        cx.observe(&project, |this, _, cx| this.request_frame(cx)).detach();
        cx.spawn(async move |this, cx| {
            while let Ok((request, frame)) = decoded.recv_async().await {
                let image = to_render_image(frame);
                let alive = this.update(cx, |this, cx| {
                    // Answers to requests nobody wants any more still beat
                    // a stale picture, unless the timeline went empty.
                    if this.last_request.is_none() {
                        return;
                    }
                    let _ = request;
                    this.set_image(Some(image), cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            project,
            focus,
            frames,
            last_request: None,
            image: None,
            frame_bounds: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            clip_drag: None,
            choosing_format: false,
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
        if project.video.placed().next().is_none() && project.video.lanes().is_empty() {
            self.last_request = None;
            if self.image.is_some() {
                self.set_image(None, cx);
            }
            return cx.notify();
        }
        let request = FrameRequest {
            plan: project.video.frame_plan(project.playhead),
            overlays: project.video.overlays(project.playhead),
            size: preview_size(project.video.output_size()),
        };
        if self.last_request.as_ref() != Some(&request) {
            self.frames.request(request.clone());
            self.last_request = Some(request);
        }
        cx.notify();
    }

    /// As big as fits this panel: half the window's width, and the two
    /// thirds of its height above the timeline.
    fn frame_size(&self, window: &Window, cx: &Context<Self>) -> (f32, f32) {
        let (w, h) = self.project.read(cx).video.output_size();
        let window = window.viewport_size();
        let room_x = (f32::from(window.width) / 2. - ROOM.0).max(160.);
        let room_y = (f32::from(window.height) * 2. / 3. - ROOM.1).max(90.);
        let scale = (room_x / w as f32).min(room_y / h as f32);
        (w as f32 * scale, h as f32 * scale)
    }

    /// Grabs the selected clip if it is on screen, or else picks the main
    /// clip under the playhead.
    fn grab_clip(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let (video, at) = (&project.video, project.playhead);
        let main = video.clip_at(at).filter(|placed| {
            video.asset(placed.clip.media).is_some_and(|asset| asset.info.video.is_some())
        });
        let overlay = video.selected().and_then(|id| video.lane_clip(id)).filter(|(lane, clip)| {
            lane.kind == crate::video_track::LaneKind::Video && clip.start <= at && at < clip.end()
        });
        let (id, from) = match (overlay, main) {
            (Some((_, clip)), _) => (clip.id, clip.look.offset),
            (None, Some(placed)) => (placed.clip.id, placed.clip.look.offset),
            (None, None) => return,
        };
        if video.selected() != Some(id) {
            self.project.update(cx, |project, cx| project.select_clip(id, cx));
        }
        self.clip_drag = Some(ClipDrag { id, origin: event.position, from, moved: false });
    }

    fn drag_clip(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let bounds = self.frame_bounds.get();
        let Some(drag) = &mut self.clip_drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) || bounds.size.width <= px(0.) {
            self.clip_drag = None;
            return;
        }
        let delta = event.position - drag.origin;
        if !drag.moved && delta.x.abs() < px(3.) && delta.y.abs() < px(3.) {
            return;
        }
        let first = !std::mem::replace(&mut drag.moved, true);
        // Near where it started out it settles exactly there.
        let settle = |value: f32| if value.abs() < 0.012 { 0.0 } else { value };
        let place = (
            settle(drag.from.0 + delta.x / bounds.size.width),
            settle(drag.from.1 + delta.y / bounds.size.height),
        );
        let id = drag.id;
        self.project.update(cx, |project, cx| {
            if first {
                project.checkpoint();
            }
            if let Some(look) = project.video.look(id) {
                project.video.set_look(id, crate::look::Look { offset: place, ..look });
            }
            cx.notify();
        });
    }

    fn drag_text(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let bounds = self.frame_bounds.get();
        if bounds.size.width <= px(0.) {
            return;
        }
        let dx = (event.position.x - drag.origin.x) / bounds.size.width;
        let dy = (event.position.y - drag.origin.y) / bounds.size.height;
        let anchor = (drag.anchor.0 + dx, drag.anchor.1 + dy);
        let id = drag.id;
        self.project.update(cx, |project, cx| {
            project.texts.set_anchor(id, anchor);
            cx.notify();
        });
    }
}

/// A caption or text box as the preview draws it.
fn text_box(
    caption: &Caption,
    selected: bool,
    scale: f32,
    ring: gpui::Hsla,
) -> gpui::Stateful<gpui::Div> {
    let style = caption.style;
    div()
        .id(("preview-text", caption.id))
        .px(px(8. * scale))
        .py(px(2. * scale))
        .rounded_sm()
        .text_center()
        .text_size(px((style.font_size * 2. / 3.).max(10.) * scale))
        .text_color(rgb(style.color))
        .when(style.bold, |this| this.font_weight(FontWeight::BOLD))
        .when(style.italic, |this| this.italic())
        .when(style.background, |this| this.bg(rgba(0x000000b3)))
        .border_1()
        .border_dashed()
        .border_color(if selected { ring } else { gpui::transparent_black() })
        .child(caption.text.clone())
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let (frame_width, frame_height) = self.frame_size(window, cx);
        let scale = frame_height / REFERENCE_HEIGHT;
        let project = self.project.read(cx);
        let playhead = project.playhead;

        let mut slots: [Vec<AnyElement>; 3] = Default::default();
        for caption in project.captions.active_at(playhead) {
            let slot = match caption.style.position {
                CaptionPosition::Top => 0,
                CaptionPosition::Middle => 1,
                CaptionPosition::Bottom => 2,
            };
            let selected = project.captions.is_selected(caption.id);
            slots[slot].push(
                text_box(caption, selected, scale, colors.ring)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(select_caption_on_click(&self.project, caption.id))
                    .into_any_element(),
            );
        }
        let [top, middle, bottom] = slots;

        // Text items: each centered on its own point. A flex-centered box
        // moves by half its margin, hence the doubled offsets.
        let texts: Vec<AnyElement> = project
            .texts
            .active_at(playhead)
            .map(|item| {
                let (ax, ay) = item.anchor.unwrap_or((0.5, 0.5));
                let dx = (ax - 0.5) * 2. * frame_width;
                let dy = (ay - 0.5) * 2. * frame_height;
                let id = item.id;
                let anchor = (ax, ay);
                let selected = project.texts.is_selected(id);
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        text_box(item, selected, scale, colors.ring)
                            .flex_none()
                            .whitespace_nowrap()
                            .map(|this| if dx >= 0. { this.ml(px(dx)) } else { this.mr(px(-dx)) })
                            .map(|this| if dy >= 0. { this.mt(px(dy)) } else { this.mb(px(-dy)) })
                            .cursor(CursorStyle::OpenHand)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    window.focus(&this.focus);
                                    cx.stop_propagation();
                                    let mode = SelectMode::from_modifiers(
                                        event.modifiers.shift,
                                        event.modifiers.secondary(),
                                    );
                                    this.project.update(cx, |project, cx| {
                                        project.select_item(TextTrack::Texts, id, mode, cx);
                                        project.checkpoint();
                                    });
                                    this.drag = Some(TextDrag {
                                        id,
                                        origin: event.position,
                                        anchor,
                                    });
                                }),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let playing = project.is_playing();
        let duration = project.duration();
        let frame_bounds = self.frame_bounds.clone();
        let aspect = project.video.aspect();
        let formats = self.choosing_format.then(|| {
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_1()
                .children(crate::video_track::Aspect::ALL.map(|choice| {
                    Button::new(choice.label(), format!("{} · {}", choice.label(), choice.hint()))
                        .size(ButtonSize::XSmall)
                        .variant(if choice == aspect {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choosing_format = false;
                            this.project.update(cx, |project, cx| project.set_aspect(choice, cx));
                        }))
                }))
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(8.))
            .overflow_hidden()
            .items_center()
            .justify_center()
            .gap_3()
            .p_3()
            .bg(colors.background)
            .child(
                div()
                    .id("preview-frame")
                    .relative()
                    .w(px(frame_width))
                    .h(px(frame_height))
                    .bg(rgb(0x000000))
                    .rounded_md()
                    .overflow_hidden()
                    .child(
                        canvas(move |bounds, _, _| frame_bounds.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        this.drag_text(event, cx);
                        this.drag_clip(event, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus);
                            this.grab_clip(event, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| {
                            this.drag = None;
                            this.clip_drag = None;
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| {
                            this.drag = None;
                            this.clip_drag = None;
                        }),
                    )
                    .when_some(self.image.clone(), |this, image| {
                        this.child(img(image).absolute().size_full().object_fit(ObjectFit::Contain))
                    })
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_center()
                            .p(px(16. * scale))
                            .child(div().flex().flex_col().items_center().gap_1().children(top))
                            .child(div().flex().flex_col().items_center().gap_1().children(middle))
                            .child(div().flex().flex_col().items_center().gap_1().children(bottom)),
                    )
                    .children(texts),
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
                            .on_click(on_project(&self.project, |project, cx| project.seek(0.0, cx))),
                    )
                    .child(
                        Button::new("play", if playing { "Pause" } else { "Play" })
                            .size(ButtonSize::Small)
                            .on_click(on_project(&self.project, |project, cx| project.toggle_play(cx))),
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
                    )
                    .child(
                        Button::new("format", format!("Format: {} ▾", aspect.label()))
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choosing_format = !this.choosing_format;
                                cx.notify();
                            })),
                    ),
            )
            .when_some(formats, |this, formats| this.child(formats))
    }
}
