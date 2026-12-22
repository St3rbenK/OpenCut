//! Texts, shapes and captions, one or many at once.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, Context, Entity, IntoElement, ObjectFit, RenderImage, Window, div, img, prelude::*, px};

use super::controls::{Chip, Page, action, buttons, note, range, reset, same};
use crate::assets::Icon;
use editor::caption_render::CaptionPainter;
use crate::captions::{
    CaptionId, CaptionPosition, CaptionStyle, CaptionTemplate, CaptionTrack, Edge, FontFamily, Highlight, MAX_FONT_SIZE,
    MAX_TEXT_SCALE, MIN_FONT_SIZE, MIN_TEXT_SCALE, MIN_WRAP_WIDTH, SelectMode, SelectionShape, SelectionStyle, Shape, ShapeKind,
    StyleChange, TextAlign, TextLoop, TextMotion, TextPreset, WordTiming,
};
use crate::components::{
    Button, ButtonSize, ButtonVariant, NumberField, Section, Select, SelectOption, TextInput, segmented, switch, tile,
    tile_grid,
};
use crate::project::{Project, TextTrack};

/// The selected texts or captions.
pub(super) struct Items {
    pub track: TextTrack,
    pub ids: Rc<[CaptionId]>,
    pub style: SelectionStyle,
    pub shape: Option<SelectionShape>,
    /// Only shapes without a word on them.
    pub wordless: bool,
}

impl Items {
    pub(super) fn of(project: &Project, track: TextTrack) -> Option<Self> {
        let items = project.track(track);
        Some(Self {
            track,
            ids: items.selected_captions().map(|item| item.id).collect(),
            style: items.selection_style()?,
            shape: items.selection_shape(),
            wordless: items.selected_captions().all(|item| item.shape.is_some() && item.text.trim().is_empty()),
        })
    }

    fn id(&self) -> u64 {
        self.ids.first().copied().unwrap_or(0)
    }

    /// Texts have a place of their own; captions sit at an edge.
    fn free(&self) -> bool {
        self.track == TextTrack::Texts
    }
}

/// Makes a change to these items. They are the ones selected, except when a
/// number typed for them arrives after a click selected others.
fn on_items(project: &mut Project, track: TextTrack, ids: &[CaptionId], change: impl FnOnce(&mut Project)) {
    let selected: Vec<CaptionId> = project.track(track).selected_captions().map(|item| item.id).collect();
    if selected == ids {
        return change(project);
    }
    let there: Vec<CaptionId> = ids.iter().copied().filter(|id| project.track(track).get(*id).is_some()).collect();
    if there.is_empty() {
        return;
    }
    select_only(project, track, &there);
    change(project);
    select_only(project, track, &selected);
}

fn select_only(project: &mut Project, track: TextTrack, ids: &[CaptionId]) {
    let track = project.track_mut(track);
    track.clear_selection();
    for id in ids {
        track.select(*id, SelectMode::Toggle);
    }
}

fn restyle(project: &mut Project, track: TextTrack, change: StyleChange, begins: bool, cx: &mut Context<Project>) {
    if begins {
        project.checkpoint();
    }
    project.track_mut(track).apply_style(change);
    cx.notify();
}

/// The pieces that change the style of the selected items.
#[derive(Clone, Copy)]
struct Look<'a> {
    page: Page<'a>,
    items: &'a Items,
}

