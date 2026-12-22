use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Entity, FocusHandle, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollHandle, ScrollWheelEvent, Window,
    canvas, div, prelude::*, px, relative,
};

use crate::captions::{CaptionId, Edge, SelectMode, format_timestamp};
use crate::components::{Button, ButtonSize, ButtonVariant};
use crate::panels::on_project;
use crate::project::{Project, TextTrack};
use crate::theme::ActiveTheme;
use crate::video_track::{ClipId, LaneKind, VideoTrack};

const LABEL_WIDTH: f32 = 64.;
const RULER_HEIGHT: f32 = 22.;
const TEXT_HEIGHT: f32 = 30.;
const VIDEO_HEIGHT: f32 = 56.;
const CAPTION_HEIGHT: f32 = 30.;
const LANE_HEIGHT: f32 = 40.;
const HANDLE_WIDTH: f32 = 7.;
const MAX_ZOOM: f32 = 40.;
/// How close, on screen, an edge must come to snap.
const SNAP_PIXELS: f32 = 8.;

/// Draws a sound outline: `peaks` (PEAKS_PER_SECOND per second of media)
/// for `source_start..source_start + duration`, filling the element.
/// Darkens a clip's ends where its sound fades, like CapCut's fade ramps.
fn fade_ramps(duration: f64, fade_in: f64, fade_out: f64) -> impl IntoElement {
    let shade = gpui::black().opacity(0.55);
    let clear = gpui::black().opacity(0.0);
    div()
        .absolute()
        .inset_0()
        .when(fade_in > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative((fade_in / duration) as f32))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(shade, 0.),
                        gpui::linear_color_stop(clear, 1.),
                    )),
            )
        })
        .when(fade_out > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(relative((fade_out / duration) as f32))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(clear, 0.),
                        gpui::linear_color_stop(shade, 1.),
                    )),
            )
        })
}

/// "2×" for clips not at normal speed.
fn speed_badge(speed: f64) -> Option<String> {
    ((speed - 1.0).abs() > 1e-6).then(|| {
        let text = format!("{speed:.2}");
        format!("{}×", text.trim_end_matches('0').trim_end_matches('.'))
    })
}

fn waveform(peaks: Arc<Vec<f32>>, source_start: f64, duration: f64, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = bounds.size.width / px(1.);
            let height = bounds.size.height / px(1.);
            let step = 2.0f32;
            let columns = (width / step).floor().max(1.0) as usize;
            let per_second = crate::project::PEAKS_PER_SECOND as f64;
            for column in 0..columns {
                let from = source_start + duration * column as f64 / columns as f64;
                let to = source_start + duration * (column + 1) as f64 / columns as f64;
                let first = (from * per_second) as usize;
                let last = ((to * per_second) as usize).max(first + 1).min(peaks.len());
                if first >= last {
                    continue;
                }
                let peak = peaks[first..last].iter().copied().fold(0.0f32, f32::max);
                let bar = (peak * height * 0.95).max(1.0);
                window.paint_quad(gpui::fill(
                    Bounds::new(
                        gpui::point(
                            bounds.origin.x + px(column as f32 * step),
                            bounds.origin.y + px((height - bar) / 2.0),
                        ),
                        gpui::size(px(step - 0.5), px(bar)),
                    ),
                    color,
                ));
            }
        },
    )
    .absolute()
    .size_full()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DragKind {
    Playhead,
    MoveClip(ClipId),
    TrimClip(ClipId, Edge),
    MoveItems(TextTrack),
    TrimItem(TextTrack, CaptionId, Edge),
    MoveLaneClip(ClipId),
    TrimLaneClip(ClipId, Edge),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    kind: DragKind,
    /// Mouse x where the drag began.
    origin: Pixels,
    /// The time scale is frozen while dragging, so lengths changing under
    /// the mouse don't rescale the view.
    span: f64,
    /// What the dragged thing measured when the drag began: a start time,
    /// or see `trimmed`.
    start_value: f64,
    /// Seconds the mouse has moved.
    moved: f64,
}

/// What a clip's dragged edge measures, in timeline seconds: it changes by
/// just as much as a trim moves the edge. A main-track clip always starts
/// where the one before ends, so there its start shows only in the length.
fn trimmed(video: &VideoTrack, kind: DragKind) -> Option<f64> {
    match kind {
        DragKind::TrimClip(id, edge) => {
            let duration = video.placed().find(|placed| placed.clip.id == id)?.clip.duration;
            Some(if edge == Edge::Start { -duration } else { duration })
        }
        DragKind::TrimLaneClip(id, edge) => {
            let (_, clip) = video.lane_clip(id)?;
            Some(if edge == Edge::Start { clip.start } else { clip.duration })
        }
        _ => None,
    }
}

