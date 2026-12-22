//! The controls under the picture: playback, time, loudness, and how the
//! picture is shown.

use std::time::Instant;

use gpui::{AnyElement, Context, Div, FontFeatures, SharedString, Window, deferred, div, prelude::*, px};

use super::{Menu, Preview};
use crate::assets::{FONT, Icon};
use crate::components::{
    Button, ButtonSize, ButtonVariant, POPOVER_CONTEXT, SliderRange, SliderRow, icon_view, leave_field, level_meter,
    menu, menu_line, slider, switch_row,
};
use crate::panels::on_project;
use crate::theme::ActiveTheme;
use crate::video_track::{Aspect, MAX_VOLUME};

/// 1:02:05:12 is an hour, 2 minutes, 5 seconds and 12 frames.
pub(super) fn timecode(seconds: f64, rate: f64) -> String {
    let seconds = seconds.max(0.0) + 1e-6;
    let whole = seconds as u64;
    // Counted within the second, so uneven rates never drift.
    let frame = ((seconds.fract() * rate + 0.01) as u64).min((rate.ceil() as u64).saturating_sub(1));
    let (hours, minutes, rest) = (whole / 3600, whole / 60 % 60, whole % 60);
    let tail = format!("{minutes:02}:{rest:02}:{frame:02}");
    if hours > 0 { format!("{hours}:{tail}") } else { tail }
}

/// Text whose digits all take the same room, so that a running time stands
/// still.
fn steady(text: String) -> Div {
    let font = gpui::Font {
        features: FontFeatures(std::sync::Arc::new(vec![("tnum".to_string(), 1)])),
        ..gpui::font(FONT)
    };
    div().flex_none().font(font).child(text)
}

/// A little frame in a format's shape.
fn ratio_drawing(shape: (f32, f32), room: f32, color: gpui::Hsla) -> Div {
    let scale = room / shape.0.max(shape.1);
    div().flex().flex_none().items_center().justify_center().size(px(room)).child(
        div()
            .w(px((shape.0 * scale).round()))
            .h(px((shape.1 * scale).round()))
            .rounded(px(2.))
            .border_1()
            .border_color(color),
    )
}

fn shape_of(aspect: Aspect, output: (u32, u32), current: Aspect) -> (f32, f32) {
    match aspect {
        Aspect::Original if current == Aspect::Original => (output.0 as f32, output.1 as f32),
        Aspect::Original | Aspect::Landscape16x9 => (16.0, 9.0),
        Aspect::Portrait9x16 => (9.0, 16.0),
        Aspect::Square => (1.0, 1.0),
        Aspect::Portrait4x5 => (4.0, 5.0),
        Aspect::Landscape4x3 => (4.0, 3.0),
    }
}

/// The zooms in the menu; `None` fits the panel.
const ZOOMS: [(Option<f32>, &str); 4] =
    [(None, "Fit"), (Some(0.5), "50%"), (Some(1.0), "100%"), (Some(2.0), "200%")];

