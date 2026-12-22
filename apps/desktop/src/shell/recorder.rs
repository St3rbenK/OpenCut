//! The voice-over controls: a card over the timeline that leaves the rest
//! of the window usable.

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};

use super::Shell;
use crate::assets::Icon;
use crate::components::{Button, ButtonVariant, Select, SelectOption, icon_view, level_meter, one_line, switch_row};
use crate::panels::format_duration;
use crate::project::VoiceOver;
use crate::theme::ActiveTheme;

impl Shell {
    pub(super) fn recorder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = window.theme().colors;
        let project = self.project.read(cx);
        let state = project.voice_over();
        let muted = project.record_muted;
        let mut options: Vec<SelectOption> = vec!["System default".into()];
        options.extend(project.microphones.iter().map(|name| SelectOption::from(name.clone())));
        let chosen = project.microphone.as_ref().and_then(|name| project.microphones.iter().position(|m| m == name));
        let chosen = chosen.map_or(0, |at| at + 1);

        let status = match state {
            None => "From the playhead on".to_string(),
            Some(VoiceOver::Countdown(left)) => format!("Starting in {left}"),
            Some(VoiceOver::Opening) => "Opening the microphone…".into(),
            Some(VoiceOver::Recording { seconds, .. }) => format_duration(seconds),
            Some(VoiceOver::Saving) => "Saving…".into(),
        };
        let level = match state {
            Some(VoiceOver::Recording { level, .. }) => level,
            _ => 0.0,
        };
        let project = self.project.clone();
        let setup = state.is_none().then(|| {
            let (pick, mute) = (project.clone(), project.clone());
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(Select::new("microphone", options, Some(chosen)).icon(Icon::Mic).on_pick(
                    move |index, _, cx| {
                        pick.update(cx, |project, cx| {
                            let name = index.checked_sub(1).and_then(|at| project.microphones.get(at));
                            project.microphone = name.cloned();
                            cx.notify();
                        })
                    },
                ))
                .child(switch_row("record-muted", "Silence the timeline meanwhile", muted, window, move |on, _, cx| {
                    mute.update(cx, |project, cx| {
                        project.record_muted = on;
                        cx.notify();
                    })
                }))
        });
        let act = project.clone();
        let button = match state {
            None => Button::new("record", "Record")
                .with_icon(Icon::Mic)
                .full_width()
                .on_click(move |_, _, cx| act.update(cx, |project, cx| project.start_recording(cx))),
            Some(VoiceOver::Recording { .. }) => Button::new("record", "Stop")
                .with_icon(Icon::Square)
                .full_width()
                .keys("Space")
                .on_click(move |_, _, cx| act.update(cx, |project, cx| project.stop_recording(cx))),
            Some(_) => Button::new("record", "Cancel")
                .variant(ButtonVariant::Secondary)
                .full_width()
                .disabled(state == Some(VoiceOver::Saving))
                .on_click(move |_, _, cx| act.update(cx, |project, cx| project.cancel_recording(cx))),
        };
        let recording = matches!(state, Some(VoiceOver::Recording { .. }));
        div()
            .absolute()
            .bottom(px(28.))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .occlude()
                    .w(px(320.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .shadow_lg()
                    .text_xs()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon_view(
                                Icon::Mic,
                                15.,
                                if recording { colors.destructive } else { colors.muted_foreground },
                            ))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Voice-over"))
                            .child(one_line(status).flex_1().text_color(colors.muted_foreground))
                            .child(Button::icon("close-recorder", Icon::X, "Close").disabled(state.is_some()).on_click(
                                move |_, _, cx| project.update(cx, |project, cx| project.toggle_recorder(cx)),
                            )),
                    )
                    .children(setup)
                    .when(recording, |this| {
                        this.child(div().h(px(8.)).child(level_meter((level, level), false, window)))
                    })
                    .child(button),
            )
            .into_any_element()
    }
}