/// The tracks laid out over time, CapCut style: drag on the ruler to move
/// the playhead, drag clips to reorder them, drag captions and text to move
/// them, and drag the edges of the selected item to trim it.
pub(crate) struct Timeline {
    project: Entity<Project>,
    focus: FocusHandle,
    /// Where the (scrolled) time area was last drawn, to turn x into time.
    area: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    zoom: f32,
    drag: Option<Drag>,
    /// Edges stick together while dragging (CapCut's magnet).
    snapping: bool,
    /// Where the current drag snapped, drawn as a guide line.
    snap_line: Option<f64>,
}

impl Timeline {
    pub(crate) fn new(project: Entity<Project>, focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        cx.observe(&project, |_, _, cx| cx.notify()).detach();
        Self {
            project,
            focus,
            area: Rc::new(Cell::new(Bounds::default())),
            scroll: ScrollHandle::new(),
            zoom: 1.0,
            drag: None,
            snapping: true,
            snap_line: None,
        }
    }

    fn span(&self, project: &Project) -> f64 {
        if let Some(drag) = self.drag {
            return drag.span;
        }
        // Leave a little room after the end.
        (project.duration() * 1.1).max(10.0)
    }

    fn time_at(&self, x: Pixels, span: f64) -> f64 {
        let area = self.area.get();
        if area.size.width <= px(0.) {
            return 0.0;
        }
        (((x - area.origin.x) / area.size.width) as f64 * span).max(0.0)
    }

    fn seconds_between(&self, from: Pixels, to: Pixels, span: f64) -> f64 {
        let width = self.area.get().size.width;
        if width <= px(0.) {
            return 0.0;
        }
        ((to - from) / width) as f64 * span
    }

    fn begin(&mut self, kind: DragKind, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let project = self.project.read(cx);
        let start_value = match kind {
            DragKind::Playhead => 0.0,
            DragKind::MoveClip(id) => project
                .video
                .placed()
                .find(|placed| placed.clip.id == id)
                .map_or(0.0, |placed| placed.start),
            DragKind::TrimClip(..) | DragKind::TrimLaneClip(..) => trimmed(&project.video, kind).unwrap_or(0.0),
            DragKind::MoveItems(track) => project
                .track(track)
                .selected_captions()
                .map(|item| item.start)
                .fold(f64::INFINITY, f64::min),
            DragKind::TrimItem(track, id, edge) => {
                project.track(track).get(id).map_or(0.0, |item| match edge {
                    Edge::Start => item.start,
                    Edge::End => item.end,
                })
            }
            DragKind::MoveLaneClip(id) => project.video.lane_clip(id).map_or(0.0, |(_, clip)| clip.start),
        };
        let span = self.span(project);
        self.drag = Some(Drag {
            kind,
            origin: event.position.x,
            span,
            start_value,
            moved: 0.0,
        });
        // A drag is one undo step, whatever it ends up changing. Reordering
        // records its own step when the clip is dropped.
        if matches!(
            kind,
            DragKind::TrimClip(..)
                | DragKind::MoveItems(_)
                | DragKind::TrimItem(..)
                | DragKind::MoveLaneClip(_)
                | DragKind::TrimLaneClip(..)
        ) {
            self.project.update(cx, |project, _| project.checkpoint());
        }
        if kind == DragKind::Playhead {
            let time = self.time_at(event.position.x, span);
            self.project.update(cx, |project, cx| project.seek(time, cx));
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(mut drag) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return self.finish(cx);
        }
        drag.moved = self.seconds_between(drag.origin, event.position.x, drag.span);
        self.drag = Some(drag);
        let time = self.time_at(event.position.x, drag.span);
        // Each step sets the absolute result from where the drag began, so
        // clamping never makes the item drift from the mouse.
        let target = drag.start_value + drag.moved;
        let (time, target) = self.snapped(drag.kind, drag.span, time, target, cx);
        self.project.update(cx, |project, cx| match drag.kind {
            DragKind::Playhead => project.seek(time, cx),
            DragKind::MoveClip(_) => cx.notify(),
            DragKind::TrimClip(id, edge) => {
                if let Some(current) = trimmed(&project.video, drag.kind) {
                    project.trim_clip(id, edge, target - current, cx);
                }
            }
            DragKind::MoveItems(track) => {
                let current = project
                    .track(track)
                    .selected_captions()
                    .map(|item| item.start)
                    .fold(f64::INFINITY, f64::min);
                if current.is_finite() {
                    project.move_items(track, target - current, cx);
                }
            }
            DragKind::TrimItem(track, id, edge) => {
                let current = project.track(track).get(id).map(|item| match edge {
                    Edge::Start => item.start,
                    Edge::End => item.end,
                });
                if let Some(current) = current {
                    project.trim_item(track, id, edge, target - current, cx);
                }
            }
            DragKind::MoveLaneClip(id) => project.move_lane_clip(id, target, cx),
            DragKind::TrimLaneClip(id, edge) => {
                if let Some(current) = trimmed(&project.video, drag.kind) {
                    project.trim_lane_clip(id, edge, target - current, cx);
                }
            }
        });
        cx.notify();
    }

