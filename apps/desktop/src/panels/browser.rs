use gpui::{
    Context, Entity, ObjectFit, PathPromptOptions, Window, div, img, prelude::*, px,
};

use crate::autocaption::Quality;
use crate::captions::{format_timestamp, srt};
use crate::components::{Button, ButtonSize, ButtonVariant, Label, Separator};
use crate::panels::{format_duration, on_project, select_caption_on_click};
use crate::project::{ImportTarget, Project, TextPreset};
use crate::video_track::LaneKind;
use crate::theme::ActiveTheme;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Media,
    Text,
    Captions,
}

/// Left panel: the media library and the caption list.
pub(crate) struct Browser {
    project: Entity<Project>,
    tab: Tab,
    /// The speech language list is open.
    choosing_language: bool,
    /// The "listen to" list is open.
    choosing_source: bool,
}

impl Browser {
    pub(crate) fn new(project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        cx.observe(&project, |_, _, cx| cx.notify()).detach();
        Self {
            project,
            tab: Tab::Media,
            choosing_language: false,
            choosing_source: false,
        }
    }

    fn import_media(&mut self, cx: &mut Context<Self>) {
        self.import(ImportTarget::Main, cx)
    }

    /// Asks where a missing media file is now.
    fn locate(&mut self, media: crate::video_track::MediaId, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Locate".into()),
        });
        let generation = self.project.read(cx).generation();
        let project = self.project.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = project.update(cx, |project, cx| {
                        if project.generation() == generation {
                            project.relink(media, path, cx)
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn import(&mut self, target: ImportTarget, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import".into()),
        });
        let generation = self.project.read(cx).generation();
        let project = self.project.clone();
        cx.spawn(async move |_, cx| {
            let paths = paths.await;
            let _ = project.update(cx, |project, cx| match paths {
                _ if project.generation() != generation => {}
                Ok(Ok(Some(paths))) => project.import_to(paths, target, cx),
                Ok(Err(error)) => {
                    project.status =
                        Some(format!("No file dialog here ({error}): drop files on the window instead").into());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    fn import_srt(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        let generation = self.project.read(cx).generation();
        let project = self.project.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = project.update(cx, |project, cx| {
                if project.generation() != generation {
                    return;
                }
                project.status = Some(match std::fs::read_to_string(&path) {
                    Ok(contents) => {
                        let cues = srt::parse(&contents);
                        let count = cues.len();
                        project.replace_captions(cues, cx);
                        format!("Imported {count} captions").into()
                    }
                    Err(error) => format!("Could not read file: {error}").into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn export_srt(&mut self, cx: &mut Context<Self>) {
        let contents = self.project.read(cx).captions.to_srt();
        let directory = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = cx.prompt_for_new_path(&directory, Some("captions.srt"));
        let project = self.project.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = project.update(cx, |project, cx| {
                project.status = Some(if project.uses_file(&path) {
                    crate::project::FILE_IN_USE.into()
                } else {
                    match std::fs::write(&path, contents) {
                        Ok(()) => format!("Saved {}", path.display()).into(),
                        Err(error) => format!("Could not save file: {error}").into(),
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks which speech model to use (and whether to download it), then
    /// starts transcribing.
    fn auto_captions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.project.read(cx);
        let source = project.effective_caption_source();
        let source_name = project.caption_source_label(source);
        if project.video.transcription_plan(source).is_none() {
            let message = if project.video.media().is_empty() {
                "Import a video or audio with speech first".to_string()
            } else {
                format!("{source_name} has no sound to listen to")
            };
            self.project.update(cx, |project, cx| {
                project.status = Some(message.into());
                cx.notify();
            });
            return;
        }
        let label = |quality: Quality, name: &str| {
            if quality.is_downloaded() {
                format!("{name}")
            } else {
                format!("{name} ({} MB download)", quality.megabytes())
            }
        };
        let labels = Quality::ALL.map(|quality| label(quality, quality.label()));
        let replacing = match (project.captions.captions().is_empty(), source) {
            (true, _) => "",
            (false, crate::video_track::CaptionSource::All) => {
                " The current captions are replaced; Cmd/Ctrl+Z brings them back."
            }
            (false, _) => {
                " Captions in that stretch of the timeline are replaced, the others kept; \
                 Cmd/Ctrl+Z brings them back."
            }
        };
        let detail = format!(
            "OpenCut listens to {source_name} and writes captions with their timing, in the \
             language spoken. It runs on this computer; the speech model is downloaded once, \
             the first time.{replacing}"
        );
        let answer = window.prompt(
            gpui::PromptLevel::Info,
            "Generate captions automatically?",
            Some(&detail),
            &[labels[1].as_str(), labels[0].as_str(), labels[2].as_str(), "Cancel"],
            cx,
        );
        let project = self.project.clone();
        cx.spawn(async move |_, cx| {
            let quality = match answer.await {
                Ok(0) => Quality::Better,
                Ok(1) => Quality::Fast,
                Ok(2) => Quality::Best,
                _ => return,
            };
            let _ = project.update(cx, |project, cx| project.auto_captions(quality, cx));
        })
        .detach();
    }

    /// The speech language, and the models with their download buttons.
    fn speech_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let language = project.caption_language;
        let downloading = project.model_download();

        let picker = div()
            .flex()
            .items_center()
            .gap_1()
            .child(Label::new("Spoken language").muted())
            .child(
                Button::new("language", format!("{} ▾", language.label()))
                    .size(ButtonSize::XSmall)
                    .variant(ButtonVariant::Outline)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.choosing_language = !this.choosing_language;
                        cx.notify();
                    })),
            );
        let list = self.choosing_language.then(|| {
            div()
                .id("languages")
                .flex()
                .flex_wrap()
                .gap_1()
                .max_h(px(140.))
                .overflow_y_scroll()
                .p_1()
                .rounded(theme.radius)
                .border_1()
                .border_color(colors.border)
                .children(crate::autocaption::Language::ALL.map(|choice| {
                    Button::new(choice.label(), choice.label())
                        .size(ButtonSize::XSmall)
                        .variant(if choice == language {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choosing_language = false;
                            this.project.update(cx, |project, cx| {
                                project.caption_language = choice;
                                cx.notify();
                            });
                        }))
                }))
        });

        let models = Quality::ALL.map(|quality| {
            let state: gpui::AnyElement = match downloading {
                Some((current, fraction)) if current == quality => div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .child(format!("{:.0}%", fraction * 100.0))
                    .child(
                        Button::new(("cancel-model", quality as usize), "Cancel")
                            .size(ButtonSize::XSmall)
                            .variant(ButtonVariant::Ghost)
                            .on_click(on_project(&self.project, |project, cx| {
                                project.cancel_model_download(cx)
                            })),
                    )
                    .into_any_element(),
                _ if quality.is_downloaded() => div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("✓ Downloaded")
                    .into_any_element(),
                _ => Button::new(("download-model", quality as usize), "⬇ Download")
                    .size(ButtonSize::XSmall)
                    .variant(ButtonVariant::Outline)
                    .disabled(downloading.is_some())
                    .on_click(on_project(&self.project, move |project, cx| {
                        project.download_model(quality, cx)
                    }))
                    .into_any_element(),
            };
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(format!("{} · {} MB", quality.label(), quality.megabytes()))
                .child(state)
        });

        // What to listen to: all tracks as heard, one track, or the
        // selected clip (Kdenlive's scopes, CapCut-style controls).
        use crate::video_track::{CaptionSource, LaneKind};
        let current = project.effective_caption_source();
        let mut sources = vec![CaptionSource::All, CaptionSource::Main];
        sources.extend(project.video.lanes().iter().filter_map(|lane| {
            let heard = lane.clips.iter().any(|clip| {
                project.video.asset(clip.media).is_some_and(|asset| asset.info.has_audio)
            });
            (heard || lane.kind == LaneKind::Audio).then_some(CaptionSource::Lane(lane.id))
        }));
        if let Some(clip) = project.video.selected() {
            sources.push(CaptionSource::Clip(clip));
        }
        let source_labels: Vec<(CaptionSource, String)> = sources
            .into_iter()
            .map(|source| (source, project.caption_source_label(source)))
            .collect();
        let source_picker = div()
            .flex()
            .items_center()
            .gap_1()
            .child(Label::new("Listen to").muted())
            .child(
                Button::new("caption-source", format!("{} ▾", project.caption_source_label(current)))
                    .size(ButtonSize::XSmall)
                    .variant(ButtonVariant::Outline)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.choosing_source = !this.choosing_source;
                        this.choosing_language = false;
                        cx.notify();
                    })),
            );
        let source_list = self.choosing_source.then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .p_1()
                .rounded(theme.radius)
                .border_1()
                .border_color(colors.border)
                .children(source_labels.into_iter().enumerate().map(|(index, (source, label))| {
                    Button::new(("source", index), label)
                        .size(ButtonSize::XSmall)
                        .variant(if source == current {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choosing_source = false;
                            this.project.update(cx, |project, cx| {
                                project.caption_source = source;
                                cx.notify();
                            });
                        }))
                }))
        });

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(source_picker)
            .when_some(source_list, |this, list| this.child(list))
            .child(picker)
            .when_some(list, |this, list| this.child(list))
            .child(Label::new("Speech models (each knows every language)").muted())
            .children(models)
            .into_any_element()
    }

    fn tab_button(&self, tab: Tab, label: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(label, label)
            .size(ButtonSize::Small)
            .variant(if self.tab == tab {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
    }

    fn media_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);

        let items = project.video.media().iter().map(|asset| {
            let thumbnail = project.thumbnails.get(&asset.id).cloned();
            let details = match asset.info.video {
                Some(video) if asset.info.still => format!("Photo · {}×{}", video.width, video.height),
                Some(video) => format!(
                    "{} · {}×{}",
                    format_duration(asset.info.duration),
                    video.width,
                    video.height
                ),
                None => format!("{} · audio", format_duration(asset.info.duration)),
            };
            let id = asset.id;
            let has_video = asset.info.video.is_some();
            let has_audio = asset.info.has_audio;
            let missing = project.missing.contains(&id);
            div()
                .flex()
                .gap_2()
                .p_1p5()
                .items_center()
                .rounded(theme.radius)
                .hover(|style| style.bg(colors.sidebar_accent.opacity(0.5)))
                .child(
                    div()
                        .flex_none()
                        .w(px(64.))
                        .h(px(36.))
                        .rounded_sm()
                        .overflow_hidden()
                        .bg(gpui::black())
                        .when_some(thumbnail, |this, image| {
                            this.child(img(image).size_full().object_fit(ObjectFit::Cover))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().truncate().child(asset.name.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(details),
                        ),
                )
                .when(missing, |this| {
                    this.child(
                        Button::new(("locate", id), "Missing — Locate…")
                            .size(ButtonSize::XSmall)
                            .variant(ButtonVariant::Destructive)
                            .on_click(cx.listener(move |this, _, _, cx| this.locate(id, cx))),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .when(has_video && !missing, |this| {
                            this.child(
                                Button::new(("add-main", id), "+ Main")
                                    .size(ButtonSize::XSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(on_project(&self.project, move |project, cx| {
                                        project.add_to_timeline(id, cx)
                                    })),
                            )
                            .child(
                                Button::new(("add-overlay", id), "+ Overlay")
                                    .size(ButtonSize::XSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(on_project(&self.project, move |project, cx| {
                                        project.add_to_lane(LaneKind::Video, id, cx)
                                    })),
                            )
                        })
                        .when(has_audio && !missing, |this| {
                            this.child(
                                Button::new(("add-audio", id), "+ Audio")
                                    .size(ButtonSize::XSmall)
                                    .variant(ButtonVariant::Outline)
                                    .on_click(on_project(&self.project, move |project, cx| {
                                        project.add_to_lane(LaneKind::Audio, id, cx)
                                    })),
                            )
                        }),
                )
        });

        let empty = project.video.media().is_empty();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .p_2()
                    .child(
                        Button::new("import-media", "Import media")
                            .size(ButtonSize::Small)
                            .on_click(cx.listener(|this, _, _, cx| this.import_media(cx))),
                    )
                    .child(
                        Button::new("import-music", "♪ Add music / audio")
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Outline)
                            .on_click(cx.listener(|this, _, _, cx| this.import(ImportTarget::Audio, cx))),
                    ),
            )
            .child(Separator::horizontal())
            .child(
                div()
                    .id("media-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_0p5()
                    .p_1()
                    .overflow_y_scroll()
                    .when(empty, |this| {
                        this.child(
                            div()
                                .p_2()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(
                                    "Import videos (mp4, mov, mkv, webm…) and photos (png, jpg, \
                                     webp), or drop them on the window: they go to the end of \
                                     the main track. Music and other sound go to an audio track \
                                     at the playhead. Use + Overlay to lay a video over the main one.",
                                ),
                        )
                    })
                    .children(items),
            )
    }

    fn text_tab(&self, window: &mut Window) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let presets = TextPreset::ALL.map(|preset| {
            div()
                .id(preset.label())
                .flex()
                .items_center()
                .justify_center()
                .h(px(56.))
                .rounded(theme.radius)
                .border_1()
                .border_color(colors.border)
                .bg(gpui::black())
                .cursor_pointer()
                .hover(|style| style.border_color(colors.ring))
                .map(|this| match preset {
                    TextPreset::Plain => this.text_color(gpui::white()).text_sm().child("Default text"),
                    TextPreset::Title => this
                        .text_color(gpui::white())
                        .text_lg()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child("Title"),
                    TextPreset::Label => this.child(
                        div()
                            .px_2()
                            .bg(gpui::rgba(0x000000b3))
                            .text_color(gpui::rgb(0xFFD60A))
                            .text_xs()
                            .child("Label"),
                    ),
                })
                .on_click(on_project(&self.project, move |project, cx| project.add_text(preset, cx)))
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap_2()
            .p_2()
            .child(Label::new("Click to add at the playhead").muted())
            .child(div().flex().flex_col().gap_2().children(presets))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("Edit the words in the inspector, drag the text in the preview to place it."),
            )
    }

    fn captions_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let speech = self.speech_settings(window, cx);
        let theme = window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let track = &project.captions;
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
                .on_click(select_caption_on_click(&self.project, caption.id))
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

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .child(match project.autocaption_progress() {
                        Some(fraction) => div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(6.))
                                    .rounded_full()
                                    .bg(colors.muted)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(colors.primary)
                                            .w(gpui::relative(fraction.clamp(0.0, 1.0))),
                                    ),
                            )
                            .child(
                                Button::new("cancel-autocaption", "Cancel")
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(on_project(&self.project, |project, cx| {
                                        project.cancel_autocaption(cx)
                                    })),
                            )
                            .into_any_element(),
                        None => Button::new("auto-captions", "✨ Auto captions")
                            .size(ButtonSize::Small)
                            .full_width()
                            .on_click(cx.listener(|this, _, window, cx| this.auto_captions(window, cx)))
                            .into_any_element(),
                    })
                    .child(speech)
                    .child(Label::new(format!("{selected}/{total} selected")).muted())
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
                                    .on_click(on_project(&self.project, |project, cx| {
                                        project.add_caption(cx)
                                    })),
                            )
                            .child(
                                Button::new("select-all", "Select all")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Small)
                                    .on_click(on_project(&self.project, |project, cx| {
                                        project.captions.select_all();
                                        cx.notify();
                                    })),
                            ),
                    ),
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

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let status = self.project.read(cx).status.clone();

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
                    .gap_1()
                    .p_2()
                    .child(self.tab_button(Tab::Media, "Media", cx))
                    .child(self.tab_button(Tab::Text, "Text", cx))
                    .child(self.tab_button(Tab::Captions, "Captions", cx)),
            )
            .child(Separator::horizontal())
            .map(|this| match self.tab {
                Tab::Media => this.child(self.media_tab(window, cx)),
                Tab::Text => this.child(self.text_tab(window)),
                Tab::Captions => this.child(self.captions_tab(window, cx)),
            })
            .when_some(status, |this, status| {
                this.child(Separator::horizontal())
                    .child(div().p_2().child(Label::new(status).muted()))
            })
    }
}
