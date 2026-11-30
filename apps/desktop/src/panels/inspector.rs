use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, SharedString, Window, div, prelude::*,
    px, rgb,
};

use crate::captions::{
    CAPTION_COLORS, CaptionId, CaptionPosition, SelectionStyle, Shared, StyleChange,
};
use crate::components::{Button, ButtonSize, ButtonVariant, Label, Separator, TextChanged, TextInput};
use crate::panels::format_duration;
use crate::project::{Project, TextTrack};
use crate::theme::ActiveTheme;
use crate::video_track::{MAX_TRANSITION, Transition, TransitionKind};

/// Style editor. Every change applies to all selected captions or text
/// items at once; fields where the selection disagrees show as mixed.
pub(crate) struct Inspector {
    track: Entity<Project>,
    text: Entity<TextInput>,
    /// The single item whose text the field is editing.
    editing: Option<(TextTrack, CaptionId)>,
}

impl Inspector {
    pub(crate) fn new(track: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| TextInput::new("Type the text…", cx));
        cx.subscribe(&text, |this, _, TextChanged(content), cx| {
            if let Some((which, id)) = this.editing {
                this.track.update(cx, |project, cx| {
                    project.set_item_text(which, id, content.to_string(), cx);
                });
            }
        })
        .detach();
        cx.observe(&track, |this, project, cx| {
            let project = project.read(cx);
            // The one selected caption or text item, if exactly one is.
            let single = [TextTrack::Texts, TextTrack::Captions]
                .into_iter()
                .find_map(|which| {
                    let track = project.track(which);
                    (track.selection_len() == 1)
                        .then(|| track.selected_captions().next())
                        .flatten()
                        .map(|item| (which, item.id, item.text.clone()))
                });
            let editing = single.as_ref().map(|(which, id, _)| (*which, *id));
            let content = single
                .map(|(_, _, text)| text.replace('\n', " "))
                .unwrap_or_default();
            // A new item, or its text changed from elsewhere (undo).
            if editing != this.editing || this.text.read(cx).content() != content.as_str() {
                this.editing = editing;
                this.text.update(cx, |input, cx| input.set_content(content, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            track,
            text,
            editing: None,
        }
    }
}

fn apply(
    track: &Entity<Project>,
    change: StyleChange,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let track = track.clone();
    move |_, _, cx| track.update(cx, |project, cx| project.apply_style(change, cx))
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
    fn style_controls(
        &self,
        style: SelectionStyle,
        free_position: bool,
        window: &mut Window,
    ) -> Vec<AnyElement> {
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
            if free_position {
                section(
                    "Position",
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child("Drag the text in the preview to place it."),
                )
                .into_any_element()
            } else {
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
                .into_any_element()
            },
        ]
    }

    fn transition_controls(&self, transition: Transition, window: &mut Window) -> Vec<AnyElement> {
        let colors = window.theme().colors;
        let project = &self.track;
        let set = move |transition: Option<Transition>| {
            let project = project.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                project.update(cx, |project, cx| project.set_transition(transition, cx))
            }
        };
        let kinds = TransitionKind::ALL.map(|kind| {
            Button::new(SharedString::from(format!("transition-{}", kind.label())), kind.label())
                .size(ButtonSize::Small)
                .variant(if transition.kind == kind {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Outline
                })
                .on_click(set(Some(Transition { kind, ..transition })))
        });
        let step = |delta: f64| Transition {
            duration: (transition.duration + delta).clamp(0.1, MAX_TRANSITION),
            ..transition
        };
        vec![
            section("Type", div().flex().flex_wrap().gap_1().children(kinds)).into_any_element(),
            section(
                "Duration",
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("transition-shorter", "−")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Outline)
                            .on_click(set(Some(step(-0.1)))),
                    )
                    .child(
                        div()
                            .min_w(px(64.))
                            .text_center()
                            .text_sm()
                            .child(format!("{:.1} s", transition.duration)),
                    )
                    .child(
                        Button::new("transition-longer", "+")
                            .size(ButtonSize::IconSmall)
                            .variant(ButtonVariant::Outline)
                            .on_click(set(Some(step(0.1)))),
                    ),
            )
            .into_any_element(),
            Button::new("transition-remove", "Remove transition")
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Destructive)
                .on_click(set(None))
                .into_any_element(),
            div()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child("The two clips overlap around the cut; the timeline keeps its length.")
                .into_any_element(),
        ]
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let project = self.track.read(cx);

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

        // A selected transition.
        if let Some(transition) = project
            .selected_transition
            .and_then(|clip| project.video.transition_after(clip))
        {
            return panel
                .child(Label::new("Transition"))
                .child(Separator::horizontal())
                .children(self.transition_controls(transition, window));
        }

        // A selected clip: on the main track or an extra lane.
        struct ClipView {
            id: crate::video_track::ClipId,
            title: &'static str,
            name: String,
            start: f64,
            source_start: f64,
            duration: f64,
            volume: f32,
            has_audio: bool,
            overlay: Option<(f32, (f32, f32))>,
            /// Main-track clips: how the picture fills the frame.
            fit: Option<crate::video_track::FitMode>,
            /// Audio lanes: (lane, ducked under the other tracks).
            duck: Option<(crate::video_track::LaneId, bool)>,
        }
        let clip = project.video.selected().and_then(|id| {
            if let Some((lane, clip)) = project.video.lane_clip(id) {
                let asset = project.video.asset(clip.media)?;
                let video = lane.kind == crate::video_track::LaneKind::Video;
                return Some(ClipView {
                    id,
                    title: if video { "Overlay clip" } else { "Audio clip" },
                    name: asset.name.clone(),
                    start: clip.start,
                    source_start: clip.source_start,
                    duration: clip.duration,
                    volume: clip.volume,
                    has_audio: asset.info.has_audio,
                    overlay: video.then_some((clip.scale, clip.position)),
                    fit: None,
                    duck: (!video).then_some((lane.id, lane.duck)),
                });
            }
            let placed = project.video.placed().find(|placed| placed.clip.id == id)?;
            let asset = project.video.asset(placed.clip.media)?;
            Some(ClipView {
                id,
                title: "Video clip",
                name: asset.name.clone(),
                start: placed.start,
                source_start: placed.clip.source_start,
                duration: placed.clip.duration,
                volume: placed.clip.volume,
                has_audio: asset.info.has_audio,
                overlay: None,
                fit: asset.info.video.map(|_| placed.clip.fit),
                duck: None,
            })
        });
        if let Some(clip) = clip {
            let row = |label: &'static str, value: String| {
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(colors.muted_foreground).child(label))
                    .child(value)
            };
            let id = clip.id;
            let volume = clip.volume;
            let set_volume = |value: f32| {
                let project = self.track.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    project.update(cx, |project, cx| project.set_volume(id, value, cx))
                }
            };
            let (speed, fade_in, fade_out, length) =
                project.video.timing(id).unwrap_or((1.0, 0.0, 0.0, clip.duration));
            let set_speed = |value: f64| {
                let project = self.track.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    project.update(cx, |project, cx| project.set_speed(id, value, cx))
                }
            };
            let speed_section = section(
                "Speed",
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("speed-down", "−")
                                    .size(ButtonSize::IconSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(set_speed(((speed - 0.05) * 100.0).round() / 100.0)),
                            )
                            .child(div().min_w(px(56.)).text_center().text_sm().child(format!("{speed:.2}×")))
                            .child(
                                Button::new("speed-up", "+")
                                    .size(ButtonSize::IconSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(set_speed(((speed + 0.05) * 100.0).round() / 100.0)),
                            ),
                    )
                    .child(div().flex().flex_wrap().gap_1().children(
                        [0.25, 0.5, 1.0, 1.5, 2.0, 4.0].map(|preset: f64| {
                            Button::new(SharedString::from(format!("speed-{preset}")), format!("{preset}×"))
                                .size(ButtonSize::XSmall)
                                .variant(if (speed - preset).abs() < 1e-6 {
                                    ButtonVariant::Default
                                } else {
                                    ButtonVariant::Outline
                                })
                                .on_click(set_speed(preset))
                        }),
                    ))
                    .child(div().text_xs().text_color(colors.muted_foreground).child(
                        "The voice keeps its pitch. The clip gets shorter when faster.",
                    )),
            );
            let fades = clip.has_audio.then(|| {
                let set_fades = |fade_in: f64, fade_out: f64| {
                    let project = self.track.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        project.update(cx, |project, cx| project.set_fades(id, fade_in, fade_out, cx))
                    }
                };
                let longest = (length / 2.0).min(crate::video_track::MAX_FADE);
                let stepper = |name: &'static str, value: f64, on: Box<dyn Fn(f64) -> (f64, f64)>| {
                    let down = on(((value - 0.25) * 4.0).round() / 4.0);
                    let up = on(((value + 0.25) * 4.0).round() / 4.0);
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().w(px(60.)).text_xs().child(name))
                        .child(
                            Button::new(SharedString::from(format!("{name}-down")), "−")
                                .size(ButtonSize::IconSmall)
                                .variant(ButtonVariant::Outline)
                                .disabled(value <= 0.0)
                                .on_click(set_fades(down.0, down.1)),
                        )
                        .child(div().min_w(px(48.)).text_center().text_sm().child(format!("{value:.2} s")))
                        .child(
                            Button::new(SharedString::from(format!("{name}-up")), "+")
                                .size(ButtonSize::IconSmall)
                                .variant(ButtonVariant::Outline)
                                .disabled(value >= longest - 1e-6)
                                .on_click(set_fades(up.0, up.1)),
                        )
                };
                section(
                    "Sound fades",
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(stepper("Fade in", fade_in, Box::new(move |v| (v, fade_out))))
                        .child(stepper("Fade out", fade_out, Box::new(move |v| (fade_in, v)))),
                )
            });
            let duck = clip.duck.map(|(lane, ducked)| {
                let project = self.track.clone();
                section(
                    "This audio track",
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Button::new("duck", if ducked { "✓ Auto-duck on" } else { "Auto-duck" })
                                .size(ButtonSize::Small)
                                .variant(if ducked { ButtonVariant::Default } else { ButtonVariant::Outline })
                                .on_click(move |_, _, cx| {
                                    project.update(cx, |project, cx| project.set_lane_duck(lane, !ducked, cx))
                                }),
                        )
                        .child(div().text_xs().text_color(colors.muted_foreground).child(
                            "Lowers this track (music) while the other tracks have sound, \
                             like a voice, and brings it back after.",
                        )),
                )
            });
            let sound = clip.has_audio.then(|| {
                section(
                    "Volume",
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("volume-down", "−")
                                .size(ButtonSize::IconSmall)
                                .variant(ButtonVariant::Outline)
                                .on_click(set_volume((volume - 0.1).max(0.0))),
                        )
                        .child(
                            div()
                                .min_w(px(56.))
                                .text_center()
                                .text_sm()
                                .child(format!("{:.0}%", volume * 100.0)),
                        )
                        .child(
                            Button::new("volume-up", "+")
                                .size(ButtonSize::IconSmall)
                                .variant(ButtonVariant::Outline)
                                .on_click(set_volume(volume + 0.1)),
                        )
                        .child(
                            Button::new("mute-clip", if volume == 0.0 { "Unmute" } else { "Mute" })
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Ghost)
                                .on_click(set_volume(if volume == 0.0 { 1.0 } else { 0.0 })),
                        ),
                )
            });
            let layout = clip.overlay.map(|(scale, position)| {
                let set_layout = |scale: f32, position: (f32, f32)| {
                    let project = self.track.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        project.update(cx, |project, cx| {
                            project.set_overlay_layout(id, scale, position, cx)
                        })
                    }
                };
                let places: [(&'static str, (f32, f32)); 5] = [
                    ("Center", (0.5, 0.5)),
                    ("Top left", (0.0, 0.0)),
                    ("Top right", (1.0, 0.0)),
                    ("Bottom left", (0.0, 1.0)),
                    ("Bottom right", (1.0, 1.0)),
                ];
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section(
                        "Size",
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("overlay-smaller", "−")
                                    .size(ButtonSize::IconSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(set_layout(scale - 0.1, position)),
                            )
                            .child(
                                div()
                                    .min_w(px(56.))
                                    .text_center()
                                    .text_sm()
                                    .child(format!("{:.0}%", scale * 100.0)),
                            )
                            .child(
                                Button::new("overlay-larger", "+")
                                    .size(ButtonSize::IconSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(set_layout(scale + 0.1, position)),
                            ),
                    ))
                    .child(section(
                        "Position",
                        div().flex().flex_wrap().gap_1().children(places.map(|(name, place)| {
                            Button::new(SharedString::from(format!("place-{name}")), name)
                                .size(ButtonSize::Small)
                                .variant(if position == place {
                                    ButtonVariant::Default
                                } else {
                                    ButtonVariant::Outline
                                })
                                .on_click(set_layout(scale, place))
                        })),
                    ))
            });
            let fit = clip.fit.map(|current| {
                use crate::video_track::FitMode;
                section(
                    "In the frame",
                    div().flex().gap_1().children([(FitMode::Fit, "Fit"), (FitMode::Fill, "Fill")].map(
                        |(mode, name)| {
                            let project = self.track.clone();
                            Button::new(SharedString::from(format!("fit-{name}")), name)
                                .size(ButtonSize::Small)
                                .variant(if current == mode {
                                    ButtonVariant::Default
                                } else {
                                    ButtonVariant::Outline
                                })
                                .on_click(move |_, _, cx| {
                                    project.update(cx, |project, cx| project.set_fit(id, mode, cx))
                                })
                        },
                    )),
                )
            });
            return panel
                .child(Label::new(clip.title))
                .child(div().text_sm().child(clip.name))
                .child(Separator::horizontal())
                .when_some(fit, |this, fit| this.child(fit))
                .when_some(sound, |this, sound| this.child(sound))
                .when_some(fades, |this, fades| this.child(fades))
                .when_some(duck, |this, duck| this.child(duck))
                .child(speed_section)
                .when_some(layout, |this, layout| this.child(layout))
                .child(Separator::horizontal())
                .child(row("Starts at", format_duration(clip.start)))
                .child(row("Duration", format_duration(clip.duration)))
                .child(row("From media time", format_duration(clip.source_start)))
                .child(div().text_xs().text_color(colors.muted_foreground).child(
                    "Drag the clip to move it, or its edges to trim. \
                     S splits at the playhead · Backspace deletes.",
                ));
        }

        // Captions or text items.
        let (which, count, style) = if project.texts.selection_len() > 0 {
            (TextTrack::Texts, project.texts.selection_len(), project.texts.selection_style())
        } else {
            (
                TextTrack::Captions,
                project.captions.selection_len(),
                project.captions.selection_style(),
            )
        };
        let noun = match (which, count) {
            (TextTrack::Texts, 1) => "text",
            (TextTrack::Texts, _) => "texts",
            (TextTrack::Captions, 1) => "caption",
            (TextTrack::Captions, _) => "captions",
        };
        let Some(style) = style else {
            return panel
                .child(Label::new("Inspector"))
                .child(Separator::horizontal())
                .child(div().text_xs().text_color(colors.muted_foreground).child(
                    "Select a clip, a transition, a text or captions in the timeline. \
                     Several captions or texts can be styled together.",
                ));
        };

        panel
            .child(Label::new(if which == TextTrack::Texts { "Text" } else { "Caption" }))
            .child(Label::new(format!("{count} {noun} selected")).muted())
            .when(count == 1, |this| this.child(self.text.clone()))
            .child(Separator::horizontal())
            .children(self.style_controls(style, which == TextTrack::Texts, window))
    }
}
