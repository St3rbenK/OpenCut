//! The right panel: the settings of whatever is selected, or of the
//! project when nothing is.

mod color;
mod controls;
mod general;
mod motion;
mod picture;
mod sound;
mod text;

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, Focusable, FontWeight, IntoElement, SharedString, Window, canvas, div,
    prelude::*, px,
};

use crate::assets::Icon;
use crate::captions::CaptionId;
use crate::components::{
    Button, ButtonSize, ButtonVariant, SelectOption, SliderDrag, TextChanged, TextInput, Tooltip, card, icon_tabs, icon_view,
    leave_field, one_line, segmented,
};
use crate::frames::to_render_image;
use crate::panels::format_duration;
use crate::project::{InspectorTab, Project, TextTrack};
use crate::theme::ActiveTheme;
use crate::video_track::{ClipId, LaneKind, TrackId};
use controls::Page;
use general::counted;
use text::Items;

/// Narrower than this, rows are stacked and tabs lose their names.
const NARROW: f32 = 300.;

/// The selected clips.
struct Clips {
    /// The one selected last, whose name is at the top.
    id: ClipId,
    all: Vec<ClipId>,
    /// Those with a picture, and those with sound.
    pictures: Vec<ClipId>,
    sounds: Vec<ClipId>,
}

impl Clips {
    fn of(project: &Project) -> Option<Self> {
        let id = project.video.selected()?;
        let all = project.with_selection(id);
        let info = |id: &ClipId| project.clip_media(*id).and_then(|media| project.video.asset(media)).map(|a| &a.info);
        let on_audio = |id: &ClipId| project.video.lane_clip(*id).is_some_and(|(lane, _)| lane.kind == LaneKind::Audio);
        let frozen = |id: &ClipId| match project.video.lane_clip(*id) {
            Some((_, clip)) => clip.frozen,
            None => project.video.placed().any(|placed| placed.clip.id == *id && placed.clip.frozen),
        };
        let pictures =
            all.iter().copied().filter(|id| !on_audio(id) && info(id).is_some_and(|info| info.video.is_some())).collect();
        let sounds =
            all.iter().copied().filter(|id| info(id).is_some_and(|info| info.has_audio) && !frozen(id)).collect();
        Some(Self { id, all, pictures, sounds })
    }

    fn tabs(&self, project: &Project) -> Vec<Tab> {
        let mut tabs = Vec::new();
        if !self.pictures.is_empty() {
            tabs.push((InspectorTab::Picture, Icon::Film, "Video"));
        }
        if !self.sounds.is_empty() {
            tabs.push((InspectorTab::Sound, Icon::AudioLines, "Audio"));
        }
        if self.all.iter().any(|id| !project.video.is_held(*id)) {
            tabs.push((InspectorTab::Speed, Icon::Gauge, "Speed"));
        }
        if !self.pictures.is_empty() {
            tabs.push((InspectorTab::Motion, Icon::Diamond, "Motion"));
            tabs.push((InspectorTab::Color, Icon::SlidersHorizontal, "Adjust"));
            tabs.push((InspectorTab::Effects, Icon::Sparkles, "Effects"));
        }
        tabs
    }
}

type Tab = (InspectorTab, Icon, &'static str);

const TEXT_TABS: [Tab; 3] = [
    (InspectorTab::Text, Icon::Type, "Text"),
    (InspectorTab::Color, Icon::Palette, "Style"),
    (InspectorTab::Motion, Icon::Diamond, "Motion"),
];

/// The three kinds of things one selection can have.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Clips,
    Items(TextTrack),
}

impl Group {
    fn count(self, project: &Project) -> usize {
        match self {
            Self::Clips => project.video.selection().len(),
            Self::Items(track) => project.track(track).selection_len(),
        }
    }
}