    /// Where an item may snap: the start, the playhead, and the edges of
    /// every clip, caption and text that isn't being dragged.
    fn snap_points(&self, kind: DragKind, project: &Project) -> Vec<f64> {
        let mut points = vec![0.0];
        if kind != DragKind::Playhead {
            points.push(project.playhead);
        }
        let mut main_end = 0.0;
        for placed in project.video.placed() {
            if !matches!(kind, DragKind::TrimClip(id, _) if id == placed.clip.id) {
                points.push(placed.start);
            }
            main_end = placed.end();
        }
        points.push(main_end);
        for lane in project.video.lanes() {
            for clip in &lane.clips {
                let dragged = matches!(kind, DragKind::MoveLaneClip(id) | DragKind::TrimLaneClip(id, _) if id == clip.id);
                if !dragged {
                    points.extend([clip.start, clip.end()]);
                }
            }
        }
        for which in [TextTrack::Captions, TextTrack::Texts] {
            let track = project.track(which);
            for item in track.captions() {
                let dragged = match kind {
                    DragKind::MoveItems(moving) => moving == which && track.is_selected(item.id),
                    DragKind::TrimItem(trimming, id, _) => trimming == which && id == item.id,
                    _ => false,
                };
                if !dragged {
                    points.extend([item.start, item.end]);
                }
            }
        }
        points
    }

    /// Nudges a drag onto a nearby edge. `time` is the mouse's time (the
    /// playhead), `target` the dragged value; returns both, adjusted.
    fn snapped(&mut self, kind: DragKind, span: f64, time: f64, target: f64, cx: &mut Context<Self>) -> (f64, f64) {
        self.snap_line = None;
        if !self.snapping {
            return (time, target);
        }
        let project = self.project.read(cx);
        let threshold = self.seconds_between(px(0.), px(SNAP_PIXELS), span);
        let points = self.snap_points(kind, project);
        // The closest point within reach of any of `edges`: (point, shift).
        let closest = |edges: &[f64]| {
            edges
                .iter()
                .flat_map(|edge| points.iter().map(move |point| (*point, point - edge)))
                .filter(|(_, shift)| shift.abs() <= threshold)
                .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        };
        let (time, target, line) = match kind {
            DragKind::Playhead => match closest(&[time]) {
                Some((point, _)) => (point, target, Some(point)),
                None => (time, target, None),
            },
            DragKind::MoveItems(which) => {
                let track = project.track(which);
                let first = track.selected_captions().map(|i| i.start).fold(f64::INFINITY, f64::min);
                let last = track.selected_captions().map(|i| i.end).fold(0.0, f64::max);
                let length = if first.is_finite() { last - first } else { 0.0 };
                match closest(&[target, target + length]) {
                    Some((point, shift)) => (time, target + shift, Some(point)),
                    None => (time, target, None),
                }
            }
            DragKind::MoveLaneClip(id) => {
                let length = project.video.lane_clip(id).map_or(0.0, |(_, c)| c.duration);
                match closest(&[target, target + length]) {
                    Some((point, shift)) => (time, target + shift, Some(point)),
                    None => (time, target, None),
                }
            }
            DragKind::TrimItem(..) | DragKind::TrimLaneClip(_, Edge::Start) => match closest(&[target]) {
                Some((point, _)) => (time, point, Some(point)),
                None => (time, target, None),
            },
            DragKind::TrimLaneClip(id, Edge::End) => {
                let start = project.video.lane_clip(id).map_or(0.0, |(_, c)| c.start);
                match closest(&[start + target]) {
                    Some((point, _)) => (time, point - start, Some(point)),
                    None => (time, target, None),
                }
            }
            DragKind::TrimClip(id, Edge::End) => {
                let start = project
                    .video
                    .placed()
                    .find(|p| p.clip.id == id)
                    .map_or(0.0, |p| p.start);
                match closest(&[start + target]) {
                    Some((point, _)) => (time, point - start, Some(point)),
                    None => (time, target, None),
                }
            }
            DragKind::TrimClip(_, Edge::Start) | DragKind::MoveClip(_) => (time, target, None),
        };
        self.snap_line = line;
        (time, target)
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.snap_line = None;
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let DragKind::MoveClip(id) = drag.kind {
            if drag.moved.abs() > 1e-3 {
                self.project.update(cx, |project, cx| {
                    let index = project.video.drop_index(id, drag.start_value + drag.moved);
                    project.move_clip(id, index, cx);
                });
            }
        }
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom = zoom.clamp(1.0, MAX_ZOOM);
        cx.notify();
    }

