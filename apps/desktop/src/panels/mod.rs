mod browser;
mod inspector;
mod preview;
mod timeline;

pub(crate) use browser::Browser;
pub(crate) use inspector::Inspector;
pub(crate) use preview::Preview;
pub(crate) use timeline::Timeline;

use gpui::{App, ClickEvent, Entity, Window};

use crate::captions::{CaptionId, SelectMode};
use crate::project::Project;

/// Click handler that selects a caption: plain click selects it alone,
/// Cmd/Ctrl-click toggles it, Shift-click selects the range up to it.
pub(crate) fn select_caption_on_click(
    project: &Entity<Project>,
    id: CaptionId,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let project = project.clone();
    move |event, _, cx| {
        let modifiers = event.modifiers();
        let mode = SelectMode::from_modifiers(modifiers.shift, modifiers.secondary());
        cx.stop_propagation();
        project.update(cx, |project, cx| project.select_caption(id, mode, cx));
    }
}

/// Click handler that runs `action` on the project.
pub(crate) fn on_project(
    project: &Entity<Project>,
    action: impl Fn(&mut Project, &mut gpui::Context<Project>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let project = project.clone();
    move |_, _, cx| project.update(cx, |project, cx| action(project, cx))
}

pub(crate) fn format_duration(seconds: f64) -> String {
    crate::captions::format_timestamp(seconds)
}