pub(crate) struct Inspector {
    project: Entity<Project>,
    text: Entity<TextInput>,
    /// The single item whose text the field is editing.
    editing: Option<(TextTrack, CaptionId)>,
    /// The page last open for clips, and for texts.
    clip_tab: InspectorTab,
    text_tab: InspectorTab,
    /// The page someone last asked for, to notice the next time.
    asked: InspectorTab,
    /// Which part of a mixed selection shows.
    group: Group,
    /// As last drawn.
    width: f32,
    speed_drag: SliderDrag,
    stretches: sound::Stretches,
    fonts: Rc<[SelectOption]>,
    pictures: Option<text::LookPictures>,
    drawing: bool,
}

impl Inspector {
    pub(crate) fn new(project: Entity<Project>, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| TextInput::new("Type the text…", cx).lines(3));
        cx.subscribe(&text, |this, _, TextChanged(content), cx| {
            if let Some((track, id)) = this.editing {
                this.project.update(cx, |project, cx| {
                    project.set_item_text(track, id, content.to_string(), cx);
                });
            }
        })
        .detach();
        cx.observe(&project, |this, _, cx| this.follow(cx)).detach();
        Self {
            project,
            text,
            editing: None,
            clip_tab: InspectorTab::Picture,
            text_tab: InspectorTab::Text,
            asked: InspectorTab::default(),
            group: Group::Clips,
            width: 360.,
            speed_drag: SliderDrag::default(),
            stretches: Rc::default(),
            fonts: Rc::from([]),
            pictures: None,
            drawing: false,
        }
    }

    /// Takes in what changed in the project.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let project = self.project.read(cx);
        if self.fonts.len() != project.ui.fonts.len() {
            self.fonts = text::font_options(project.ui.fonts);
        }
        let groups = groups(project);
        if !groups.contains(&self.group) {
            self.group = groups.first().copied().unwrap_or(Group::Clips);
        }
        if project.ui.inspector_tab != self.asked {
            self.asked = project.ui.inspector_tab;
            match self.group {
                Group::Clips if !groups.is_empty() => self.clip_tab = self.asked,
                Group::Items(_) => self.text_tab = self.asked,
                _ => {}
            }
        }
        // The one selected caption or text, if exactly one is.
        let single = match self.group {
            Group::Items(which) if project.track(which).selection_len() == 1 => {
                project.track(which).selected_captions().next().map(|item| ((which, item.id), item.text.clone()))
            }
            _ => None,
        };
        let editing = single.as_ref().map(|(item, _)| *item);
        let content = single.map(|(_, text)| text).unwrap_or_default();
        // A new item, or its text changed from elsewhere (undo).
        if editing != self.editing || self.text.read(cx).content() != content.as_str() {
            self.editing = editing;
            self.text.update(cx, |input, cx| input.set_content(content, cx));
        }
        if matches!(self.group, Group::Items(_)) && !self.drawing {
            self.draw_looks(cx);
        }
    }

    /// Makes the pictures of the ready-made looks, once.
    fn draw_looks(&mut self, cx: &mut Context<Self>) {
        self.drawing = true;
        let drawing = cx.background_spawn(async { text::draw_looks() });
        cx.spawn(async move |this, cx| {
            let pictures = drawing.await;
            let _ = this.update(cx, |this, cx| {
                this.pictures = Some(Rc::new(pictures.into_iter().map(to_render_image).collect()));
                cx.notify();
            });
        })
        .detach();
    }

    /// The tab open now, among those there are.
    fn open_tab(&self, tabs: &[Tab], wanted: InspectorTab) -> usize {
        let wanted = if wanted == InspectorTab::Cutout { InspectorTab::Picture } else { wanted };
        tabs.iter().position(|(tab, ..)| *tab == wanted).unwrap_or(0)
    }

    fn tabs(&self, tabs: &[Tab], selected: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if tabs.len() < 2 {
            return None;
        }
        let this = cx.entity();
        let kinds: Vec<InspectorTab> = tabs.iter().map(|(tab, ..)| *tab).collect();
        let pick = Rc::new(move |index: usize, _: &mut Window, cx: &mut App| {
            let tab = kinds[index];
            this.update(cx, |this, cx| {
                match this.group {
                    Group::Clips => this.clip_tab = tab,
                    Group::Items(_) => this.text_tab = tab,
                }
                this.asked = tab;
                this.project.update(cx, |project, cx| project.open_inspector(tab, cx));
                cx.notify();
            })
        });
        if tabs.len() <= TEXT_TABS.len() {
            let names: Vec<(Icon, SharedString)> = tabs.iter().map(|(_, icon, name)| (*icon, (*name).into())).collect();
            let row = icon_tabs("inspector-tabs", &names, selected, window, move |index, window, cx| pick(index, window, cx));
            return Some(row.into_any_element());
        }
        // Many tabs share the width instead of scrolling out of sight.
        let named = self.width >= 330.;
        let colors = window.theme().colors;
        let row = tabs.iter().enumerate().map(|(index, (_, icon, name))| {
            let (pick, name, on) = (pick.clone(), *name, index == selected);
            div()
                .id(("inspector-tab", index))
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_center()
                .gap_1()
                .h(px(if named { 46. } else { 34. }))
                .rounded(px(6.))
                .text_size(px(11.))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(if on { colors.foreground } else { colors.muted_foreground })
                .when(on, |this| this.bg(colors.accent.opacity(0.7)).font_weight(FontWeight::MEDIUM))
                .when(!on, |this| this.hover(|style| style.bg(colors.muted.opacity(0.6))))
                .child(icon_view(*icon, 17., if on { colors.primary } else { colors.muted_foreground }))
                .when(named, |this| this.child(name))
                .when(!named, |this| this.tooltip(move |_, cx| Tooltip::view(name.into(), None, cx)))
                .on_click(move |_, window, cx| pick(index, window, cx))
        });
        Some(div().flex().flex_none().gap_0p5().px_1p5().py_1p5().children(row).into_any_element())
    }

    fn narrow(&self) -> bool {
        self.width < NARROW
    }

    /// What is selected: an icon, its name, and a line about it.
    fn header(icon: Icon, title: impl Into<SharedString>, detail: impl Into<SharedString>, window: &Window) -> AnyElement {
        let colors = window.theme().colors;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(46.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded(px(6.))
                    .bg(colors.secondary)
                    .child(icon_view(icon, 15., colors.muted_foreground)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(title).text_xs().font_weight(FontWeight::SEMIBOLD))
                    .child(one_line(detail).text_size(px(11.)).text_color(colors.muted_foreground)),
            )
            .into_any_element()
    }

    /// Clips, texts or captions, when more than one kind is selected.
    fn group_picker(&self, groups: &[Group], window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if groups.len() < 2 {
            return None;
        }
        let project = self.project.read(cx);
        let names: Vec<SharedString> = groups
            .iter()
            .map(|group| {
                let count = group.count(project);
                counted(count, match group {
                    Group::Clips => "clip",
                    Group::Items(TextTrack::Texts) => "text",
                    Group::Items(TextTrack::Captions) => "caption",
                })
                .into()
            })
            .collect();
        let selected = groups.iter().position(|group| *group == self.group);
        let (this, groups) = (cx.entity(), groups.to_vec());
        let picker = segmented("inspector-group", &names, selected, window, move |index, _, cx| {
            this.update(cx, |this, cx| {
                this.group = groups[index];
                this.follow(cx);
            })
        });
        Some(div().flex_none().px_3().pt_2().child(picker).into_any_element())
    }
}

