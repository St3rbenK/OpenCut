//! The heads of the tracks, left of them: name, lock, eye and sound. They
//! are dragged to change which overlay covers which.

use gpui::{AnyElement, Context, Entity, Focusable, MouseButton, MouseDownEvent, Window, div, prelude::*, px};

use super::Timeline;
use super::drags::DragKind;
use super::scene::{track_color, track_state};
use super::view::{RULER_HEIGHT, Row, RowKind};
use crate::assets::Icon;
use crate::components::{
    Button, ButtonSize, FieldDone, SliderRange, SliderRow, TextInput, icon_view, leave_field, one_line, popover,
    popover_surface, switch_row,
};
use crate::panels::on_project;
use crate::project::TextTrack;
use crate::theme::ActiveTheme;
use crate::video_track::{LaneKind, TrackId};

const WIDTH: f32 = 128.;

impl Timeline {
    pub(super) fn heads(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = window.theme().colors;
        let view = self.view();
        let rows: Vec<Row> = self.rows.list.clone();
        let shown = rows.into_iter().filter(|row| {
            let y = view.top + row.y;
            y < view.height && y + row.height > 0.0
        });
        let heads: Vec<AnyElement> = shown.map(|row| self.head(row, view.top + row.y, window, cx)).collect();
        let line = self
            .drag
            .as_ref()
            .filter(|drag| drag.began)
            .and_then(|drag| match drag.kind {
                DragKind::Lane(lane) => self.lane_place(lane, drag.at(), cx),
                _ => None,
            });
        div()
            .id("track-heads")
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .border_r_1()
            .border_color(colors.border)
            .on_scroll_wheel(cx.listener(Self::wheel))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(RULER_HEIGHT))
                    .bottom_0()
                    .overflow_hidden()
                    .children(heads)
                    .when_some(line, |this, (_, y)| {
                        let line = div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(view.top + y - 1.0))
                            .h(px(2.));
                        this.child(line.bg(colors.primary))
                    }),
            )
            .into_any_element()
    }

    fn head(&self, row: Row, y: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = window.theme().colors;
        let base = || {
            div()
                .absolute()
                .left(px(4.))
                .right(px(4.))
                .top(px(y))
                .h(px(row.height))
                .rounded(px(5.))
                .text_size(px(11.))
        };
        let track = match row.kind {
            RowKind::Track(track) => track,
            RowKind::Captions | RowKind::Texts => {
                let captions = row.kind == RowKind::Captions;
                let (id, icon, name, color) = if captions {
                    ("head-captions", Icon::Captions, "Captions", colors.track_caption)
                } else {
                    ("head-texts", Icon::Type, "Text", colors.track_text)
                };
                let which = if captions {
                    TextTrack::Captions
                } else {
                    TextTrack::Texts
                };
                return base()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_1p5()
                    .hover(|style| style.bg(colors.muted.opacity(0.6)))
                    .child(icon_view(icon, 13., color))
                    .child(div().flex_1().min_w_0().child(one_line(name)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.text_track_menu(which, event.position, cx)
                        }),
                    )
                    .into_any_element();
            }
        };
        let project = self.project.read(cx);
        let color = track_color(project, track, &colors);
        let (hidden, muted, locked) = track_state(project, track);
        let kind = match track {
            TrackId::Main => None,
            TrackId::Lane(id) => project
                .video
                .lanes()
                .iter()
                .find(|lane| lane.id == id)
                .map(|lane| lane.kind),
        };
        let sound = kind == Some(LaneKind::Audio);
        let (icon, key) = match (track, kind) {
            (TrackId::Main, _) => (Icon::Film, 0),
            (TrackId::Lane(id), Some(LaneKind::Audio)) => (Icon::Music, id),
            (TrackId::Lane(id), _) => (Icon::Layers, id),
        };
        let name = project.track_name(track);
        let volume = project.track_volume(track);
        let dragged = matches!((&self.drag, track), (Some(drag), TrackId::Lane(id)) if drag.began && drag.kind == DragKind::Lane(id));
        let field = self
            .renaming
            .as_ref()
            .filter(|(renaming, _)| *renaming == track)
            .map(|(_, field)| field.clone());
        let button = |id: &'static str, icon: Icon, name: &'static str, on: bool| {
            let color = if on {
                colors.primary
            } else {
                colors.muted_foreground.opacity(0.75)
            };
            Button::icon((id, key), icon, name)
                .size(ButtonSize::IconXSmall)
                .icon_color(color)
        };
        let open_volume = (self.volume_of == Some(track)).then(|| self.volume_card(track, window, cx));

        base()
            .id(("head", key))
            .flex()
            .flex_col()
            .justify_center()
            .px_1p5()
            .bg(if dragged { colors.accent } else { colors.card })
            .hover(|style| style.bg(colors.muted.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if this.renaming.as_ref().is_some_and(|(renaming, _)| *renaming == track) {
                        window.prevent_default();
                        return;
                    }
                    window.focus(&this.focus);
                    // Or whatever is around takes the focus from the name.
                    window.prevent_default();
                    if event.click_count == 2 {
                        this.drag = None;
                        this.rename(track, window, cx);
                    } else if let TrackId::Lane(lane) = track {
                        this.hold(DragKind::Lane(lane), event.position, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| this.track_menu(track, event.position, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(18.))
                    .child(icon_view(icon, 13., color))
                    .child(match field {
                        Some(field) => div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(3.))
                            .bg(colors.background)
                            .child(field)
                            .into_any_element(),
                        None => div().flex_1().min_w_0().child(one_line(name)).into_any_element(),
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .ml(px(-4.))
                    .child(
                        button(
                            "lock",
                            if locked { Icon::Lock } else { Icon::LockOpen },
                            if locked { "Unlock" } else { "Lock" },
                            locked,
                        )
                        .on_click(on_project(&self.project, move |project, cx| {
                            project.set_track_locked(track, !locked, cx)
                        })),
                    )
                    .when(!sound, |this| {
                        let (icon, name) = if hidden {
                            (Icon::EyeOff, "Show")
                        } else {
                            (Icon::Eye, "Hide")
                        };
                        this.child(
                            button("hide", icon, name, hidden)
                                .on_click(on_project(&self.project, move |project, cx| {
                                    project.set_track_hidden(track, !hidden, cx)
                                })),
                        )
                    })
                    .child({
                        let (icon, name) = if muted {
                            (Icon::VolumeX, "Unmute")
                        } else {
                            (Icon::Volume2, "Mute")
                        };
                        button("mute", icon, name, muted).on_click(on_project(&self.project, move |project, cx| {
                            project.set_track_muted(track, !muted, cx)
                        }))
                    })
                    .child(
                        div()
                            .id(("volume", key))
                            .px_1()
                            .rounded(px(4.))
                            .text_size(px(10.))
                            .text_color(if (volume - 1.0).abs() > 0.004 {
                                colors.primary
                            } else {
                                colors.muted_foreground
                            })
                            .cursor_pointer()
                            .hover(|style| style.bg(colors.accent))
                            .child(format!("{:.0}%", volume * 100.0))
                            .tooltip(|_, cx| crate::components::Tooltip::view("Track volume".into(), None, cx))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.volume_of = (this.volume_of != Some(track)).then_some(track);
                                cx.notify();
                            })),
                    )
                    .children(open_volume),
            )
            .into_any_element()
    }

    /// A track's volume, and whether it gives way to the others.
    fn volume_card(&self, track: TrackId, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let project = self.project.read(cx);
        let volume = project.track_volume(track);
        let duck = match track {
            TrackId::Lane(id) => project
                .video
                .lanes()
                .iter()
                .find(|lane| lane.id == id && lane.kind == LaneKind::Audio)
                .map(|lane| (id, lane.duck)),
            TrackId::Main => None,
        };
        let (change, ducking) = (self.project.clone(), self.project.clone());
        popover(
            popover_surface(window)
                .flex()
                .flex_col()
                .gap_1()
                .w(px(270.))
                .p_3()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.volume_of = None;
                    cx.notify();
                }))
                .child(
                    SliderRow::new(
                        "track-volume",
                        "Volume",
                        volume,
                        SliderRange {
                            min: 0.0,
                            max: 2.0,
                            rest: 1.0,
                        },
                    )
                    .percent()
                    .label_width(48.)
                    .on_change(move |value, new_step, cx| {
                        change.update(cx, |project, cx| project.set_track_volume(track, value, new_step, cx))
                    }),
                )
                .when_some(duck, |this, (lane, on)| {
                    this.child(switch_row(
                        "track-duck",
                        "Quieter under other sound",
                        on,
                        window,
                        move |on, _, cx| ducking.update(cx, |project, cx| project.set_lane_duck(lane, on, cx)),
                    ))
                }),
        )
    }

    pub(super) fn rename(&mut self, track: TrackId, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.project.read(cx).track_name(track);
        let field = cx.new(|cx| {
            let mut field = TextInput::new("Name", cx).bare();
            field.set_content(name, cx);
            field.select_everything(cx);
            field
        });
        window.focus(&field.focus_handle(cx));
        cx.subscribe_in(&field, window, |this, field, done: &FieldDone, window, cx| {
            this.renamed(field, done.keep, cx);
            leave_field(window, cx);
        })
        .detach();
        // Clicking elsewhere keeps it too.
        cx.on_blur(&field.focus_handle(cx), window, {
            let field = field.clone();
            move |this, _, cx| this.renamed(&field, true, cx)
        })
        .detach();
        self.renaming = Some((track, field));
        cx.notify();
    }

    fn renamed(&mut self, field: &Entity<TextInput>, keep: bool, cx: &mut Context<Self>) {
        let Some((track, _)) = self.renaming.take_if(|(_, renaming)| renaming == field) else {
            return;
        };
        let name = field.read(cx).content().to_string();
        cx.notify();
        if keep && name != self.project.read(cx).track_name(track) {
            self.project
                .update(cx, |project, cx| project.rename_track(track, &name, cx));
        }
    }
}