impl Preview {
    /// A button whose menu opens over it.
    fn menu_button(&self, which: Menu, button: Button, content: Option<Div>, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(which);
        div()
            .relative()
            .flex_none()
            .child(button.selected(open).on_click(cx.listener(move |this, _, window, cx| {
                // The press already closed it: this click isn't to open it.
                let just_closed =
                    this.menu_closed.take().is_some_and(|(menu, at)| menu == which && at.elapsed().as_millis() < 500);
                this.menu = (!just_closed && this.menu != Some(which)).then_some(which);
                if this.menu.is_some() {
                    window.focus(&this.menu_focus);
                }
                cx.notify();
            })))
            .when_some(content.filter(|_| open), |this, content| {
                this.child(
                    deferred(
                        content
                            .bottom(px(34.))
                            .right_0()
                            .track_focus(&self.menu_focus)
                            .key_context(POPOVER_CONTEXT)
                            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    this.close_menu(window, cx);
                                }
                                cx.stop_propagation();
                            }))
                            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                this.menu_closed = this.menu.map(|menu| (menu, Instant::now()));
                                this.close_menu(window, cx);
                            })),
                    )
                    .with_priority(1),
                )
            })
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.menu_focus.is_focused(window) {
            leave_field(window, cx);
        }
        cx.notify();
    }

    /// One line of a menu: a drawing, a name, a hint, and a tick.
    fn choice(
        &self,
        id: SharedString,
        drawing: Option<Div>,
        label: &'static str,
        hint: &'static str,
        on: bool,
        window: &Window,
    ) -> gpui::Stateful<Div> {
        let colors = window.theme().colors;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .h(px(28.))
            .px_2()
            .rounded(px(5.))
            .text_xs()
            .cursor_pointer()
            .hover(|style| style.bg(colors.accent))
            .children(drawing)
            .child(div().flex_none().child(label))
            .child(div().flex_1().text_color(colors.muted_foreground).child(hint))
            .child(div().w(px(14.)).flex_none().when(on, |this| this.child(icon_view(Icon::Check, 13., colors.primary))))
    }

    fn format_menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = window.theme().colors;
        let video = &self.project.read(cx).video;
        let (current, output) = (video.aspect(), video.output_size());
        menu(window).w(px(250.)).children(Aspect::ALL.map(|aspect| {
            let on = aspect == current;
            let color = if on { colors.primary } else { colors.muted_foreground };
            let drawing = ratio_drawing(shape_of(aspect, output, current), 18., color);
            self.choice(format!("format-{}", aspect.label()).into(), Some(drawing), aspect.label(), aspect.hint(), on, window)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_menu(window, cx);
                    this.project.update(cx, |project, cx| project.set_aspect(aspect, cx));
                }))
        }))
    }

    fn view_menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = window.theme().colors;
        let title = |text: &'static str| {
            div().px_2().pt_1().pb_0p5().text_xs().text_color(colors.muted_foreground).child(text)
        };
        let this = cx.entity();
        let toggle = |change: fn(&mut Self, bool)| {
            let this = this.clone();
            move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                this.update(cx, |this, cx| {
                    change(this, on);
                    cx.notify();
                });
            }
        };
        menu(window)
            .w(px(190.))
            .child(title("Zoom"))
            .children(ZOOMS.map(|(zoom, label)| {
                self.choice(format!("zoom-{label}").into(), None, label, "", self.zoom == zoom, window).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.close_menu(window, cx);
                        this.set_zoom(zoom, cx);
                    }),
                )
            }))
            .child(menu_line(window))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .child(switch_row("safe-areas", "Safe areas", self.safe_areas, window, toggle(|this, on| this.safe_areas = on)))
                    .child(switch_row("thirds", "Thirds", self.thirds, window, toggle(|this, on| this.thirds = on))),
            )
            .child(menu_line(window))
            .child(title("Quality"))
            .children([(false, "Full", "Sharper"), (true, "Half", "Smoother playback")].map(|(half, label, hint)| {
                self.choice(format!("quality-{label}").into(), None, label, hint, self.half == half, window).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.close_menu(window, cx);
                        this.half = half;
                        this.request_frame(cx);
                    }),
                )
            }))
    }

    fn volume_menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = window.theme().colors;
        let project = self.project.clone();
        let volume = project.read(cx).video.master_volume();
        menu(window).w(px(270.)).p_3().gap_2().child(
            SliderRow::new("project-volume", "Volume", volume, SliderRange { min: 0.0, max: MAX_VOLUME, rest: 1.0 })
                .percent()
                .label_width(48.)
                .on_change(move |volume, new_step, cx| {
                    project.update(cx, |project, cx| project.set_master_volume(volume, new_step, cx));
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child("Of the whole project, also when exported"),
        )
    }

    pub(super) fn transport(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = window.theme().colors;
        let project = self.project.read(cx);
        let (playhead, duration, rate) = (project.playhead, project.duration(), project.frame_rate());
        let (playing, levels, fullscreen) = (project.is_playing(), project.levels, project.ui.fullscreen);
        let volume = project.video.master_volume();
        let (aspect, output) = (project.video.aspect(), project.video.output_size());
        let empty = duration <= 0.0;
        // What goes first when there is less and less room.
        let width = if fullscreen { f32::MAX } else { self.drawn_width };
        let (jumps, roomy, tight) = (width >= 540., width >= 420., width < 290.);

        let step = |id: &'static str, icon: Icon, name: &'static str, keys: &'static str| {
            Button::icon(id, icon, name).keys(keys).size(ButtonSize::IconSmall).disabled(empty)
        };
        let playback = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_0p5()
            .when(jumps, |this| {
                this.child(step("to-start", Icon::SkipBack, "Go to the start", "Home").on_click(on_project(
                    &self.project,
                    |project, cx| project.seek(0.0, cx),
                )))
            })
            .when(!tight, |this| {
                this.child(step("frame-back", Icon::StepBack, "Previous frame", "Left").on_click(on_project(
                    &self.project,
                    |project, cx| project.step_frames(-1, cx),
                )))
            })
            .child(
                Button::icon("play", if playing { Icon::Pause } else { Icon::Play }, if playing { "Pause" } else { "Play" })
                    .keys("Space")
                    .variant(ButtonVariant::Secondary)
                    .disabled(empty)
                    .on_click(on_project(&self.project, |project, cx| project.toggle_play(cx))),
            )
            .when(!tight, |this| {
                this.child(step("frame-on", Icon::StepForward, "Next frame", "Right").on_click(on_project(
                    &self.project,
                    |project, cx| project.step_frames(1, cx),
                )))
            })
            .when(jumps, |this| {
                this.child(step("to-end", Icon::SkipForward, "Go to the end", "End").on_click(on_project(
                    &self.project,
                    |project, cx| project.seek(project.duration(), cx),
                )))
            });

        let time = div()
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .child(steady(timecode(playhead, rate)).text_color(colors.foreground))
            .when(roomy, |this| {
                this.child(steady(format!("/ {}", timecode(duration, rate))).text_color(colors.muted_foreground))
            });

        let volume_icon = if volume > 0.0 { Icon::Volume2 } else { Icon::VolumeX };
        let volume_menu = (self.menu == Some(Menu::Volume)).then(|| self.volume_menu(window, cx));
        let sound = self.menu_button(
            Menu::Volume,
            Button::icon("volume", volume_icon, "Project volume").size(ButtonSize::IconSmall),
            volume_menu,
            cx,
        );
        let format_menu = (self.menu == Some(Menu::Format)).then(|| self.format_menu(window, cx));
        let format = if jumps {
            let icon = match output.0.cmp(&output.1) {
                std::cmp::Ordering::Greater => Icon::RectangleHorizontal,
                std::cmp::Ordering::Equal => Icon::Square,
                std::cmp::Ordering::Less => Icon::RectangleVertical,
            };
            Button::new("format", aspect.label()).with_icon(icon).tooltip("Format").size(ButtonSize::XSmall)
        } else {
            Button::icon("format", Icon::Ratio, format!("Format: {}", aspect.label())).size(ButtonSize::IconSmall)
        };
        let format = self.menu_button(Menu::Format, format.variant(ButtonVariant::Ghost), format_menu, cx);
        let view_menu = (self.menu == Some(Menu::View)).then(|| self.view_menu(window, cx));
        let zoom = self.zoom.map_or("Fit".to_string(), |zoom| format!("{:.0}%", zoom * 100.0));
        let view = if roomy {
            Button::new("view", zoom).tooltip("Zoom, guides and quality").size(ButtonSize::XSmall)
        } else {
            Button::icon("view", Icon::ZoomIn, "Zoom, guides and quality").size(ButtonSize::IconSmall)
        };
        let view = self.menu_button(Menu::View, view.variant(ButtonVariant::Ghost), view_menu, cx);
        let (screen_icon, screen_name) =
            if fullscreen { (Icon::Minimize, "Leave full screen") } else { (Icon::Maximize, "Full screen") };
        let showing = div()
            .flex()
            .flex_1()
            .items_center()
            .justify_end()
            .gap_0p5()
            .when(roomy, |this| this.child(div().flex_none().w(px(9.)).h(px(18.)).mr_1().child(level_meter(levels, true, window))))
            .when(!tight, |this| this.child(sound))
            .when(!tight && !fullscreen, |this| this.child(format).child(view))
            .child(
                Button::icon("fullscreen", screen_icon, screen_name)
                    .keys("F")
                    .size(ButtonSize::IconSmall)
                    .on_click(on_project(&self.project, |project, cx| project.toggle_fullscreen(cx))),
            );

        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(40.))
            .px_2()
            .child(div().flex_1().min_w_0().overflow_hidden().child(time))
            .child(playback)
            .child(showing);
        if !fullscreen {
            return bar.border_t_1().border_color(colors.border.opacity(0.6)).into_any_element();
        }
        // There is no timeline here: a line to move along instead.
        let project = self.project.clone();
        let range = SliderRange { min: 0.0, max: duration.max(0.1) as f32, rest: 0.0 };
        let scrub = slider("scrub", playhead as f32, range, &self.scrubbing, window, move |time, _, cx| {
            project.update(cx, |project, cx| project.seek(time.into(), cx));
        });
        div()
            .absolute()
            .bottom(px(20.))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .occlude()
                    .w(px(620.))
                    .max_w(gpui::relative(0.94))
                    .px_2()
                    .pt_1()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover.opacity(0.94))
                    .shadow_lg()
                    .child(div().px_2().child(scrub))
                    .child(bar),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::timecode;

    #[test]
    fn time_is_shown_in_frames() {
        assert_eq!(timecode(0.0, 30.0), "00:00:00");
        assert_eq!(timecode(5.4, 30.0), "00:05:12");
        assert_eq!(timecode(3725.5, 24.0), "1:02:05:12");
        // One frame on is one more, also where fractions round down.
        assert_eq!(timecode(29.0 / 30.0, 30.0), "00:00:29");
        assert_eq!(timecode(0.9999, 29.97), "00:00:29");
    }
}
