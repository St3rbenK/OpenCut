use std::path::PathBuf;

use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, PathPromptOptions,
    PromptLevel, Window, actions, deferred, div, prelude::*, px,
};

use crate::components::{Button, ButtonSize, ButtonVariant};
use crate::panels::{Browser, Inspector, Preview, Timeline};
use crate::project::Project;
use crate::theme::ActiveTheme;

actions!(
    opencut,
    [
        SelectAll, SplitClip, Undo, Redo, NewProject, OpenProject, SaveProject, SaveProjectAs, Copy,
        Cut, Paste, Duplicate, DetachAudio, ExportVideo
    ]
);

const KEY_CONTEXT: &str = "Shell";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-a", SelectAll, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-b", SplitClip, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-z", Undo, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-z", Redo, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-y", Redo, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-n", NewProject, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-o", OpenProject, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-s", SaveProject, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-s", SaveProjectAs, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-c", Copy, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-x", Cut, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-v", Paste, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-d", Duplicate, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-d", DetachAudio, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-e", ExportVideo, Some(KEY_CONTEXT)),
    ]);
    crate::components::bind_text_input_keys(cx);
}

/// The keyboard shortcuts, as listed by the ? button.
fn shortcuts() -> Vec<(String, &'static str)> {
    let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let with = |key: &str| format!("{command}{key}");
    vec![
        ("Space".into(), "Play or pause"),
        ("← →".into(), "Move 1 second (Shift: 0.1)"),
        ("↑ ↓".into(), "Previous or next cut"),
        ("Home End".into(), "Start or end"),
        ("S".into(), "Split at the playhead"),
        ("F".into(), "Freeze the picture"),
        ("Backspace".into(), "Delete the selection"),
        ("Esc".into(), "Select nothing"),
        (with("C / X / V"), "Copy, cut, paste"),
        (with("D"), "Duplicate"),
        (with("Shift+D"), "Detach a video's audio"),
        (with("Z"), "Undo"),
        (with("Shift+Z"), "Redo"),
        (with("A"), "Select all captions or texts"),
        (with("S"), "Save the project"),
        (with("O / N"), "Open or new project"),
        (with("E"), "Export the video"),
    ]
}

// Panels are entities created once in `new`, not via `cx.new` inline in
// `render`, so each keeps its own state across renders instead of being
// torn down and rebuilt on every frame. They all share one project.
pub(crate) struct Shell {
    focus_handle: FocusHandle,
    project: Entity<Project>,
    browser: Entity<Browser>,
    preview: Entity<Preview>,
    inspector: Entity<Inspector>,
    timeline: Entity<Timeline>,
    /// The recent projects menu is open.
    recent_open: bool,
    /// The shortcuts list is open.
    shortcuts_open: bool,
    /// The update banner was dismissed for this run.
    update_dismissed: bool,
}

/// Credit the H.264 codec's licence asks for, where it is Cisco's.
fn codec_notice() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    return Some(editor::openh264::NOTICE);
    #[cfg(not(target_os = "linux"))]
    None
}

fn is_project(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(crate::project_file::EXTENSION))
}

/// `file:///Users/a%20b/x.opencut` → the path.
pub(crate) fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&rest[index + 1..index + 3], 16) {
                decoded.push(byte);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    let path = String::from_utf8(decoded).ok()?;
    // Windows URLs look like file:///C:/...
    let path = if path.len() > 3 && path.as_bytes()[2] == b':' { &path[1..] } else { &path };
    Some(PathBuf::from(path))
}

