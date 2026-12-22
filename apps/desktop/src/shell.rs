use std::path::PathBuf;

use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, PathPromptOptions,
    PromptLevel, SharedString, Window, actions, deferred, div, prelude::*, px,
};

use crate::assets::{FONT, Icon};
use crate::components::{
    Button, ButtonSize, ButtonVariant, Orientation, ResizablePanelGroup, icon_view, menu, menu_item,
    menu_line, modal, segmented,
};
use crate::panels::{Browser, Inspector, Preview, Timeline};
use crate::project::Project;
use crate::theme::{ActiveTheme, ThemeChoice};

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
    /// Every panel, with the dividers between them.
    workspace: Entity<ResizablePanelGroup>,
    /// The project menu, behind the logo, is open.
    menu_open: bool,
    /// The start screen: new, open, recent projects.
    home_open: bool,
    /// The project's generation when last seen: a new one leaves the start
    /// screen.
    generation: u64,
    /// The last message shown at the bottom, and when it leaves.
    toast: Option<SharedString>,
    toasts: usize,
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

fn project_label(path: &std::path::Path) -> String {
    path.file_stem().map_or(path.display().to_string(), |stem| stem.to_string_lossy().into_owned())
}

/// "Ctrl+S", or "⌘S" on a Mac.
pub(crate) fn with_command(key: &str) -> SharedString {
    if cfg!(target_os = "macos") {
        format!("⌘{}", key.replace("Shift+", "⇧")).into()
    } else {
        format!("Ctrl+{key}").into()
    }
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
        let started_with_files = !projects.is_empty() || !media.is_empty();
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
        cx.spawn(async move |this, cx| {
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
                let _ = this.update(cx, |this, cx| this.leave_home(cx));
            }
        })
        .detach();

        // Unsaved work from last time (a crash, or closed without saving).
        cx.defer_in(window, |this: &mut Self, window, cx| this.offer_recovery(window, cx));

        cx.observe(&project, Self::show_status).detach();

        let browser = cx.new(|cx| Browser::new(project.clone(), cx));
        let preview = cx.new(|cx| Preview::new(project.clone(), focus_handle.clone(), cx));
        let inspector = cx.new(|cx| Inspector::new(project.clone(), cx));
        let timeline = cx.new(|cx| Timeline::new(project.clone(), focus_handle.clone(), cx));
        let right = cx.new(|_| {
            ResizablePanelGroup::new(Orientation::Horizontal, preview, inspector)
                .minimum_fraction(0.25)
                .initial_fraction(0.68)
        });
        let top = cx.new(|_| {
            ResizablePanelGroup::new(Orientation::Horizontal, browser, right)
                .minimum_fraction(0.2)
                .initial_fraction(0.27)
        });
        let workspace = cx.new(|_| {
            ResizablePanelGroup::new(Orientation::Vertical, top, timeline)
                .minimum_fraction(0.25)
                .initial_fraction(0.6)
        });

        Self {
            workspace,
            home_open: !started_with_files,
            generation: project.read(cx).generation(),
            project,
            focus_handle,
            menu_open: false,
            toast: None,
            toasts: 0,
            shortcuts_open: false,
            update_dismissed: false,
        }
    }

    /// Shows what the project last reported for a few seconds.
    fn show_status(&mut self, project: Entity<Project>, cx: &mut Context<Self>) {
        let generation = project.read(cx).generation();
        if generation != self.generation {
            self.generation = generation;
            self.home_open = false;
        }
        let status = project.read(cx).status.clone();
        if status == self.toast {
            return;
        }
        self.toast = status;
        self.toasts += 1;
        let shown = self.toasts;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(6)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toasts == shown && this.toast.is_some() {
                    this.toast = None;
                    // So the same message can be shown again.
                    this.project.update(cx, |project, _| project.status = None);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn leave_home(&mut self, cx: &mut Context<Self>) {
        self.home_open = false;
        cx.notify();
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
                let _ = this.update(cx, |this, cx| this.leave_home(cx));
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
        self.menu_open = false;
        self.home_open = false;
        self.after_saving_changes(window, cx, move |project, cx| project.open_file(path, cx));
    }

    fn shortcuts_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let rows = shortcuts().into_iter().map(|(keys, action)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .w(px(300.))
                .h(px(28.))
                .text_xs()
                .child(div().text_color(colors.muted_foreground).child(action))
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .bg(colors.secondary)
                        .font_weight(FontWeight::MEDIUM)
                        .child(keys),
                )
        });
        let shell = cx.entity();
        modal(
            "shortcuts-backdrop",
            680.,
            "Keyboard shortcuts",
            div().flex().flex_wrap().justify_between().gap_x_6().children(rows),
            window,
            move |_, cx| {
                shell.update(cx, |this, cx| {
                    this.shortcuts_open = false;
                    cx.notify();
                })
            },
        )
    }

    /// Files dropped on the window: a project opens, media are imported.
    fn dropped(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = paths.iter().find(|path| is_project(path)) {
            return self.open_recent(path.clone(), window, cx);
        }
        let paths = paths.to_vec();
        if !paths.is_empty() {
            self.leave_home(cx);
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

        let content = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(row("Resolution", resolutions.into_any_element()))
            .child(row("Frame rate", rates.into_any_element()))
            .child(row("Quality", qualities.into_any_element()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(colors.background)
                    .text_xs()
                    .child(icon_view(Icon::Info, 14., colors.muted_foreground))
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
                Button::new("export-go", "Choose where to save")
                    .with_icon(Icon::Upload)
                    .size(ButtonSize::Large)
                    .full_width()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.with_project(cx, |project, cx| project.export(cx))
                    })),
            );
        let project = self.project.clone();
        modal("export-backdrop", 460., "Export", content, window, move |_, cx| {
            project.update(cx, |project, cx| {
                project.export_dialog = false;
                cx.notify();
            })
        })
    }

    /// The project menu, under the logo.
    fn project_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let colors = window.theme().colors;
        let recent = crate::paths::recent_projects().into_iter().take(6).enumerate().map(|(index, path)| {
            let label = project_label(&path);
            menu_item(("recent", index), Some(Icon::Film), label, None, window)
                .on_click(cx.listener(move |this, _, window, cx| this.open_recent(path.clone(), window, cx)))
        });
        let recent: Vec<_> = recent.collect();
        let choice = ThemeChoice::ALL.iter().position(|choice| *choice == ThemeChoice::current());
        let shell = cx.entity();
        deferred(
            menu(window)
                .top(px(40.))
                .left(px(8.))
                .w(px(280.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    cx.notify();
                }))
                .child(menu_item("menu-new", Some(Icon::FilePlus2), "New project", Some(with_command("N")), window)
                    .on_click(cx.listener(|this, _, window, cx| this.new_project(window, cx))))
                .child(menu_item("menu-open", Some(Icon::FolderOpen), "Open…", Some(with_command("O")), window)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.menu_open = false;
                        this.open_dialog(window, cx)
                    })))
                .child(menu_item("menu-save", Some(Icon::Save), "Save", Some(with_command("S")), window)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.with_project(cx, |project, cx| project.save(cx))
                    })))
                .child(menu_item("menu-save-as", None, "Save as…", Some(with_command("Shift+S")), window)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.with_project(cx, |project, cx| project.save_as(cx))
                    })))
                .child(menu_line(window))
                .when(!recent.is_empty(), |this| {
                    this.child(div().px_2().py_1().text_xs().text_color(colors.muted_foreground).child("Recent"))
                        .children(recent)
                        .child(menu_line(window))
                })
                .child(menu_item("menu-home", Some(Icon::LayoutGrid), "Start screen", None, window)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.home_open = true;
                        cx.notify();
                    })))
                .child(menu_item("menu-keys", Some(Icon::Keyboard), "Keyboard shortcuts", Some("?".into()), window)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.shortcuts_open = true;
                        cx.notify();
                    })))
                .child(menu_line(window))
                .child(div().p_1().child(segmented(
                    "theme",
                    &["Dark".into(), "Light".into(), "System".into()],
                    choice,
                    window,
                    move |index, window, cx| {
                        ThemeChoice::ALL[index].set();
                        shell.update(cx, |_, cx| cx.notify());
                        window.refresh();
                    },
                )))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("OpenCut {}", crate::update::VERSION)),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        self.leave_home(cx);
        self.after_saving_changes(window, cx, |project, cx| project.new_project(cx));
    }

    /// The first thing one sees: start something, or go on with something.
    fn home(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let colors = window.theme().colors;
        let recent: Vec<_> = crate::paths::recent_projects()
            .into_iter()
            .take(8)
            .enumerate()
            .map(|(index, path)| {
                let folder = path.parent().map(|folder| folder.display().to_string()).unwrap_or_default();
                let label = project_label(&path);
                div()
                    .id(("home-recent", index))
                    .flex()
                    .items_center()
                    .gap_3()
                    .w(px(300.))
                    .p_3()
                    .rounded(px(8.))
                    .bg(colors.card)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.accent))
                    .child(icon_view(Icon::Film, 20., colors.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(label))
                            .child(div().text_xs().text_color(colors.muted_foreground).truncate().child(folder)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.open_recent(path.clone(), window, cx)))
            })
            .collect();
        let tile = |id: &'static str, icon: Icon, title: &'static str, hint: &'static str, main: bool| {
            let (background, text, soft) = if main {
                (colors.primary, colors.primary_foreground, colors.primary_foreground.opacity(0.75))
            } else {
                (colors.card, colors.foreground, colors.muted_foreground)
            };
            div()
                .id(id)
                .flex()
                .flex_col()
                .justify_between()
                .w(px(300.))
                .h(px(132.))
                .p_4()
                .rounded(px(10.))
                .bg(background)
                .text_color(text)
                .cursor_pointer()
                .hover(move |style| style.bg(if main { background.opacity(0.88) } else { colors.accent }))
                .child(icon_view(icon, 24., text))
                .child(
                    div()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_xs().text_color(soft).child(hint)),
                )
        };
        div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(72.))
            .pb_8()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(616.))
                    .child(div().text_2xl().font_weight(FontWeight::BOLD).child("What are you making today?"))
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .child(
                                tile("home-new", Icon::Plus, "New project", "Or drop your videos anywhere here", true)
                                    .on_click(cx.listener(|this, _, window, cx| this.new_project(window, cx))),
                            )
                            .child(
                                tile("home-open", Icon::FolderOpen, "Open project", "A saved .opencut file", false)
                                    .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                            ),
                    )
                    .when(!recent.is_empty(), |this| {
                        this.child(div().mt_4().text_sm().font_weight(FontWeight::MEDIUM).child("Recent"))
                            .child(div().flex().flex_wrap().gap_4().children(recent))
                    }),
            )
            .into_any_element()
    }

    fn top_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = *window.theme();
        let colors = theme.colors;
        let project = self.project.read(cx);
        let dirty = project.is_dirty();
        let saved = project.file.is_some();
        let name = project.name();
        let empty = project.duration() <= 0.0;
        let (can_undo, can_redo) = (project.can_undo(), project.can_redo());
        let exporting = project.export_progress();
        let exported = project.exported.clone();
        let update = (!self.update_dismissed).then(|| project.update.clone()).flatten();
        window.set_window_title(&format!("{name}{} — OpenCut", if dirty { " •" } else { "" }));
        let open_menu = self.menu_open.then(|| self.project_menu(window, cx));

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(46.))
            .px_2()
            .child(
                Button::new("project-menu", "OpenCut")
                    .with_icon(Icon::ChevronDown)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::icon("undo", Icon::Undo2, "Undo")
                    .keys(with_command("Z"))
                    .disabled(!can_undo)
                    .on_click(cx.listener(|this, _, _, cx| this.with_project(cx, |project, cx| project.undo(cx)))),
            )
            .child(
                Button::icon("redo", Icon::Redo2, "Redo")
                    .keys(with_command("Shift+Z"))
                    .disabled(!can_redo)
                    .on_click(cx.listener(|this, _, _, cx| this.with_project(cx, |project, cx| project.redo(cx)))),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_sm()
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(match (dirty, saved) {
                                (true, _) => "Not saved",
                                (false, true) => "Saved",
                                (false, false) => "",
                            }),
                    ),
            )
            .when_some(update, |this, update| {
                let url = update.url.clone();
                this.child(
                    Button::new("download-update", format!("Get version {}", update.version))
                        .with_icon(Icon::Download)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Secondary)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
                .child(
                    Button::icon("dismiss-update", Icon::X, "Not now").size(ButtonSize::IconSmall).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.update_dismissed = true;
                            cx.notify();
                        }),
                    ),
                )
            })
            .when_some(exported.filter(|_| exporting.is_none()), |this, path| {
                this.child(
                    Button::new("show-export", "Show file")
                        .with_icon(Icon::Folder)
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                )
            })
            .map(|this| match exporting {
                Some(done) => this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pl_3()
                        .rounded(theme.radius)
                        .bg(colors.card)
                        .text_xs()
                        .child(format!("Exporting {:.0}%", done * 100.0))
                        .child(
                            div().w(px(120.)).h(px(4.)).rounded_full().bg(colors.input).child(
                                div().h_full().rounded_full().bg(colors.primary).w(gpui::relative(done.clamp(0.0, 1.0))),
                            ),
                        )
                        .child(Button::icon("cancel-export", Icon::X, "Stop exporting").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.with_project(cx, |project, cx| project.cancel_export(cx))
                            }),
                        )),
                ),
                None => this.child(
                    Button::new("export", "Export")
                        .with_icon(Icon::Upload)
                        .disabled(empty)
                        .tooltip("Export the video")
                        .keys(with_command("E"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.with_project(cx, |project, cx| {
                                project.export_dialog = true;
                                cx.notify();
                            })
                        })),
                ),
            })
            .when_some(open_menu, |this, menu| this.child(menu))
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
        let home = self.home_open.then(|| self.home(window, cx));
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
                this.new_project(window, cx)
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
                    "?" | "/" => {
                        this.shortcuts_open = true;
                        cx.notify();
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
            .font_family(FONT)
            .bg(colors.gutter)
            .text_color(colors.foreground)
            .relative()
            .child(top_bar)
            .child(match home {
                Some(home) => home,
                None => div().flex_1().min_h_0().px_1p5().pb_1p5().child(self.workspace.clone()).into_any_element(),
            })
            .when_some(self.toast.clone(), |this, text| {
                this.child(
                    div().absolute().bottom(px(18.)).left_0().w_full().flex().justify_center().child(
                        div()
                            .max_w(px(640.))
                            .px_4()
                            .py_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.popover)
                            .text_xs()
                            .shadow_lg()
                            .child(text),
                    ),
                )
            })
            .when_some(export_dialog, |this, dialog| this.child(dialog))
            .when_some(shortcuts, |this, dialog| this.child(dialog))
    }
}
