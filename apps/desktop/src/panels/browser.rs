use gpui::{App, Context, Entity, PathPromptOptions, SharedString, Window, div, prelude::*, px};

use crate::captions::{CaptionTrack, format_timestamp, srt};
use crate::components::{Button, ButtonSize, ButtonVariant, Label, Separator};
use crate::panels::select_caption_on_click;
use crate::theme::ActiveTheme;

/// Caption list: shows every caption and lets you select several at once.
pub(crate) struct Browser {
    track: Entity<CaptionTrack>,
    status: Option<SharedString>,
}

impl Browser {
    pub(crate) fn new(track: Entity<CaptionTrack>, cx: &mut Context<Self>) -> Self {
        cx.observe(&track, |_, _, cx| cx.notify()).detach();
        Self {
            track,
            status: None,
        }
    }

    fn import_srt(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        let track = self.track.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let status = match std::fs::read_to_string(&path) {
                Ok(contents) => {
                    let cues = srt::parse(&contents);
                    let count = cues.len();
                    let _ = track.update(cx, |track, cx| {
                        track.replace_all(cues);
                        cx.notify();
                    });
                    format!("Imported {count} captions")
                }
                Err(error) => format!("Could not read file: {error}"),
            };
            let _ = this.update(cx, |this, cx| {
                this.status = Some(status.into());
                cx.notify();
            });
        })
        .detach();
    }

    fn export_srt(&mut self, cx: &mut Context<Self>) {
        let contents = self.track.read(cx).to_srt();
        let directory = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = cx.prompt_for_new_path(&directory, Some("captions.srt"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let status = match std::fs::write(&path, contents) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(error) => format!("Could not save file: {error}"),
            };
            let _ = this.update(cx, |this, cx| {
                this.status = Some(status.into());
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let track = self.track.read(cx);
        let selected = track.selection_len();
        let total = track.captions().len();

        let rows = track.captions().iter().map(|caption| {
            let is_selected = track.is_selected(caption.id);
            div()
                .id(("caption-row", caption.id))
                .flex()
                .flex_col()
                .gap_0p5()
                .px_2()
                .py_1p5()
                .rounded(theme.radius)
                .border_1()
                .cursor_pointer()
                .map(|row| {
                    if is_selected {
                        row.bg(colors.sidebar_accent)
                            .text_color(colors.sidebar_accent_foreground)
                            .border_color(colors.sidebar_ring)
                    } else {
                        row.border_color(gpui::transparent_black())
                            .hover(|style| style.bg(colors.sidebar_accent.opacity(0.5)))
                    }
                })
                .on_click(select_caption_on_click(&self.track, caption.id))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!(
                            "{} → {}",
                            format_timestamp(caption.start),
                            format_timestamp(caption.end)
                        )),
                )
                .child(div().text_sm().child(caption.text.replace('\n', " ")))
        });

        let track_entity = self.track.clone();
        div()
            .flex()
            .flex_col()
            .w_1_4()
            .h_full()
            .border_r_1()
            .border_color(colors.sidebar_border)
            .bg(colors.sidebar)
            .text_color(colors.sidebar_foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(Label::new("Captions"))
                            .child(Label::new(format!("{selected}/{total} selected")).muted()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("import-srt", "Import SRT")
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Small)
                                    .on_click(cx.listener(|this, _, _, cx| this.import_srt(cx))),
                            )
                            .child(
                                Button::new("export-srt", "Export SRT")
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Small)
                                    .on_click(cx.listener(|this, _, _, cx| this.export_srt(cx))),
                            )
                            .child(
                                Button::new("add-caption", "Add")
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Small)
                                    .on_click({
                                        let track = track_entity.clone();
                                        move |_, _, cx: &mut App| {
                                            track.update(cx, |track, cx| {
                                                track.add_caption();
                                                cx.notify();
                                            })
                                        }
                                    }),
                            )
                            .child(
                                Button::new("select-all", "Select all")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Small)
                                    .on_click({
                                        let track = track_entity.clone();
                                        move |_, _, cx: &mut App| {
                                            track.update(cx, |track, cx| {
                                                track.select_all();
                                                cx.notify();
                                            })
                                        }
                                    }),
                            ),
                    )
                    .when_some(self.status.clone(), |this, status| {
                        this.child(Label::new(status).muted())
                    }),
            )
            .child(Separator::horizontal())
            .child(
                div()
                    .id("caption-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_0p5()
                    .p_1()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div()
                    .p_2()
                    .text_size(px(11.))
                    .text_color(colors.muted_foreground)
                    .child("Shift-click: range · Cmd/Ctrl-click: add/remove · Esc: clear"),
            )
    }
}