impl Look<'_> {
    #[allow(clippy::too_many_arguments)]
    fn slider(
        &self,
        key: &'static str,
        label: &'static str,
        value: Option<f32>,
        range: crate::components::SliderRange,
        window: &Window,
        set: impl FnOnce(crate::components::SliderRow) -> crate::components::SliderRow,
        change: fn(f32) -> StyleChange,
    ) -> AnyElement {
        let (track, ids) = (self.items.track, self.items.ids.clone());
        self.page.slider((key, self.items.id()), label, value, range, None, window, |row| {
            set(row).on_change(self.page.live(move |project, value: f32, begins, cx| {
                on_items(project, track, &ids, |project| restyle(project, track, change(value), begins, cx))
            }))
        })
    }

    fn color(
        &self,
        key: &'static str,
        label: &'static str,
        value: Option<u32>,
        window: &Window,
        change: fn(u32) -> StyleChange,
    ) -> AnyElement {
        let track = self.items.track;
        self.page.color((key, self.items.id()), label, value, None, window, move |project, color, begins, cx| {
            if let Some(color) = color {
                restyle(project, track, change(color), begins, cx);
            }
        })
    }

    fn apply(&self, change: StyleChange) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
        let track = self.items.track;
        self.page.click(move |project, cx| restyle(project, track, change, true, cx))
    }

    /// A switch in the title of a section.
    fn switch(&self, id: &'static str, on: bool, window: &Window, change: fn(bool) -> StyleChange) -> impl IntoElement + use<> {
        let track = self.items.track;
        switch(id, on, window, self.page.toggle(move |project, on, cx| restyle(project, track, change(on), true, cx)))
    }
}