fn groups(project: &Project) -> Vec<Group> {
    let all = [Group::Clips, Group::Items(TextTrack::Texts), Group::Items(TextTrack::Captions)];
    all.into_iter().filter(|group| group.count(project) > 0).collect()
}

/// The name of a clip and a line about it.
fn describe(project: &Project, clips: &Clips) -> (Icon, String, String) {
    if clips.all.len() > 1 {
        let detail = "Changes go to all of them".to_string();
        return (Icon::SquareStack, format!("{} selected", counted(clips.all.len(), "clip")), detail);
    }
    let id = clips.id;
    let asset = project.clip_media(id).and_then(|media| project.video.asset(media));
    let still = asset.is_some_and(|asset| asset.info.still);
    let (icon, kind) = match project.video.lane_clip(id) {
        Some((lane, _)) if lane.kind == LaneKind::Audio => (Icon::Music, "Audio"),
        Some(_) => (Icon::Layers, "Overlay"),
        None if still => (Icon::Image, "Photo"),
        None if project.video.is_held(id) => (Icon::Snowflake, "Freeze frame"),
        None => (Icon::Film, "Video"),
    };
    let name = asset.map_or("Clip".to_string(), |asset| asset.name.clone());
    let span = project.video.clip_span(id).map_or(String::new(), |(start, end)| {
        format!(", {:.1} s from {}", end - start, format_duration(start))
    });
    (icon, name, format!("{kind}{span}"))
}