impl Shell {
    pub(crate) fn new(
        opened_urls: flume::Receiver<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Files passed on the command line (or by "Open with" on Windows):
        // a project opens; media are imported.
        let paths: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            // The project remembers them, and may be opened from elsewhere.
            .map(|path| std::path::absolute(&path).unwrap_or(path.into()))
            .collect();
        let (projects, media): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|path| is_project(path));
        let project = cx.new(|cx| {
            let mut project = Project::new();
            project.start_background_tasks(cx);
            if let Some(path) = projects.into_iter().next() {
                project.open_file(path, cx);
            }
            if !media.is_empty() {
                project.import(media, cx);
            }
            project
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        // macOS hands double-clicked files over as URLs, even at launch.
        let receiving = project.clone();
        cx.spawn(async move |_, cx| {
            while let Ok(url) = opened_urls.recv_async().await {
                let Some(path) = path_from_url(&url) else {
                    continue;
                };
                let _ = receiving.update(cx, |project, cx| {
                    if is_project(&path) {
                        project.open_file(path, cx);
                    } else {
                        project.import(vec![path], cx);
                    }
                });
            }
        })
        .detach();

        // Unsaved work from last time (a crash, or closed without saving).
        cx.defer_in(window, |this: &mut Self, window, cx| this.offer_recovery(window, cx));

        Self {
            browser: cx.new(|cx| Browser::new(project.clone(), cx)),
            preview: cx.new(|cx| Preview::new(project.clone(), focus_handle.clone(), cx)),
            inspector: cx.new(|cx| Inspector::new(project.clone(), cx)),
            timeline: cx.new(|cx| Timeline::new(project.clone(), focus_handle.clone(), cx)),
            project,
            focus_handle,
            recent_open: false,
            shortcuts_open: false,
            update_dismissed: false,
        }
    }

    fn offer_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(leftover) = self.project.read(cx).leftover_autosave() else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Info,
            "Recover unsaved changes?",
            Some("OpenCut closed with changes that weren't saved."),
            &["Recover", "Discard"],
            cx,
        );
        let project = self.project.clone();
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                let _ = project.update(cx, |project, cx| project.recover_autosave(leftover, cx));
            }
            // Then the one before it, if several sessions left theirs.
            Ok(1) if std::fs::remove_file(leftover).is_ok() => {
                let _ = this.update_in(cx, |this, window, cx| this.offer_recovery(window, cx));
            }
            // Closed without an answer: it is offered again next time.
            _ => {}
        })
        .detach();
    }

    /// Runs `then` right away, or after asking, when there are unsaved
    /// changes, whether to save them, throw them away, or stay.
    fn after_saving_changes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Project, &mut Context<Project>) + 'static,
    ) {
        if !self.project.read(cx).is_dirty() {
            self.project.update(cx, then);
            return;
        }
        let name = self.project.read(cx).name();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to “{name}”?"),
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        let project = self.project.clone();
        cx.spawn(async move |_, cx| match answer.await {
            Ok(0) => {
                let _ = project.update(cx, |project, cx| project.save_then(then, cx));
            }
            Ok(1) => {
                let _ = project.update(cx, then);
            }
            _ => {}
        })
        .detach();
    }

    fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_saving_changes(window, cx, |_, cx| {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open".into()),
            });
            cx.spawn(async move |project, cx| {
                let paths = paths.await;
                let _ = project.update(cx, |project, cx| match paths {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            project.open_file(path, cx);
                        }
                    }
                    Ok(Err(error)) => {
                        project.status =
                            Some(format!("No file dialog here ({error}): drop the project on the window instead").into());
                        cx.notify();
                    }
                    _ => {}
                });
            })
            .detach();
        });
    }

    fn open_recent(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.recent_open = false;
        self.after_saving_changes(window, cx, move |project, cx| project.open_file(path, cx));
    }

    fn shortcuts_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let rows = shortcuts().into_iter().map(|(keys, action)| {
            div()
                .flex()
                .justify_between()
                .gap_4()
                .text_sm()
                .child(div().text_color(colors.muted_foreground).child(action))
                .child(div().font_weight(FontWeight::MEDIUM).child(keys))
        });
        deferred(
            div()
                .id("shortcuts-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.45))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.shortcuts_open = false;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .w(px(400.))
                        .p_5()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.popover)
                        .text_color(colors.popover_foreground)
                        .shadow_lg()
                        .child(div().text_lg().font_weight(FontWeight::BOLD).child("Keyboard shortcuts"))
                        .children(rows),
                ),
        )
        .with_priority(2)
        .into_any_element()
    }

    /// Files dropped on the window: a project opens, media are imported.
    fn dropped(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = paths.iter().find(|path| is_project(path)) {
            return self.open_recent(path.clone(), window, cx);
        }
        let paths = paths.to_vec();
        if !paths.is_empty() {
            self.with_project(cx, |project, cx| project.import(paths, cx));
        }
    }

    /// The export window: resolution, frame rate and quality, with the
    /// file size to expect.
    fn export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        use crate::export::{ExportQuality, FRAME_RATES, Resolution, encode_settings, estimated_size};
        let theme = *window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let options = project.export_options;
        let settings = encode_settings(&project.video, options);
        let size = estimated_size(&settings, project.duration());
        let source_fps = project.video.frame_rate().round() as u32;

        let row = |title: &'static str, content: gpui::AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().text_color(colors.muted_foreground).child(title))
                .child(content)
        };
        let choice = |id: String, label: String, selected: bool| {
            Button::new(gpui::SharedString::from(id), label)
                .size(ButtonSize::Small)
                .variant(if selected { ButtonVariant::Default } else { ButtonVariant::Outline })
        };
        let set = |change: Box<dyn Fn(&mut crate::export::ExportOptions)>| {
            let project = self.project.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                project.update(cx, |project, cx| {
                    change(&mut project.export_options);
                    cx.notify();
                })
            }
        };
        let resolutions = div().flex().flex_wrap().gap_1().children(Resolution::ALL.map(|resolution| {
            choice(format!("res-{}", resolution.label()), resolution.label().into(), options.resolution == resolution)
                .on_click(set(Box::new(move |o| o.resolution = resolution)))
        }));
        let rates = div().flex().flex_wrap().gap_1().children(FRAME_RATES.map(|rate| {
            let label = match rate {
                Some(fps) => format!("{fps} fps"),
                None => format!("Same ({source_fps} fps)"),
            };
            choice(format!("fps-{rate:?}"), label, options.frame_rate == rate)
                .on_click(set(Box::new(move |o| o.frame_rate = rate)))
        }));
        let qualities = div().flex().flex_wrap().gap_1().children(ExportQuality::ALL.map(|quality| {
            choice(format!("q-{}", quality.label()), quality.label().into(), options.quality == quality)
                .on_click(set(Box::new(move |o| o.quality = quality)))
        }));

        let card = div()
            .id("export-dialog")
            .flex()
            .flex_col()
            .gap_4()
            .w(px(440.))
            .p_5()
            .rounded(theme.radius)
            .border_1()
            .border_color(colors.border)
            .bg(colors.popover)
            .text_color(colors.popover_foreground)
            .shadow_lg()
            // Clicks inside don't close it.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_lg().font_weight(FontWeight::BOLD).child("Export"))
            .child(row("Resolution", resolutions.into_any_element()))
            .child(row("Frame rate", rates.into_any_element()))
            .child(row("Quality", qualities.into_any_element()))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(format!(
                        "{} × {} · {} fps · MP4 (H.264 + AAC) · about {:.0} MB",
                        settings.width,
                        settings.height,
                        settings.frame_rate,
                        (size / 1e6).max(1.0)
                    )),
            )
            .children(self::codec_notice().map(|notice| {
                div().text_xs().text_color(colors.muted_foreground).child(notice)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("export-cancel", "Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.with_project(cx, |project, cx| {
                                    project.export_dialog = false;
                                    cx.notify();
                                })
                            })),
                    )
                    .child(
                        Button::new("export-go", "Export…").on_click(cx.listener(|this, _, _, cx| {
                            this.with_project(cx, |project, cx| project.export(cx))
                        })),
                    ),
            );

        deferred(
            div()
                .id("export-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.45))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.with_project(cx, |project, cx| {
                            project.export_dialog = false;
                            cx.notify();
                        })
                    }),
                )
                .child(card),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn top_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let dirty = project.is_dirty();
        let name = project.name();
        let update = (!self.update_dismissed).then(|| project.update.clone()).flatten();
        let recent = if self.recent_open { crate::paths::recent_projects() } else { Vec::new() };

        let title = format!("{name}{} — OpenCut", if dirty { " •" } else { "" });
        window.set_window_title(&title);

        let recent_menu = self.recent_open.then(|| {
            let items: Vec<_> = recent
                .into_iter()
                .enumerate()
                .map(|(index, path)| {
                    let label = path
                        .file_stem()
                        .map_or(path.display().to_string(), |stem| stem.to_string_lossy().into_owned());
                    let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                    div()
                        .id(("recent", index))
                        .flex()
                        .flex_col()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.muted))
                        .child(div().text_sm().child(label))
                        .child(div().text_xs().text_color(colors.muted_foreground).truncate().child(folder))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_recent(path.clone(), window, cx)
                        }))
                })
                .collect();
            let empty = items.is_empty();
            deferred(
                div()
                    .absolute()
                    .top(px(34.))
                    .left(px(180.))
                    .w(px(320.))
                    .p_1()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .text_color(colors.popover_foreground)
                    .shadow_lg()
                    .when(empty, |this| {
                        this.child(div().p_2().text_xs().text_color(colors.muted_foreground).child("No recent projects"))
                    })
                    .children(items),
            )
            .with_priority(1)
        });

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(36.))
            .px_2()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.card)
            .child(div().font_weight(FontWeight::BOLD).text_sm().mr_2().child("OpenCut"))
            .child(
                Button::new("new-project", "New")
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.after_saving_changes(window, cx, |project, cx| project.new_project(cx))
                    })),
            )
            .child(
                Button::new("open-project", "Open")
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
            )
            .child(
                Button::new("recent-projects", "Recent ▾")
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.recent_open = !this.recent_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("save-project", "Save")
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.with_project(cx, |project, cx| project.save(cx))
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(format!("{name}{}", if dirty { " •" } else { "" })),
            )
            .when_some(update, |this, update| {
                let url = update.url.clone();
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(theme.radius)
                        .bg(colors.primary.opacity(0.12))
                        .text_xs()
                        .child(format!("OpenCut {} is available", update.version))
                        .child(
                            Button::new("download-update", "Download")
                                .size(ButtonSize::XSmall)
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                        .child(
                            Button::new("dismiss-update", "×")
                                .size(ButtonSize::IconXSmall)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.update_dismissed = true;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                Button::new("shortcuts", "?")
                    .size(ButtonSize::IconSmall)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shortcuts_open = true;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .ml_2()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(format!("v{}", crate::update::VERSION)),
            )
            .when_some(recent_menu, |this, menu| this.child(menu))
            .into_any_element()
    }

    fn with_project(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Project, &mut Context<Project>),
    ) {
        self.project.update(cx, action);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = window.theme().colors;
        let top_bar = self.top_bar(window, cx);
        let export_dialog = self
            .project
            .read(cx)
            .export_dialog
            .then(|| self.export_dialog(window, cx));
        let shortcuts = self.shortcuts_open.then(|| self.shortcuts_dialog(window, cx));

        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NewProject, window, cx| {
                this.after_saving_changes(window, cx, |project, cx| project.new_project(cx))
            }))
            .on_action(cx.listener(|this, _: &OpenProject, window, cx| this.open_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &SaveProject, _, cx| {
                this.with_project(cx, |project, cx| project.save(cx))
            }))
            .on_action(cx.listener(|this, _: &SaveProjectAs, _, cx| {
                this.with_project(cx, |project, cx| project.save_as(cx))
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.with_project(cx, |project, cx| {
                    let texts = project.texts.selection_len() > 0;
                    project.clear_selection(cx);
                    if texts {
                        project.texts.select_all();
                    } else {
                        project.captions.select_all();
                    }
                    cx.notify();
                })
            }))
            .on_action(cx.listener(|this, _: &Undo, _, cx| {
                this.with_project(cx, |project, cx| project.undo(cx))
            }))
            .on_action(cx.listener(|this, _: &Redo, _, cx| {
                this.with_project(cx, |project, cx| project.redo(cx))
            }))
            .on_action(cx.listener(|this, _: &SplitClip, _, cx| {
                this.with_project(cx, |project, cx| project.split_at_playhead(cx))
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                this.with_project(cx, |project, cx| project.copy(cx))
            }))
            .on_action(cx.listener(|this, _: &Cut, _, cx| {
                this.with_project(cx, |project, cx| project.cut(cx))
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                this.with_project(cx, |project, cx| project.paste(cx))
            }))
            .on_action(cx.listener(|this, _: &Duplicate, _, cx| {
                this.with_project(cx, |project, cx| project.duplicate(cx))
            }))
            .on_action(cx.listener(|this, _: &DetachAudio, _, cx| {
                this.with_project(cx, |project, cx| project.detach_audio(cx))
            }))
            .on_action(cx.listener(|this, _: &ExportVideo, _, cx| {
                this.with_project(cx, |project, cx| {
                    project.export_dialog = true;
                    cx.notify();
                })
            }))
            .on_drop(cx.listener(|this, dropped: &gpui::ExternalPaths, window, cx| {
                this.dropped(dropped.paths(), window, cx)
            }))
            // Single-key shortcuts only when no text field has the keyboard,
            // so typing never splits a clip or starts playback.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !this.focus_handle.is_focused(window) {
                    return;
                }
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                if modifiers.platform || modifiers.control || modifiers.alt {
                    return;
                }
                let step = if modifiers.shift { 0.1 } else { 1.0 };
                let handled = match keystroke.key.as_str() {
                    "space" => {
                        this.with_project(cx, |project, cx| project.toggle_play(cx));
                        true
                    }
                    "s" => {
                        this.with_project(cx, |project, cx| project.split_at_playhead(cx));
                        true
                    }
                    "backspace" | "delete" => {
                        this.with_project(cx, |project, cx| project.delete_selected(cx));
                        true
                    }
                    "f" => {
                        this.with_project(cx, |project, cx| project.freeze_frame(cx));
                        true
                    }
                    "up" | "down" => {
                        let forward = keystroke.key == "down";
                        this.with_project(cx, |project, cx| project.seek_cut(forward, cx));
                        true
                    }
                    "home" => {
                        this.with_project(cx, |project, cx| project.seek(0.0, cx));
                        true
                    }
                    "end" => {
                        this.with_project(cx, |project, cx| project.seek(project.duration(), cx));
                        true
                    }
                    "escape" if this.shortcuts_open => {
                        this.shortcuts_open = false;
                        cx.notify();
                        true
                    }
                    "escape" => {
                        this.with_project(cx, |project, cx| project.clear_selection(cx));
                        true
                    }
                    "left" => {
                        this.with_project(cx, |project, cx| project.seek(project.playhead - step, cx));
                        true
                    }
                    "right" => {
                        this.with_project(cx, |project, cx| project.seek(project.playhead + step, cx));
                        true
                    }
                    _ => false,
                };
                if handled {
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .relative()
            .child(top_bar)
            .child(
                div()
                    .flex()
                    .h_2_3()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(self.browser.clone())
                    .child(self.preview.clone())
                    .child(self.inspector.clone()),
            )
            .child(self.timeline.clone())
            .when_some(export_dialog, |this, dialog| this.child(dialog))
            .when_some(shortcuts, |this, dialog| this.child(dialog))
    }
}