pub(super) fn words(
    page: Page,
    items: &Items,
    content: &Entity<TextInput>,
    fonts: &Rc<[SelectOption]>,
    window: &mut Window,
) -> Vec<AnyElement> {
    let look = Look { page, items };
    let (project, style, track, id) = (page.project, items.style, items.track, items.id());
    let one = items.ids.len() == 1;
    let mut sections = Vec::new();

    if one {
        let mut section = Section::new("inspector-words", if items.wordless { "Words on it" } else { "Words" })
            .child(content.clone());
        if let Some(item) = project.track(track).get(id) {
            let (start, end) = (item.start, item.end);
            let field = |edge: Edge, value: f64| {
                NumberField::new((if edge == Edge::Start { "from" } else { "to" }, id), value as f32, 0., 86_400.)
                    .decimals(2)
                    .unit(" s")
                    .width(66.)
                    .on_change(page.live(move |project, value: f32, _, cx| {
                        let (start, end) =
                            if edge == Edge::Start { (value as f64, end) } else { (start, value as f64) };
                        if start < end {
                            project.set_item_span(track, id, start, end, cx);
                        }
                    }))
            };
            let fields = div()
                .flex()
                .flex_1()
                .justify_end()
                .items_center()
                .gap_1p5()
                .text_xs()
                .child(field(Edge::Start, start))
                .child("to")
                .child(field(Edge::End, end));
            section = if page.narrow {
                section.child(page.named("Shows", window)).child(fields)
            } else {
                section.child(page.named("Shows from", window).child(fields))
            };
        }
        sections.push(section.into_any_element());
    }
    sections.extend(items.shape.map(|shape| self::shape(look, shape, window)));

    if !items.wordless {
        let family = same(style.font_family);
        let families = project.ui.fonts;
        let selected = family.and_then(|family| families.iter().position(|other| *other == family));
        let missing = family.map_or("Mixed", FontFamily::label);
        let flag = |id, icon, name, on: Option<bool>, change: fn(bool) -> StyleChange| {
            // Mixed turns on for everyone at the first click.
            let on = on == Some(true);
            Button::icon(id, icon, name)
                .size(ButtonSize::IconSmall)
                .variant(ButtonVariant::Secondary)
                .selected(on)
                .on_click(look.apply(change(!on)))
        };
        let align = same(style.align);
        let sides = [
            ("lines-left", Icon::AlignLeft, "Lines to the left", TextAlign::Left),
            ("lines-center", Icon::AlignCenter, "Lines centered", TextAlign::Center),
            ("lines-right", Icon::AlignRight, "Lines to the right", TextAlign::Right),
        ];
        let sides = sides.map(|(id, icon, name, side)| {
            Button::icon(id, icon, name)
                .size(ButtonSize::IconSmall)
                .variant(ButtonVariant::Secondary)
                .selected(align == Some(side))
                .on_click(look.apply(StyleChange::Align(side)))
        });
        sections.push(
            Section::new("inspector-font", "Font")
                .child(
                    Select::new("font", fonts.clone(), selected)
                        .placeholder(missing)
                        .icon(Icon::Type)
                        .searchable()
                        .on_pick(page.pick(move |project, index, cx| {
                            restyle(project, track, StyleChange::FontFamily(families[index]), true, cx)
                        })),
                )
                .child(look.slider(
                    "font-size",
                    "Size",
                    same(style.font_size),
                    range(MIN_FONT_SIZE, MAX_FONT_SIZE, CaptionStyle::default().font_size),
                    window,
                    |row| row,
                    StyleChange::FontSize,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1p5()
                        .child(flag("bold", Icon::Bold, "Bold", same(style.bold), StyleChange::Bold))
                        .child(flag("italic", Icon::Italic, "Italic", same(style.italic), StyleChange::Italic))
                        .child(flag(
                            "uppercase",
                            Icon::CaseUpper,
                            "Capital letters",
                            same(style.uppercase),
                            StyleChange::Uppercase,
                        ))
                        .child(div().w(px(6.)))
                        .children(sides),
                )
                .child(look.color("text-color", "Color", same(style.color), window, StyleChange::Color))
                .into_any_element(),
        );
        sections.push(
            Section::new("inspector-spacing", "Spacing")
                .closed()
                .child(look.slider(
                    "letters",
                    "Letters",
                    same(style.letter_spacing),
                    range(-0.2, 1., 0.),
                    window,
                    |row| row.scale(100.).limits(-0.2, 2.),
                    StyleChange::LetterSpacing,
                ))
                .child(look.slider(
                    "lines",
                    "Lines",
                    same(style.line_spacing),
                    range(0.5, 3., 1.),
                    window,
                    |row| row.decimals(2),
                    StyleChange::LineSpacing,
                ))
                .child(look.slider(
                    "wrap",
                    "Line width",
                    same(style.wrap_width),
                    range(MIN_WRAP_WIDTH, 1., 1.),
                    window,
                    |row| row.percent(),
                    StyleChange::WrapWidth,
                ))
                .into_any_element(),
        );
    }
    sections.push(place(look, window));

    if items.track == TextTrack::Captions {
        let all = project.captions.captions().len();
        let mut row = Vec::new();
        if items.ids.len() < all {
            row.push(
                action("all-captions", Icon::Captions, format!("Select all {all} captions"))
                    .tooltip("Then what you change here changes them all")
                    .on_click(page.click(|project, cx| {
                        project.clear_selection(cx);
                        project.captions.select_all();
                    })),
            );
        }
        if !one {
            row.push(
                action("join-captions", Icon::Link2, "Join")
                    .tooltip("Makes one caption of the ones selected")
                    .on_click(page.click(|project, cx| project.merge_selected(cx))),
            );
        }
        if !row.is_empty() {
            sections.push(div().p_3().child(buttons(row)).into_any_element());
        }
    }
    sections
}

/// The kinds of shape, and the size and colors of the ones selected.
fn shape(look: Look, shape: SelectionShape, window: &Window) -> AnyElement {
    let Look { page, items } = look;
    let (track, id) = (items.track, items.id());
    let icon = |kind| match kind {
        ShapeKind::Rectangle => Icon::RectangleHorizontal,
        ShapeKind::Rounded => Icon::Square,
        ShapeKind::Circle => Icon::Circle,
        ShapeKind::Line => Icon::Minus,
        ShapeKind::Arrow => Icon::ArrowRight,
        ShapeKind::Star => Icon::Star,
        ShapeKind::SpeechBubble => Icon::MessageSquare,
    };
    let name = |kind: ShapeKind| if kind == ShapeKind::SpeechBubble { "Bubble" } else { kind.label() };
    let line = same(shape.kind) == Some(ShapeKind::Line);
    // Each side on its own, for shapes of different sizes.
    let resize = move |project: &mut Project, wide: bool, value: f32, begins: bool, cx: &mut Context<Project>| {
        let sizes: Vec<(CaptionId, Shape)> =
            project.track(track).selected_captions().filter_map(|item| Some((item.id, item.shape?))).collect();
        let one = sizes.first().is_some_and(|(_, first)| {
            sizes.iter().all(|(_, shape)| (shape.width, shape.height) == (first.width, first.height))
        });
        let Some((_, first)) = sizes.first() else { return };
        if one {
            let (width, height) = if wide { (value, first.height) } else { (first.width, value) };
            return restyle(project, track, StyleChange::ShapeSize(width, height), begins, cx);
        }
        if begins {
            project.checkpoint();
        }
        let selected: Vec<CaptionId> = project.track(track).selected_captions().map(|item| item.id).collect();
        for (id, shape) in sizes {
            let (width, height) = if wide { (value, shape.height) } else { (shape.width, value) };
            select_only(project, track, &[id]);
            project.track_mut(track).apply_style(StyleChange::ShapeSize(width, height));
        }
        select_only(project, track, &selected);
        cx.notify();
    };
    let side = |key, name, value, wide: bool, min: f32, most: f32, rest: f32| {
        let ids = items.ids.clone();
        page.slider((key, id), name, value, range(min, most, rest), None, window, |row| {
            row.percent().limits(0.005, 4.).on_change(page.live(move |project, value: f32, begins, cx| {
                on_items(project, track, &ids, |project| resize(project, wide, value, begins, cx))
            }))
        })
    };
    let fill = same(shape.fill);
    let outlined = same(shape.stroke_width) != Some(0.0);
    Section::new("inspector-shape", "Shape")
        .child(page.chips(
            "shape-kind",
            ShapeKind::ALL.map(|kind| Chip::new(name(kind), icon(kind))).into(),
            same(shape.kind).and_then(|kind| ShapeKind::ALL.iter().position(|other| *other == kind)),
            window,
            move |project, index, cx| {
                restyle(project, track, StyleChange::ShapeKind(ShapeKind::ALL[index]), true, cx)
            },
        ))
        .child(side("shape-width", if line { "Length" } else { "Width" }, same(shape.width), true, 0.02, 2., 0.5))
        .child(if line {
            side("shape-thickness", "Thickness", same(shape.height), false, 0.005, 0.1, 0.012)
        } else {
            side("shape-height", "Height", same(shape.height), false, 0.02, 1.5, 0.3)
        })
        .child(page.color(
            ("shape-fill", id),
            "Fill",
            fill.flatten(),
            fill.map(|_| "No fill"),
            window,
            move |project, color, begins, cx| restyle(project, track, StyleChange::ShapeFill(color), begins, cx),
        ))
        .child(look.slider(
            "shape-outline",
            "Outline",
            same(shape.stroke_width),
            range(0., 0.1, 0.),
            window,
            |row| row.percent().decimals(1),
            StyleChange::ShapeStrokeWidth,
        ))
        .when(outlined, |section| {
            section.child(look.color(
                "shape-outline-color",
                "Outline color",
                same(shape.stroke_color),
                window,
                StyleChange::ShapeStrokeColor,
            ))
        })
        .into_any_element()
}

fn place(look: Look, window: &mut Window) -> AnyElement {
    let Look { page, items } = look;
    let (style, track, id) = (items.style, items.track, items.id());
    let rest = CaptionStyle::default();
    let moved = !(style.scale.is(1.0) && style.rotation.is(0.0) && style.opacity.is(1.0));
    let mut section = Section::new("inspector-place", "Place").action(
        reset("reset-place", "Upright, solid, at its own size", moved).on_click(page.click(move |project, cx| {
            project.checkpoint();
            for change in [
                StyleChange::Scale(rest.scale),
                StyleChange::Rotation(rest.rotation),
                StyleChange::Opacity(rest.opacity),
            ] {
                project.track_mut(track).apply_style(change);
            }
            cx.notify();
        })),
    );
    if items.free() {
        let anchors: Vec<(f32, f32)> =
            page.project.texts.selected_captions().filter_map(|item| item.anchor).collect();
        let common = |get: fn(&(f32, f32)) -> f32| {
            let first = anchors.first().map(get)?;
            anchors.iter().all(|anchor| get(anchor) == first).then_some(first - 0.5)
        };
        let ids = items.ids.clone();
        let put = Rc::new(page.live(move |project, (axis, value): (usize, f32), _, cx| {
            project.checkpoint();
            let items: Vec<_> =
                ids.iter().filter_map(|id| Some((*id, project.texts.get(*id)?.anchor?))).collect();
            for (id, (x, y)) in items {
                let anchor = if axis == 0 { (value + 0.5, y) } else { (x, value + 0.5) };
                project.texts.set_anchor(id, anchor);
            }
            cx.notify();
        }));
        section = section.child(page.pair(
            ("text-place", id),
            "Position",
            ["X", "Y"],
            [common(|anchor| anchor.0), common(|anchor| anchor.1)],
            (-0.5, 0.5),
            None,
            window,
            move |axis, value, cx| put((axis, value), true, cx),
        ));
    } else {
        let selected =
            same(style.position).and_then(|now| CaptionPosition::ALL.iter().position(|position| *position == now));
        section = section.child(page.named("Position", window).child(segmented(
            "caption-position",
            &CaptionPosition::ALL.map(|position| position.label().into()),
            selected,
            window,
            page.pick(move |project, index, cx| {
                restyle(project, track, StyleChange::Position(CaptionPosition::ALL[index]), true, cx)
            }),
        )));
    }
    section
        .child(look.slider(
            "text-scale",
            "Scale",
            same(style.scale),
            range(MIN_TEXT_SCALE, 3., 1.),
            window,
            |row| row.percent().limits(MIN_TEXT_SCALE, MAX_TEXT_SCALE),
            StyleChange::Scale,
        ))
        .child(look.slider(
            "text-rotation",
            "Rotation",
            same(style.rotation),
            range(-180., 180., 0.),
            window,
            |row| row.unit("°"),
            |value| StyleChange::Rotation(value.min(179.9)),
        ))
        .child(look.slider(
            "text-opacity",
            "Opacity",
            same(style.opacity),
            range(0., 1., 1.),
            window,
            |row| row.percent(),
            StyleChange::Opacity,
        ))
        .into_any_element()
}

/// Little pictures of the ready-made looks: the presets, then the
/// templates.
pub(super) type LookPictures = Rc<Vec<Arc<RenderImage>>>;

/// What the pictures show, small next to a real frame.
const PICTURE: (u32, u32) = (232, 116);

/// Draws them; reads fonts, so not on the UI thread.
pub(super) fn draw_looks() -> Vec<media::VideoFrame> {
    let painter = CaptionPainter::new();
    let presets = TextPreset::ALL.map(TextPreset::style).into_iter().zip(std::iter::repeat("Look"));
    let templates = CaptionTemplate::ALL.map(CaptionTemplate::style).into_iter().zip(std::iter::repeat("Say it"));
    presets
        .chain(templates)
        .map(|(style, text)| {
            let (width, height) = PICTURE;
            // The dark backdrop of a video, in either theme.
            let mut bgra = [0x3A, 0x31, 0x33, 0xFF].repeat((width * height) as usize);
            let mut track = CaptionTrack::default();
            let style = CaptionStyle { font_size: MAX_FONT_SIZE, scale: 1.6, ..style };
            let id = track.add_text(0.0, 2.0, text.into(), style, (0.5, 0.5));
            track.set_words(id, vec![WordTiming { start: 0.0, end: 1.2 }, WordTiming { start: 1.2, end: 2.0 }]);
            // While the first word is said.
            painter.draw_at(&mut bgra, width, height, track.active_at(1.0), 1.0);
            media::VideoFrame { width, height, bgra, time: 0.0 }
        })
        .collect()
}

/// Whether an item already looks like `ready`, which leaves size, place
/// and motion alone.
fn looks_like(style: &CaptionStyle, ready: CaptionStyle) -> bool {
    let ready = CaptionStyle {
        font_size: style.font_size,
        position: style.position,
        wrap_width: style.wrap_width,
        opacity: style.opacity,
        rotation: style.rotation,
        scale: style.scale,
        animation: style.animation,
        ..ready
    };
    *style == ready
}

pub(super) fn style(page: Page, items: &Items, pictures: Option<&LookPictures>, window: &mut Window) -> Vec<AnyElement> {
    let look = Look { page, items };
    let (style, track) = (items.style, items.track);
    let captions = track == TextTrack::Captions;
    let mut sections = Vec::new();
    let ready = |id: &'static str, first: usize, looks: Vec<(&'static str, CaptionStyle, StyleChange)>, window: &Window| {
        tile_grid(if page.narrow { 2 } else { 3 }).children(looks.into_iter().enumerate().map(
            |(index, (name, ready, change))| {
                let on = page.project.track(track).selected_captions().all(|item| looks_like(&item.style, ready));
                let picture = pictures.and_then(|pictures| pictures.get(first + index)).cloned();
                let picture = match picture {
                    Some(picture) => img(picture).size_full().rounded(px(6.)).object_fit(ObjectFit::Cover).into_any_element(),
                    None => div().into_any_element(),
                };
                tile((id, index), name, 52., picture, Vec::new(), on, window).on_click(look.apply(change))
            },
        ))
    };
    if captions {
        let looks = CaptionTemplate::ALL.map(|it| (it.label(), it.style(), StyleChange::Template(it)));
        sections.push(
            Section::new("inspector-templates", "Follows the voice")
                .child(ready("template", TextPreset::ALL.len(), looks.into(), window))
                .into_any_element(),
        );
    }
    if !items.wordless {
        let looks = TextPreset::ALL.map(|it| (it.label(), it.style(), StyleChange::Preset(it)));
        sections.push(
            Section::new("inspector-presets", "Ready-made looks")
                .child(ready("preset", 0, looks.into(), window))
                .into_any_element(),
        );
        if captions {
            sections.push(highlight(look, window));
        }
        let outlined = same(style.stroke_width) != Some(0.0);
        sections.push(
            Section::new("inspector-outline", "Outline")
                .child(look.slider(
                    "outline",
                    "Thickness",
                    same(style.stroke_width),
                    range(0., 0.3, 0.),
                    window,
                    |row| row.scale(100.),
                    StyleChange::StrokeWidth,
                ))
                .when(outlined, |section| {
                    section.child(look.color(
                        "outline-color",
                        "Color",
                        same(style.stroke_color),
                        window,
                        StyleChange::StrokeColor,
                    ))
                })
                .into_any_element(),
        );
    }

    let shaded = style.shadow != crate::captions::Shared::Same(false);
    let mut shadow = Section::new("inspector-shadow", "Shadow")
        .action(look.switch("shadow", style.shadow.is(true), window, StyleChange::Shadow));
    if !shaded {
        shadow = shadow.closed();
    } else {
        shadow = shadow
            .child(look.color("shadow-color", "Color", same(style.shadow_color), window, StyleChange::ShadowColor))
            .child(look.slider(
                "shadow-opacity",
                "Opacity",
                same(style.shadow_opacity),
                range(0., 1., 0.7),
                window,
                |row| row.percent(),
                StyleChange::ShadowOpacity,
            ))
            .child(look.slider(
                "shadow-distance",
                "Distance",
                same(style.shadow_distance),
                range(0., 1., 0.08),
                window,
                |row| row.scale(100.),
                StyleChange::ShadowDistance,
            ))
            .child(look.slider(
                "shadow-angle",
                "Direction",
                same(style.shadow_angle),
                range(-180., 180., 45.),
                window,
                |row| row.unit("°"),
                |value| StyleChange::ShadowAngle(value.min(179.9)),
            ))
            .child(look.slider(
                "shadow-blur",
                "Softness",
                same(style.shadow_blur),
                range(0., 1., 0.1),
                window,
                |row| row.scale(100.),
                StyleChange::ShadowBlur,
            ));
    }
    sections.push(shadow.into_any_element());

    // Shapes are a background of their own.
    let texts = page.project.track(track).selected_captions().any(|item| item.shape.is_none());
    if texts {
        let boxed = style.background != crate::captions::Shared::Same(false);
        let mut section = Section::new("inspector-box", "Box")
            .action(look.switch("box", style.background.is(true), window, StyleChange::Background));
        if !boxed {
            section = section.closed();
        } else {
            section = section
                .child(look.color("box-color", "Color", same(style.background_color), window, StyleChange::BackgroundColor))
                .child(look.slider(
                    "box-opacity",
                    "Opacity",
                    same(style.background_opacity),
                    range(0., 1., 0.7),
                    window,
                    |row| row.percent(),
                    StyleChange::BackgroundOpacity,
                ))
                .child(look.slider(
                    "box-rounding",
                    "Round corners",
                    same(style.background_rounding),
                    range(0., 1., 0.),
                    window,
                    |row| row.percent(),
                    StyleChange::BackgroundRounding,
                ))
                .child(look.slider(
                    "box-padding",
                    "Space inside",
                    same(style.background_padding),
                    range(0., 2., 0.),
                    window,
                    |row| row.scale(100.),
                    StyleChange::BackgroundPadding,
                ));
        }
        sections.push(section.into_any_element());
    }
    sections
}