    /// Edge handles on a selected item, for trimming.
    fn handles(
        &self,
        id: impl Into<gpui::ElementId> + Clone,
        color: Hsla,
        on_edge: impl Fn(Edge) -> DragKind + 'static,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let on_edge = Rc::new(on_edge);
        [Edge::Start, Edge::End].map(|edge| {
            let on_edge = on_edge.clone();
            let id: gpui::ElementId = id.clone().into();
            div()
                .id(gpui::SharedString::from(format!("{id:?}-edge-{}", edge as usize)))
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(HANDLE_WIDTH))
                .map(|this| match edge {
                    Edge::Start => this.left_0().rounded_l_sm(),
                    Edge::End => this.right_0().rounded_r_sm(),
                })
                .bg(color)
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.begin(on_edge(edge), event, window, cx)
                    }),
                )
                .into_any_element()
        })
    }

    fn item_lane(
        &self,
        track: TextTrack,
        height: f32,
        color: Hsla,
        fraction: &dyn Fn(f64) -> gpui::DefiniteLength,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let items: Vec<_> = project
            .track(track)
            .captions()
            .iter()
            .map(|item| {
                (
                    item.id,
                    item.start,
                    item.end,
                    item.text.replace('\n', " "),
                    project.track(track).is_selected(item.id),
                )
            })
            .collect();
        let only_one = project.track(track).selection_len() == 1;
        let lane_id = match track {
            TextTrack::Captions => "lane-captions",
            TextTrack::Texts => "lane-texts",
        };

        let blocks: Vec<AnyElement> = items
            .into_iter()
            .map(|(id, start, end, text, selected)| {
                let handles = (selected && only_one).then(|| {
                    self.handles(
                        (lane_id, id),
                        colors.foreground.opacity(0.85),
                        move |edge| DragKind::TrimItem(track, id, edge),
                        cx,
                    )
                });
                div()
                    .id((lane_id, id))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(fraction(start))
                    .w(fraction(end - start))
                    .flex()
                    .items_center()
                    .px(px(HANDLE_WIDTH + 2.))
                    .overflow_hidden()
                    .rounded(theme.radius)
                    .border_1()
                    .text_xs()
                    .whitespace_nowrap()
                    .cursor(CursorStyle::OpenHand)
                    .map(|block| {
                        if selected {
                            block
                                .bg(color)
                                .border_color(colors.foreground)
                                .text_color(gpui::white())
                        } else {
                            block
                                .bg(color.opacity(0.4))
                                .border_color(color.opacity(0.7))
                                .hover(|style| style.bg(color.opacity(0.55)))
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            let mode = SelectMode::from_modifiers(
                                event.modifiers.shift,
                                event.modifiers.secondary(),
                            );
                            this.project.update(cx, |project, cx| {
                                project.select_item(track, id, mode, cx);
                            });
                            this.begin(DragKind::MoveItems(track), event, window, cx);
                        }),
                    )
                    .child(div().truncate().child(text))
                    .when_some(handles, |this, handles| this.children(handles))
                    .into_any_element()
            })
            .collect();

        div()
            .id(lane_id)
            .relative()
            .h(px(height))
            .rounded(theme.radius)
            .bg(colors.muted.opacity(0.6))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    this.project.update(cx, |project, cx| project.clear_selection(cx));
                }),
            )
            .children(blocks)
            .into_any_element()
    }

    /// An extra video or audio lane: freely placed clips.
    fn extra_lane(
        &self,
        index: usize,
        fraction: &dyn Fn(f64) -> gpui::DefiniteLength,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let lane = &project.video.lanes()[index];
        let selected = project.video.selected();
        let color = match lane.kind {
            LaneKind::Video => colors.chart_1,
            LaneKind::Audio => colors.chart_5,
        };
        let muted = lane.muted;
        let clips: Vec<_> = lane
            .clips
            .iter()
            .map(|clip| {
                let name = project
                    .video
                    .asset(clip.media)
                    .map(|asset| asset.name.clone())
                    .unwrap_or_default();
                let thumbnail = (lane.kind == LaneKind::Video)
                    .then(|| project.thumbnails.get(&clip.media).cloned())
                    .flatten();
                let peaks = project.waveforms.get(&clip.media).cloned();
                let name = match speed_badge(clip.speed) {
                    Some(badge) => format!("{badge} {name}"),
                    None => name,
                };
                let fades = (clip.fade_in, clip.fade_out, clip.speed);
                (clip.id, clip.start, clip.duration, clip.volume, name, thumbnail, clip.source_start, peaks, fades)
            })
            .collect();
        let lane_id = lane.id;
        let kind = lane.kind;

        let blocks: Vec<AnyElement> = clips
            .into_iter()
            .map(|(id, start, duration, volume, name, thumbnail, source_start, peaks, (fade_in, fade_out, speed))| {
                let is_selected = selected == Some(id);
                let handles = is_selected.then(|| {
                    self.handles(
                        ("lane-clip-handle", id),
                        colors.foreground.opacity(0.9),
                        move |edge| DragKind::TrimLaneClip(id, edge),
                        cx,
                    )
                });
                let label = if (volume - 1.0).abs() > 0.01 {
                    format!("{name} · {:.0}%", volume * 100.0)
                } else {
                    name
                };
                div()
                    .id(("lane-clip", id))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(fraction(start))
                    .w(fraction(duration))
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .rounded(theme.radius)
                    .border_2()
                    .text_xs()
                    .whitespace_nowrap()
                    .cursor(CursorStyle::OpenHand)
                    .bg(color.opacity(if muted { 0.2 } else { 0.5 }))
                    .border_color(if is_selected { colors.foreground } else { color.opacity(0.8) })
                    .when_some(peaks.filter(|_| kind == LaneKind::Audio), |this, peaks| {
                        this.child(waveform(peaks, source_start, duration * speed, gpui::white().opacity(0.35)))
                    })
                    .child(fade_ramps(duration, fade_in, fade_out))
                    .when_some(thumbnail, |this, image| {
                        this.child(
                            gpui::img(image)
                                .flex_none()
                                .h_full()
                                .w(px(52.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                    })
                    .child(div().px(px(HANDLE_WIDTH + 2.)).truncate().child(label))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.project.update(cx, |project, cx| project.select_clip(id, cx));
                            this.begin(DragKind::MoveLaneClip(id), event, window, cx);
                        }),
                    )
                    .when_some(handles, |this, handles| this.children(handles))
                    .into_any_element()
            })
            .collect();

        div()
            .id(("lane", lane_id))
            .relative()
            .h(px(LANE_HEIGHT))
            .rounded(theme.radius)
            .bg(colors.muted.opacity(0.6))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    this.project.update(cx, |project, cx| project.clear_selection(cx));
                }),
            )
            .children(blocks)
            .into_any_element()
    }

    fn video_lane(
        &self,
        fraction: &dyn Fn(f64) -> gpui::DefiniteLength,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let selected_clip = project.video.selected();
        let selected_transition = project.selected_transition;
        let drag = self.drag;

        struct ClipView {
            id: ClipId,
            start: f64,
            duration: f64,
            name: String,
            thumbnail: Option<std::sync::Arc<gpui::RenderImage>>,
            has_transition: bool,
            source_start: f64,
            peaks: Option<Arc<Vec<f32>>>,
            speed: f64,
            fade_in: f64,
            fade_out: f64,
        }
        let clips: Vec<ClipView> = project
            .video
            .placed()
            .map(|placed| ClipView {
                id: placed.clip.id,
                start: placed.start,
                duration: placed.clip.duration,
                name: project
                    .video
                    .asset(placed.clip.media)
                    .map(|asset| {
                        if placed.clip.frozen { format!("❄ {}", asset.name) } else { asset.name.clone() }
                    })
                    .unwrap_or_default(),
                thumbnail: project.thumbnails.get(&placed.clip.media).cloned(),
                has_transition: project.video.transition_after(placed.clip.id).is_some(),
                source_start: placed.clip.source_start,
                peaks: (placed.clip.volume > 0.0 && !placed.clip.frozen)
                    .then(|| project.waveforms.get(&placed.clip.media).cloned())
                    .flatten(),
                speed: placed.clip.speed,
                fade_in: placed.clip.fade_in,
                fade_out: placed.clip.fade_out,
            })
            .collect();
        let count = clips.len();

        let mut children: Vec<AnyElement> = Vec::new();
        for (index, clip) in clips.iter().enumerate() {
            let id = clip.id;
            let selected = selected_clip == Some(id);
            let dragging = matches!(drag, Some(Drag { kind: DragKind::MoveClip(dragged), .. }) if dragged == id);
            let start = match drag {
                Some(drag) if dragging => (drag.start_value + drag.moved).max(0.0),
                _ => clip.start,
            };
            let handles = (selected && !dragging).then(|| {
                self.handles(
                    ("clip-handle", id),
                    colors.foreground.opacity(0.9),
                    move |edge| DragKind::TrimClip(id, edge),
                    cx,
                )
            });
            children.push(
                div()
                    .id(("clip", id))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(fraction(start))
                    .w(fraction(clip.duration))
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .rounded(theme.radius)
                    .border_2()
                    .text_xs()
                    .whitespace_nowrap()
                    .cursor(CursorStyle::OpenHand)
                    .bg(colors.chart_1.opacity(0.5))
                    .border_color(if selected {
                        colors.foreground
                    } else {
                        colors.chart_1.opacity(0.8)
                    })
                    .when(dragging, |this| this.opacity(0.75).shadow_lg())
                    .when_some(clip.thumbnail.clone(), |this, image| {
                        this.child(
                            gpui::img(image)
                                .flex_none()
                                .h_full()
                                .w(px(72.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                    })
                    .child(div().px_1().truncate().child(match speed_badge(clip.speed) {
                        Some(badge) => format!("{badge} {}", clip.name),
                        None => clip.name.clone(),
                    }))
                    .child(fade_ramps(clip.duration, clip.fade_in, clip.fade_out))
                    .when_some(clip.peaks.clone(), |this, peaks| {
                        this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(16.))
                                .bg(gpui::black().opacity(0.25))
                                .child(waveform(
                                    peaks,
                                    clip.source_start,
                                    clip.duration * clip.speed,
                                    gpui::white().opacity(0.45),
                                )),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.project
                                .update(cx, |project, cx| project.select_clip(id, cx));
                            this.begin(DragKind::MoveClip(id), event, window, cx);
                        }),
                    )
                    .when_some(handles, |this, handles| this.children(handles))
                    .into_any_element(),
            );

            // The transition button on the cut after this clip.
            if index + 1 < count && drag.is_none_or(|drag| !matches!(drag.kind, DragKind::MoveClip(_))) {
                let cut = clip.start + clip.duration;
                let active = selected_transition == Some(id);
                children.push(
                    div()
                        .id(("transition", id))
                        .absolute()
                        .top(px(VIDEO_HEIGHT / 2. - 10.))
                        .left(fraction(cut))
                        .ml(px(-10.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .border_1()
                        .text_size(px(11.))
                        .cursor_pointer()
                        .map(|this| {
                            if active {
                                this.bg(colors.primary)
                                    .text_color(colors.primary_foreground)
                                    .border_color(colors.foreground)
                            } else if clip.has_transition {
                                this.bg(colors.chart_3)
                                    .text_color(gpui::white())
                                    .border_color(gpui::white().opacity(0.6))
                            } else {
                                this.bg(colors.card)
                                    .text_color(colors.foreground)
                                    .border_color(colors.border)
                                    .hover(|style| style.bg(colors.muted))
                            }
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                window.focus(&this.focus);
                                cx.stop_propagation();
                                this.project
                                    .update(cx, |project, cx| project.select_transition(id, cx));
                            }),
                        )
                        .child(if clip.has_transition { "⧓" } else { "+" })
                        .into_any_element(),
                );
            }
        }

        let empty = count == 0;
        div()
            .id("lane-video")
            .relative()
            .h(px(VIDEO_HEIGHT))
            .rounded(theme.radius)
            .bg(colors.muted)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    this.project.update(cx, |project, cx| project.clear_selection(cx));
                }),
            )
            .when(empty, |this| {
                this.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .px_3()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child("Import media to start: it lands here, on the main track."),
                )
            })
            .children(children)
            .into_any_element()
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let span = self.span(project);
        let playhead = project.playhead;
        let playing = project.is_playing();
        let exporting = project.export_progress();
        let exported = project.exported.clone();
        let detachable = project.video.selected().is_some_and(|clip| project.video.can_detach_audio(clip));
        let (can_undo, can_redo) = (project.can_undo(), project.can_redo());
        let fraction = move |time: f64| relative((time / span) as f32);

        // Ticks a readable distance apart at this zoom.
        let visible = span / self.zoom as f64;
        let tick_step = [0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0]
            .into_iter()
            .find(|step| visible / step <= 12.0)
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
                .border_color(colors.muted_foreground.opacity(0.4))
                .text_size(px(10.))
                .text_color(colors.muted_foreground)
                .child(format_timestamp(time))
        });

        let text_lane = self.item_lane(TextTrack::Texts, TEXT_HEIGHT, colors.chart_4, &fraction, window, cx);
        // Extra lanes: overlays stack above the main track (newest on top),
        // audio lanes go below it.
        let lanes: Vec<(usize, LaneKind, crate::video_track::LaneId, bool)> = self
            .project
            .read(cx)
            .video
            .lanes()
            .iter()
            .enumerate()
            .map(|(index, lane)| (index, lane.kind, lane.id, lane.muted))
            .collect();
        let video_lanes: Vec<_> = lanes.iter().filter(|l| l.1 == LaneKind::Video).rev().cloned().collect();
        let audio_lanes: Vec<_> = lanes.iter().filter(|l| l.1 == LaneKind::Audio).cloned().collect();
        let overlay_rows: Vec<AnyElement> = video_lanes
            .iter()
            .map(|(index, ..)| self.extra_lane(*index, &fraction, window, cx))
            .collect();
        let audio_rows: Vec<AnyElement> = audio_lanes
            .iter()
            .map(|(index, ..)| self.extra_lane(*index, &fraction, window, cx))
            .collect();
        let lane_label = |name: String, lane: crate::video_track::LaneId, muted: bool| {
            div()
                .h(px(LANE_HEIGHT))
                .flex()
                .items_center()
                .justify_between()
                .gap_1()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(name)
                .child(
                    Button::new(("mute", lane), if muted { "🔇" } else { "🔈" })
                        .size(ButtonSize::IconXSmall)
                        .variant(ButtonVariant::Ghost)
                        .on_click(on_project(&self.project, move |project, cx| {
                            project.toggle_lane_mute(lane, cx)
                        })),
                )
                .into_any_element()
        };
        let overlay_labels: Vec<AnyElement> = video_lanes
            .iter()
            .enumerate()
            .map(|(n, (_, _, id, muted))| lane_label(format!("Overlay {}", video_lanes.len() - n), *id, *muted))
            .collect();
        let audio_labels: Vec<AnyElement> = audio_lanes
            .iter()
            .enumerate()
            .map(|(n, (_, _, id, muted))| lane_label(format!("Audio {}", n + 1), *id, *muted))
            .collect();
        let video_lane = self.video_lane(&fraction, window, cx);
        let caption_lane =
            self.item_lane(TextTrack::Captions, CAPTION_HEIGHT, colors.chart_2, &fraction, window, cx);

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
        let zoom = self.zoom;

        div()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(8.))
            .overflow_hidden()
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
                            .on_click(on_project(&self.project, |project, cx| project.toggle_play(cx))),
                    )
                    .child(
                        Button::new("undo", "↶ Undo")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .disabled(!can_undo)
                            .on_click(on_project(&self.project, |project, cx| project.undo(cx))),
                    )
                    .child(
                        Button::new("redo", "↷ Redo")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .disabled(!can_redo)
                            .on_click(on_project(&self.project, |project, cx| project.redo(cx))),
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
                        Button::new("duplicate", "Duplicate")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| project.duplicate(cx))),
                    )
                    .child(
                        Button::new("freeze", "Freeze (F)")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| project.freeze_frame(cx))),
                    )
                    .child(
                        Button::new("detach-audio", "Detach audio")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .disabled(!detachable)
                            .on_click(on_project(&self.project, |project, cx| project.detach_audio(cx))),
                    )
                    .child(
                        Button::new("delete", "Delete")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(on_project(&self.project, |project, cx| project.delete_selected(cx))),
                    )
                    .child(
                        Button::new("snap", "🧲 Snap")
                            .size(ButtonSize::Small)
                            .variant(if self.snapping { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.snapping = !this.snapping;
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(12.)))
                    .child(
                        Button::new("zoom-out", "−")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom / 1.5, cx))),
                    )
                    .child(
                        div()
                            .w(px(44.))
                            .text_center()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(format!("{:.0}%", zoom * 100.0)),
                    )
                    .child(
                        Button::new("zoom-in", "+")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom * 1.5, cx))),
                    )
                    .child(
                        Button::new("zoom-fit", "Fit")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.set_zoom(1.0, cx))),
                    )
                    .child(div().flex_1())
                    .when_some(exported, |this, path| {
                        this.child(
                            Button::new("show-export", "Show file")
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Ghost)
                                .on_click(move |_, _, cx| cx.reveal_path(&path)),
                        )
                    })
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
                                    project.export_dialog = true;
                                    cx.notify();
                                })),
                        ),
                    }),
            )
            .child(
                div()
                    .id("tracks-vertical")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .w(px(LABEL_WIDTH))
                            .child(label("", RULER_HEIGHT))
                            .child(label("Text", TEXT_HEIGHT))
                            .children(overlay_labels)
                            .child(label("Main", VIDEO_HEIGHT))
                            .children(audio_labels)
                            .child(label("Captions", CAPTION_HEIGHT)),
                    )
                    .child(
                        div()
                            .id("tracks-scroll")
                            .flex_1()
                            .min_w_0()
                            .overflow_x_scroll()
                            .track_scroll(&self.scroll)
                            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                                // Cmd/Ctrl + wheel zooms, like CapCut.
                                if event.modifiers.secondary() {
                                    let dy = event.delta.pixel_delta(window.line_height()).y;
                                    let factor = if dy > px(0.) { 1.1 } else { 1.0 / 1.1 };
                                    this.set_zoom(this.zoom * factor, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(
                                div()
                                    .id("timeline-content")
                                    .relative()
                                    .w(relative(zoom))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| {})
                                            .absolute()
                                            .size_full(),
                                    )
                                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                                        this.drag_to(event, cx)
                                    }))
                                    .on_mouse_up(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.finish(cx)),
                                    )
                                    .on_mouse_up_out(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.finish(cx)),
                                    )
                                    // The ruler: hold and drag here to move the playhead.
                                    .child(
                                        div()
                                            .id("ruler")
                                            .relative()
                                            .h(px(RULER_HEIGHT))
                                            .cursor(CursorStyle::ResizeLeftRight)
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                                    this.begin(DragKind::Playhead, event, window, cx)
                                                }),
                                            )
                                            .children(ticks),
                                    )
                                    .child(text_lane)
                                    .children(overlay_rows)
                                    .child(video_lane)
                                    .children(audio_rows)
                                    .child(caption_lane)
                                    .when_some(self.snap_line, |this, line| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .bottom_0()
                                                .left(fraction(line))
                                                .w(px(1.))
                                                .bg(gpui::yellow()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .left(fraction(playhead))
                                            .ml(px(-1.))
                                            .w(px(2.))
                                            .bg(colors.foreground),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left(fraction(playhead))
                                            .ml(px(-6.))
                                            .w(px(12.))
                                            .h(px(14.))
                                            .rounded_b_md()
                                            .bg(colors.foreground),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drags an edge through `moves` (seconds from where it was grabbed)
    /// and returns the clip's start, media start and length after each.
    fn drag(video: &mut VideoTrack, kind: DragKind, moves: &[f64]) -> Vec<(f64, f64, f64)> {
        let start_value = trimmed(video, kind).unwrap();
        moves
            .iter()
            .map(|moved| {
                let delta = start_value + moved - trimmed(video, kind).unwrap();
                match kind {
                    DragKind::TrimClip(id, edge) => {
                        video.trim(id, edge, delta);
                        let placed = video.placed().find(|placed| placed.clip.id == id).unwrap();
                        (placed.start, placed.clip.source_start, placed.clip.duration)
                    }
                    DragKind::TrimLaneClip(id, edge) => {
                        video.trim_lane_clip(id, edge, delta);
                        let clip = video.lane_clip(id).unwrap().1;
                        (clip.start, clip.source_start, clip.duration)
                    }
                    _ => unreachable!(),
                }
            })
            .collect()
    }

    /// Wherever the mouse went before, an edge ends up where one trim from
    /// the start of the drag would put it, also back from a limit.
    #[test]
    fn a_dragged_edge_follows_the_mouse() {
        let moves = [0.1, 0.4, 1.0, 1.0, 100.0, 0.5, -0.3, -100.0, -100.0, -0.5, 0.0, 0.7];
        let info = |still| media::MediaInfo {
            duration: if still { 5.0 } else { 20.0 },
            video: Some(media::VideoInfo { width: 160, height: 90, frame_rate: 30.0 }),
            has_audio: !still,
            still,
        };
        for (still, frozen, speed) in [
            (true, false, 1.0),
            (false, true, 1.0),
            (false, false, 1.0),
            (false, false, 0.5),
            (false, false, 2.0),
            (false, false, 4.0),
        ] {
            let mut video = VideoTrack::default();
            let media = video.add_media("a".into(), info(still));
            video.append(media);
            let main = if frozen {
                video.freeze_at(1.0, 2.0).unwrap()
            } else {
                video.append(media).unwrap()
            };
            let lane = video.add_to_lane(LaneKind::Video, media, 30.0).unwrap();
            // Neighbours on the lane, for the drag to run into.
            let lane_media = video.add_media("b".into(), info(true));
            video.add_to_lane(LaneKind::Video, lane_media, 24.0).unwrap();
            for clip in [main, lane] {
                video.set_speed(clip, speed);
            }
            if !still && !frozen {
                video.trim(main, Edge::Start, 1.0);
            }
            if !still {
                video.trim_lane_clip(lane, Edge::Start, 1.0);
            }
            for edge in [Edge::Start, Edge::End] {
                for kind in [DragKind::TrimClip(main, edge), DragKind::TrimLaneClip(lane, edge)] {
                    let dragged = drag(&mut video.clone(), kind, &moves);
                    for (moved, dragged) in moves.iter().zip(dragged) {
                        let once = drag(&mut video.clone(), kind, &[*moved])[0];
                        let off = (once.0 - dragged.0).abs() + (once.1 - dragged.1).abs() + (once.2 - dragged.2).abs();
                        assert!(off < 1e-6, "{kind:?} still {still} frozen {frozen} {speed}x by {moved}: {dragged:?}, not {once:?}");
                    }
                    // Within its limits it moves by just what the mouse did.
                    let mut moved = video.clone();
                    let before = trimmed(&moved, kind).unwrap();
                    drag(&mut moved, kind, &[0.05, -0.1, 0.1]);
                    let change = trimmed(&moved, kind).unwrap() - before;
                    let at_media_end = edge == Edge::End && !still && !(frozen && matches!(kind, DragKind::TrimClip(..)));
                    let expected = if at_media_end { 0.0 } else { 0.1 };
                    assert!((change - expected).abs() < 1e-6, "{kind:?} {speed}x moved {change}");
                }
            }
        }
    }
}
