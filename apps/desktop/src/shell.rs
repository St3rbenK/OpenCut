use gpui::{App, Context, Entity, FocusHandle, KeyBinding, Window, actions, div, prelude::*};

use crate::panels::{Browser, Inspector, Preview, Timeline};
use crate::project::Project;
use crate::theme::ActiveTheme;

actions!(
    opencut,
    [
        SelectAllCaptions,
        ClearSelection,
        DeleteSelected,
        TogglePlayback,
        SplitClip,
        StepBack,
        StepForward,
    ]
);

const KEY_CONTEXT: &str = "Shell";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-a", SelectAllCaptions, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", ClearSelection, Some(KEY_CONTEXT)),
        KeyBinding::new("backspace", DeleteSelected, Some(KEY_CONTEXT)),
        KeyBinding::new("delete", DeleteSelected, Some(KEY_CONTEXT)),
        KeyBinding::new("space", TogglePlayback, Some(KEY_CONTEXT)),
        KeyBinding::new("s", SplitClip, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-b", SplitClip, Some(KEY_CONTEXT)),
        KeyBinding::new("left", StepBack, Some(KEY_CONTEXT)),
        KeyBinding::new("right", StepForward, Some(KEY_CONTEXT)),
    ]);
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
            focus_handle,
            browser: cx.new(|cx| Browser::new(project.clone(), cx)),
            preview: cx.new(|cx| Preview::new(project.clone(), cx)),
            inspector: cx.new(|cx| Inspector::new(project.clone(), cx)),
            timeline: cx.new(|cx| Timeline::new(project.clone(), cx)),
            project,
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
            .on_action(cx.listener(|this, _: &SelectAllCaptions, _, cx| {
                this.with_project(cx, |project, cx| {
                    project.captions.select_all();
                    project.video.select(None);
                    cx.notify();
                })
            }))
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| {
                this.with_project(cx, |project, cx| {
                    project.captions.clear_selection();
                    project.video.select(None);
                    cx.notify();
                })
            }))
            .on_action(cx.listener(|this, _: &DeleteSelected, _, cx| {
                this.with_project(cx, |project, cx| project.delete_selected(cx))
            }))
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                this.with_project(cx, |project, cx| project.toggle_play(cx))
            }))
            .on_action(cx.listener(|this, _: &SplitClip, _, cx| {
                this.with_project(cx, |project, cx| project.split_at_playhead(cx))
            }))
            .on_action(cx.listener(|this, _: &StepBack, _, cx| {
                this.with_project(cx, |project, cx| project.seek(project.playhead - 1.0, cx))
            }))
            .on_action(cx.listener(|this, _: &StepForward, _, cx| {
                this.with_project(cx, |project, cx| project.seek(project.playhead + 1.0, cx))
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