/// What happens to the word being said.
fn highlight(look: Look, window: &mut Window) -> AnyElement {
    let Look { page, items } = look;
    let (style, track) = (items.style, items.track);
    let label = |kind| match kind {
        Highlight::None => "None",
        Highlight::Word => "Color",
        Highlight::Karaoke => "Karaoke",
        Highlight::Box => "Box",
        Highlight::Pop => "Pop",
        Highlight::Reveal => "Reveal",
        Highlight::OneWord => "One word",
    };
    let now = same(style.highlight);
    // The rest show words without coloring them.
    let colored = !matches!(now, Some(Highlight::None | Highlight::Reveal | Highlight::OneWord));
    Section::new("inspector-highlight", "Spoken word")
        .child(page.chips(
            "highlight",
            Highlight::ALL.map(|kind| Chip::new(label(kind), None)).into(),
            now.and_then(|now| Highlight::ALL.iter().position(|kind| *kind == now)),
            window,
            move |project, index, cx| {
                restyle(project, track, StyleChange::Highlight(Highlight::ALL[index]), true, cx)
            },
        ))
        .when(colored, |section| {
            section.child(look.color(
                "highlight-color",
                "Color",
                same(style.highlight_color),
                window,
                StyleChange::HighlightColor,
            ))
        })
        .into_any_element()
}

