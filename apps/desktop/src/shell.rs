use gpui::{
    App, Context, Entity, FocusHandle, KeyBinding, KeyDownEvent, Window, actions, div, prelude::*,
};

use crate::panels::{Browser, Inspector, Preview, Timeline};
use crate::project::Project;
use crate::theme::ActiveTheme;

actions!(opencut, [SelectAll, SplitClip, Undo, Redo]);

const KEY_CONTEXT: &str = "Shell";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-a", SelectAll, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-b", SplitClip, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-z", Undo, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-z", Redo, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-y", Redo, Some(KEY_CONTEXT)),
    ]);
    crate::components::bind_text_input_keys(cx);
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
}

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let project = cx.new(|cx| {
            let mut project = Project::new();
            // Files passed on the command line open straight away.
            let paths: Vec<std::path::PathBuf> =
                std::env::args_os().skip(1).map(Into::into).collect();
            if !paths.is_empty() {
                project.import(paths, cx);
            }
            project
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        Self {
            browser: cx.new(|cx| Browser::new(project.clone(), cx)),
            preview: cx.new(|cx| Preview::new(project.clone(), focus_handle.clone(), cx)),
            inspector: cx.new(|cx| Inspector::new(project.clone(), cx)),
            timeline: cx.new(|cx| Timeline::new(project.clone(), focus_handle.clone(), cx)),
            project,
            focus_handle,
        }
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

        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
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
    }
}