/// Says that a locked track's clips can't be changed, and offers to unlock.
fn locked_note(page: Page, track: TrackId, window: &Window) -> AnyElement {
    let colors = window.theme().colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .mx_3()
        .mb_2()
        .px_2()
        .py_1p5()
        .rounded(px(8.))
        .bg(colors.secondary)
        .text_xs()
        .child(icon_view(Icon::Lock, 13., colors.muted_foreground))
        .child(div().flex_1().min_w_0().child("This track is locked"))
        .child(
            Button::new("unlock-track", "Unlock")
                .size(ButtonSize::XSmall)
                .variant(ButtonVariant::Outline)
                .on_click(page.click(move |project, cx| project.set_track_locked(track, false, cx))),
        )
        .into_any_element()
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = self.project.clone();
        let groups = groups(entity.read(cx));
        let transition = {
            let project = entity.read(cx);
            let clip = project.selected_transition;
            clip.and_then(|clip| Some((clip, project.video.transition_after(clip)?)))
        };
        let narrow = self.narrow();
        let mut locked = None;
        // Whether the field for the text is there to have the keyboard.
        let mut typing = false;
        let mut top: Vec<AnyElement> = Vec::new();
        let page_key;
        let sections;

        if let Some((clip, now)) = transition {
            let page = Page { entity: &entity, project: entity.read(cx), narrow };
            top.push(Self::header(Icon::ArrowLeftRight, "Transition", "Between two clips", window));
            page_key = 20;
            if page.project.video.main_track().locked {
                locked = Some(TrackId::Main);
            }
            sections = general::transition(page, clip, now, window);
        } else if groups.is_empty() {
            let page = Page { entity: &entity, project: entity.read(cx), narrow };
            let name = page.project.name();
            top.push(Self::header(Icon::Settings, "Project settings", name, window));
            page_key = 21;
            sections = general::project(page, window);
        } else {
            // The selection may have changed since `follow`, which only
            // hears of it after this frame.
            let group = if groups.contains(&self.group) { self.group } else { groups[0] };
            let picker = self.group_picker(&groups, window, cx);
            match group {
                Group::Clips => {
                    let Some(clips) = Clips::of(entity.read(cx)) else {
                        return card(window);
                    };
                    let (icon, name, detail) = describe(entity.read(cx), &clips);
                    let tabs = clips.tabs(entity.read(cx));
                    let selected = self.open_tab(&tabs, self.clip_tab);
                    top.push(Self::header(icon, name, detail, window));
                    top.extend(picker);
                    top.extend(self.tabs(&tabs, selected, window, cx));
                    let page = Page { entity: &entity, project: entity.read(cx), narrow };
                    let video = &page.project.video;
                    locked = video.track_of(clips.id).filter(|_| clips.all.iter().all(|id| video.is_locked(*id)));
                    page_key = selected;
                    sections = match tabs.get(selected).map(|(tab, ..)| *tab) {
                        Some(InspectorTab::Sound) => sound::sections(page, &clips, window),
                        Some(InspectorTab::Speed) => {
                            sound::speed(page, &clips, &self.speed_drag, &self.stretches, window)
                        }
                        Some(InspectorTab::Motion) => motion::sections(page, &clips, window),
                        Some(InspectorTab::Color) => color::adjust(page, &clips, window),
                        Some(InspectorTab::Effects) => color::effects(page, &clips, window),
                        Some(_) => picture::sections(page, &clips, window),
                        None => Vec::new(),
                    };
                }
                Group::Items(track) => {
                    let Some(items) = Items::of(entity.read(cx), track) else {
                        return card(window);
                    };
                    let (count, shape) = (items.ids.len(), items.wordless);
                    let (icon, noun) = match track {
                        TextTrack::Captions => (Icon::Captions, "Caption"),
                        TextTrack::Texts if shape => (Icon::Shapes, "Shape"),
                        TextTrack::Texts => (Icon::Type, "Text"),
                    };
                    let title = if count == 1 {
                        noun.to_string()
                    } else {
                        format!("{} selected", counted(count, &noun.to_lowercase()))
                    };
                    let project = entity.read(cx);
                    let detail = match project.track(track).get(items.ids[0]).filter(|_| count == 1) {
                        Some(item) => format!("{:.1} s from {}", item.end - item.start, format_duration(item.start)),
                        None => "Changes go to all of them".into(),
                    };
                    let selected = self.open_tab(&TEXT_TABS, self.text_tab);
                    top.push(Self::header(icon, title, detail, window));
                    top.extend(picker);
                    top.extend(self.tabs(&TEXT_TABS, selected, window, cx));
                    let page = Page { entity: &entity, project: entity.read(cx), narrow };
                    page_key = 10 + selected;
                    sections = match TEXT_TABS[selected].0 {
                        InspectorTab::Color => text::style(page, &items, self.pictures.as_ref(), window),
                        InspectorTab::Motion => text::motion(page, &items, window),
                        _ => {
                            typing = count == 1;
                            text::words(page, &items, &self.text, &self.fonts, window)
                        }
                    };
                }
            }
        }

        let field = self.text.focus_handle(cx);
        if entity.read(cx).ui.focus_text && typing && self.editing.is_some() {
            let (project, text) = (entity.clone(), self.text.clone());
            window.defer(cx, move |window, cx| {
                project.update(cx, |project, _| project.ui.focus_text = false);
                window.focus(&text.focus_handle(cx));
                text.update(cx, |text, cx| text.select_everything(cx));
            });
        } else if !typing && field.is_focused(window) {
            // The field went away: shortcuts work again.
            window.defer(cx, leave_field);
        }

        let page = Page { entity: &entity, project: entity.read(cx), narrow };
        let note = locked.map(|track| locked_note(page, track, window));
        let colors = window.theme().colors;
        let this = cx.entity();
        let drawn = self.width;
        card(window)
            .relative()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width = f32::from(bounds.size.width);
                        if width != drawn {
                            window.defer(cx, move |_, cx| {
                                this.update(cx, |this, cx| {
                                    this.width = width;
                                    cx.notify();
                                })
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(top)
            .children(note)
            .child(div().flex_none().h(px(1.)).bg(colors.border))
            .child(
                div()
                    // One for each page, so each keeps its place.
                    .id(("inspector-page", page_key))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .w_full()
                            .children(sections)
                            .when(locked.is_some(), |this| {
                                // Veils the controls and keeps clicks from them.
                                this.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(colors.card.opacity(0.55))
                                        .cursor_not_allowed()
                                        .block_mouse_except_scroll(),
                                )
                            }),
                    ),
            )
    }
}