fn motion_icon(motion: TextMotion) -> Icon {
    match motion {
        TextMotion::None => Icon::X,
        TextMotion::Fade => Icon::Blend,
        TextMotion::Typewriter => Icon::Keyboard,
        TextMotion::SlideUp => Icon::ArrowUp,
        TextMotion::SlideDown => Icon::ArrowDown,
        TextMotion::SlideLeft => Icon::ArrowLeft,
        TextMotion::SlideRight => Icon::ArrowRight,
        TextMotion::Pop => Icon::Sparkles,
        TextMotion::Zoom => Icon::ZoomIn,
        TextMotion::Blur => Icon::Droplet,
        TextMotion::WordByWord => Icon::Type,
    }
}

pub(super) fn motion(page: Page, items: &Items, window: &mut Window) -> Vec<AnyElement> {
    let look = Look { page, items };
    let (style, track) = (items.style, items.track);
    // A shape without words has no letters to bring in one by one.
    let motions: Vec<TextMotion> = TextMotion::ALL
        .into_iter()
        .filter(|motion| !items.wordless || !matches!(motion, TextMotion::Typewriter | TextMotion::WordByWord))
        .collect();
    let loops: Vec<TextLoop> =
        TextLoop::ALL.into_iter().filter(|kind| !items.wordless || *kind != TextLoop::Wave).collect();
    type Ways = (&'static str, &'static str, &'static str, Option<TextMotion>, Option<f32>, fn(TextMotion) -> StyleChange, fn(f32) -> StyleChange);
    let ways: [Ways; 2] = [
        ("inspector-text-enter", "In", "enter", same(style.enter), same(style.enter_length), StyleChange::Enter, StyleChange::EnterLength),
        ("inspector-text-exit", "Out", "exit", same(style.exit), same(style.exit_length), StyleChange::Exit, StyleChange::ExitLength),
    ];
    let mut sections = Vec::new();
    for (section, title, key, now, length, change, lengthen) in ways {
        let kinds = motions.clone();
        sections.push(
            Section::new(section, title)
                .child(page.chips(
                    key,
                    motions
                        .iter()
                        .map(|motion| match motion.label() {
                            // The full name has no room.
                            "Word by word" => Chip::new("By word", motion_icon(*motion)),
                            name => Chip::new(name, motion_icon(*motion)),
                        })
                        .collect(),
                    now.and_then(|now| motions.iter().position(|motion| *motion == now)),
                    window,
                    move |project, index, cx| restyle(project, track, change(kinds[index]), true, cx),
                ))
                .when(now != Some(TextMotion::None), |this| {
                    this.child(look.slider(
                        if key == "enter" { "enter-length" } else { "exit-length" },
                        "Length",
                        length,
                        range(0.1, 3., 0.5),
                        window,
                        |row| row.decimals(1).unit(" s").limits(0.1, 5.),
                        lengthen,
                    ))
                })
                .into_any_element(),
        );
    }
    let now = same(style.repeat);
    let icon = |kind| match kind {
        TextLoop::None => Icon::X,
        TextLoop::Pulse => Icon::CircleDot,
        TextLoop::Wave => Icon::AudioWaveform,
        TextLoop::Shake => Icon::Vibrate,
    };
    let kinds = loops.clone();
    sections.push(
        Section::new("inspector-text-loop", "Loop")
            .child(page.chips(
                "repeat",
                loops.iter().map(|kind| Chip::new(kind.label(), icon(*kind))).collect(),
                now.and_then(|now| loops.iter().position(|kind| *kind == now)),
                window,
                move |project, index, cx| restyle(project, track, StyleChange::Repeat(kinds[index]), true, cx),
            ))
            .when(now != Some(TextLoop::None), |this| {
                this.child(look.slider(
                    "repeat-length",
                    "One round",
                    same(style.repeat_length),
                    range(0.1, 5., 1.),
                    window,
                    |row| row.decimals(1).unit(" s"),
                    StyleChange::RepeatLength,
                ))
            })
            .into_any_element(),
    );
    if items.ids.len() > 1 {
        sections.push(
            div().p_3().child(note("Each one comes in and goes out at its own time.", window)).into_any_element(),
        );
    }
    sections
}

const SYMBOL_FONTS: [&str; 6] = ["d050000l", "dingbat", "symbol", "emoji", "wingdings", "webdings"];

/// The fonts as a list; each one written in itself, but for the general
/// ones, whose names are not a font's, and those of symbols, which would
/// spell theirs in drawings.
pub(super) fn font_options(families: &[FontFamily]) -> Rc<[SelectOption]> {
    families
        .iter()
        .map(|family| {
            let name = family.name().to_lowercase();
            let letters = !SYMBOL_FONTS.iter().any(|part| name.contains(part));
            let own = letters && !FontFamily::GENERIC.contains(family);
            SelectOption { font: own.then(|| family.name().into()), ..family.label().into() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_number_goes_to_the_items_it_was_typed_for() {
        let mut project = Project::new();
        let mut add = |start| project.texts.add_text(start, 1.0, "Hi".into(), CaptionStyle::default(), (0.5, 0.5));
        let (first, second) = (add(0.0), add(2.0));
        select_only(&mut project, TextTrack::Texts, &[second]);
        let enlarge = |project: &mut Project| project.texts.apply_style(StyleChange::FontSize(50.0));
        on_items(&mut project, TextTrack::Texts, &[first], enlarge);
        let sizes = [first, second].map(|id| project.texts.get(id).unwrap().style.font_size);
        assert_eq!(sizes, [50.0, CaptionStyle::default().font_size]);
        assert!(project.texts.is_selected(second) && project.texts.selection_len() == 1);
        // Gone meanwhile.
        on_items(&mut project, TextTrack::Texts, &[99], |_| panic!("nothing to change"));
    }

    #[test]
    fn a_look_is_known_at_any_size() {
        let neon = TextPreset::Neon.style();
        let moved = CaptionStyle { font_size: 20.0, scale: 2.0, rotation: 30.0, ..neon };
        assert!(looks_like(&moved, neon));
        assert!(!looks_like(&CaptionStyle { color: 0x123456, ..moved }, neon));
        assert!(!looks_like(&moved, TextPreset::Clean.style()));
    }

    #[test]
    fn every_ready_made_look_has_a_picture() {
        let pictures = draw_looks();
        assert_eq!(pictures.len(), TextPreset::ALL.len() + CaptionTemplate::ALL.len());
        assert!(pictures.iter().all(|picture| picture.bgra.len() == (PICTURE.0 * PICTURE.1 * 4) as usize));
    }
}
