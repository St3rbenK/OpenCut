//! What the panels share besides the edit itself: which tabs are open, the
//! tool in hand, zoom and snapping. None of it is saved or undone.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BrowserTab {
    #[default]
    Media,
    Audio,
    Text,
    Shapes,
    Captions,
    Transitions,
    Effects,
    Filters,
}

/// The inspector's pages; which ones exist depends on what is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum InspectorTab {
    /// Place, size, opacity, blending, crop.
    #[default]
    Picture,
    /// Background removal, masks and what is behind the picture.
    Cutout,
    /// Filters and color.
    Color,
    Effects,
    /// Animations and keyframes.
    Motion,
    Speed,
    Sound,
    /// Words, font and look of texts and captions.
    Text,
}

/// What dragging in the preview does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PreviewTool {
    /// Moves, resizes and turns the selection.
    #[default]
    Move,
    Crop,
    Mask,
}

pub(crate) const MAX_TIMELINE_ZOOM: f32 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UiState {
    pub browser_tab: BrowserTab,
    pub inspector_tab: InspectorTab,
    /// The media item picked in the library, for replacing or renaming.
    pub selected_media: Option<MediaId>,
    /// Edges stick together while dragging on the timeline.
    pub snapping: bool,
    /// 1 shows the whole timeline.
    pub timeline_zoom: f32,
    pub tool: PreviewTool,
    /// Only the preview, over the whole screen.
    pub fullscreen: bool,
    /// The keyframe picked on the timeline: its clip, and seconds into it.
    pub keyframe: Option<(ClipId, f64)>,
    /// Someone asked to edit the selected text: the field that holds it
    /// takes the keyboard and sets this back.
    pub focus_text: bool,
    /// The voice-over controls are open, over the timeline.
    pub recorder_open: bool,
    /// The fonts to choose from; empty until they are read.
    pub fonts: &'static [crate::captions::FontFamily],
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            browser_tab: BrowserTab::default(),
            inspector_tab: InspectorTab::default(),
            selected_media: None,
            snapping: true,
            timeline_zoom: 1.0,
            tool: PreviewTool::default(),
            fullscreen: false,
            keyframe: None,
            focus_text: false,
            recorder_open: false,
            fonts: &[],
        }
    }
}

impl UiState {
    /// Keeps the person's settings, forgets what belonged to the project.
    pub(super) fn new_project(&mut self) {
        *self = Self {
            browser_tab: self.browser_tab,
            snapping: self.snapping,
            fullscreen: self.fullscreen,
            fonts: self.fonts,
            ..Self::default()
        };
    }
}

impl Project {
    pub(crate) fn open_browser(&mut self, tab: BrowserTab, cx: &mut Context<Self>) {
        self.ui.browser_tab = tab;
        cx.notify();
    }

    pub(crate) fn open_inspector(&mut self, tab: InspectorTab, cx: &mut Context<Self>) {
        self.ui.inspector_tab = tab;
        cx.notify();
    }

    pub(crate) fn select_media(&mut self, media: Option<MediaId>, cx: &mut Context<Self>) {
        self.ui.selected_media = media;
        cx.notify();
    }

    pub(crate) fn set_tool(&mut self, tool: PreviewTool, cx: &mut Context<Self>) {
        self.ui.tool = tool;
        cx.notify();
    }

    pub(crate) fn toggle_snapping(&mut self, cx: &mut Context<Self>) {
        self.ui.snapping = !self.ui.snapping;
        self.say(if self.ui.snapping { "Snapping on" } else { "Snapping off" }, cx);
    }

    pub(crate) fn toggle_fullscreen(&mut self, cx: &mut Context<Self>) {
        self.ui.fullscreen = !self.ui.fullscreen;
        cx.notify();
    }

    /// Opens or closes the voice-over controls.
    pub(crate) fn toggle_recorder(&mut self, cx: &mut Context<Self>) {
        self.ui.recorder_open = !self.ui.recorder_open;
        if self.ui.recorder_open {
            self.find_microphones(cx);
        }
        cx.notify();
    }

    /// 1 shows the whole timeline.
    pub(crate) fn set_timeline_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.ui.timeline_zoom = zoom.clamp(1.0, MAX_TIMELINE_ZOOM);
        cx.notify();
    }

    pub(crate) fn zoom_timeline(&mut self, closer: bool, cx: &mut Context<Self>) {
        let step = if closer { 1.4 } else { 1.0 / 1.4 };
        self.set_timeline_zoom(self.ui.timeline_zoom * step, cx);
    }

    /// Selects a text or caption alone and gives its text the keyboard.
    pub(crate) fn edit_text(&mut self, track: TextTrack, id: CaptionId, cx: &mut Context<Self>) {
        self.select_only_item(track, id, cx);
        self.ui.inspector_tab = InspectorTab::Text;
        self.ui.focus_text = true;
        cx.notify();
    }

    /// Marks where the exported stretch starts: I.
    pub(crate) fn set_mark_in(&mut self, cx: &mut Context<Self>) {
        self.mark_in = Some(self.playhead);
        if self.mark_out.is_some_and(|out| out <= self.playhead) {
            self.mark_out = None;
        }
        cx.notify();
    }

    /// Marks where the exported stretch ends: O.
    pub(crate) fn set_mark_out(&mut self, cx: &mut Context<Self>) {
        self.mark_out = Some(self.playhead);
        if self.mark_in.is_some_and(|from| from >= self.playhead) {
            self.mark_in = None;
        }
        cx.notify();
    }

    pub(crate) fn clear_marks(&mut self, cx: &mut Context<Self>) {
        (self.mark_in, self.mark_out) = (None, None);
        cx.notify();
    }

    /// The marked stretch, inside the timeline; `None` without marks.
    pub(crate) fn marked_range(&self) -> Option<(f64, f64)> {
        marked(self.mark_in, self.mark_out, self.duration())
    }
}

fn marked(from: Option<f64>, to: Option<f64>, duration: f64) -> Option<(f64, f64)> {
    if from.is_none() && to.is_none() {
        return None;
    }
    let (from, to) = (from.unwrap_or(0.0), to.unwrap_or(duration).min(duration));
    (from < to).then_some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_mark_reaches_the_end_of_the_timeline() {
        assert_eq!(marked(None, None, 10.0), None);
        assert_eq!(marked(Some(2.0), None, 10.0), Some((2.0, 10.0)));
        assert_eq!(marked(None, Some(4.0), 10.0), Some((0.0, 4.0)));
        // Clips deleted since: the marks reach no further than what is left.
        assert_eq!(marked(Some(2.0), Some(12.0), 10.0), Some((2.0, 10.0)));
        assert_eq!(marked(Some(11.0), Some(12.0), 10.0), None);
    }
}
