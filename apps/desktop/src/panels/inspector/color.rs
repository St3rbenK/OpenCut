//! Filters, colors and effects.

use gpui::{AnyElement, FontWeight, IntoElement, Window, div, prelude::*, px};

use super::Clips;
use super::controls::{Page, action, buttons, note, range, reset, shared};
use super::picture::each;
use crate::assets::Icon;
use crate::components::{Button, ButtonSize, Section, Select, SelectOption, empty_state, one_line};
use crate::look::{ColorAdjust, FilterKind};
use crate::project::BrowserTab;
use crate::theme::ActiveTheme;
use editor::effects::{Effect, EffectKind};

type Field = fn(&mut ColorAdjust) -> &mut f32;
/// Its key, name, lowest value, and where it is.
type Setting = (&'static str, &'static str, f32, Field);

const LIGHT: [Setting; 5] = [
    ("brightness", "Brightness", -1., |color| &mut color.brightness),
    ("contrast", "Contrast", -1., |color| &mut color.contrast),
    ("highlights", "Highlights", -1., |color| &mut color.highlights),
    ("shadows", "Shadows", -1., |color| &mut color.shadows),
    ("fade", "Fade", 0., |color| &mut color.fade),
];
const COLOR: [Setting; 4] = [
    ("saturation", "Saturation", -1., |color| &mut color.saturation),
    ("temperature", "Temperature", -1., |color| &mut color.temperature),
    ("tint", "Tint", -1., |color| &mut color.tint),
    ("hue", "Hue", -1., |color| &mut color.hue),
];
const EDGES: [Setting; 1] = [("vignette", "Vignette", 0., |color| &mut color.vignette)];

pub(super) fn adjust(page: Page, clips: &Clips, window: &mut Window) -> Vec<AnyElement> {
    let (project, id) = (page.project, clips.id);
    let filter = shared(&clips.pictures, |id| Some(project.look_now(id)?.filter.map(|filter| filter.kind)));
    let strength = shared(&clips.pictures, |id| project.look_now(id)?.filter.map(|filter| filter.strength));
    let mut options: Vec<SelectOption> = vec!["No filter".into()];
    options.extend(FilterKind::ALL.map(|kind| SelectOption::from(kind.label())));
    let selected = filter.map(|kind| {
        kind.map_or(0, |kind| FilterKind::ALL.iter().position(|other| *other == kind).unwrap_or(0) + 1)
    });
    let mut sections = vec![
        Section::new("inspector-filter", "Filter")
            .action(
                Button::icon("browse-filters", Icon::LayoutGrid, "See all filters")
                    .size(ButtonSize::IconXSmall)
                    .on_click(page.click(|project, cx| project.open_browser(BrowserTab::Filters, cx))),
            )
            .child(Select::new("filter", options, selected).searchable().on_pick(page.pick(
                move |project, index, cx| {
                    project.set_filter(id, index.checked_sub(1).map(|index| FilterKind::ALL[index]), cx)
                },
            )))
            .when(selected != Some(0), |section| {
                section.child(page.slider(
                    ("filter-strength", id),
                    "Strength",
                    strength,
                    range(0., 1., 1.),
                    None,
                    window,
                    |row| {
                        row.percent().on_change(page.live(move |project, value: f32, begins, cx| {
                            project.edit_looks(id, begins, cx, |look| {
                                if let Some(filter) = &mut look.filter {
                                    filter.strength = value;
                                }
                            })
                        }))
                    },
                ))
            })
            .into_any_element(),
    ];

    let groups: [(&'static str, &'static str, &'static [Setting]); 3] = [
        ("inspector-light", "Light", &LIGHT),
        ("inspector-color", "Color", &COLOR),
        ("inspector-edges", "Edges", &EDGES),
    ];
    for (key, title, settings) in groups {
        let color = |id| Some(project.look_now(id)?.color);
        let changed = clips.pictures.iter().filter_map(|id| color(*id)).any(|mut color| {
            settings.iter().any(|(.., field)| *field(&mut color) != 0.0)
        });
        let sliders = settings.iter().map(|&(key, name, min, field)| {
            let value = shared(&clips.pictures, |id| Some(*field(&mut color(id)?)));
            page.slider((key, id), name, value, range(min, 1., 0.), None, window, |row| {
                row.scale(100.).on_change(page.live(move |project, value: f32, begins, cx| {
                    project.edit_looks(id, begins, cx, |look| *field(&mut look.color) = value)
                }))
            })
        });
        sections.push(
            Section::new(key, title)
                .action(reset(settings[0].0, "Reset", changed).on_click(page.click(move |project, cx| {
                    project.edit_looks(id, true, cx, |look| {
                        settings.iter().for_each(|(.., field)| *field(&mut look.color) = 0.0)
                    })
                })))
                .children(sliders.collect::<Vec<_>>())
                .into_any_element(),
        );
    }
    sections.push(
        div()
            .p_3()
            .child(buttons([action("colors-to-all", Icon::Layers, "Apply to all clips")
                .tooltip("Gives every clip this filter and these colors")
                .on_click(page.click(move |project, cx| project.colors_to_all(id, cx)))]))
            .into_any_element(),
    );
    sections
}

pub(super) fn effects(page: Page, clips: &Clips, window: &mut Window) -> Vec<AnyElement> {
    let (project, id) = (page.project, clips.id);
    let colors = window.theme().colors;
    let effects = project.video.effects(id).to_vec();
    // A change by kind: the other selected clips may have others.
    let change = move |project: &mut crate::project::Project,
                       begins: bool,
                       cx: &mut gpui::Context<crate::project::Project>,
                       change: &dyn Fn(&mut Vec<Effect>)| {
        each(project, id, begins, cx, |video, id| {
            let mut effects = video.effects(id).to_vec();
            change(&mut effects);
            video.set_effects(id, effects);
        })
    };
    let missing: Vec<EffectKind> =
        EffectKind::ALL.into_iter().filter(|kind| effects.iter().all(|effect| effect.kind != *kind)).collect();
    let options: Vec<SelectOption> = missing.iter().map(|kind| kind.label().into()).collect();
    let picker = Select::new("add-effect", options, None)
        .placeholder("Add an effect")
        .icon(Icon::Plus)
        .searchable()
        .on_pick(page.pick(move |project, index, cx| {
            let kind = missing[index];
            change(project, true, cx, &|effects| {
                if effects.iter().all(|effect| effect.kind != kind) {
                    effects.push(Effect::new(kind));
                }
            })
        }));
    let mut parts = vec![
        div()
            .flex()
            .items_center()
            .gap_2()
            .p_3()
            .child(div().flex_1().min_w_0().child(picker))
            .child(
                Button::icon("browse-effects", Icon::LayoutGrid, "See all effects")
                    .size(ButtonSize::IconSmall)
                    .on_click(page.click(|project, cx| project.open_browser(BrowserTab::Effects, cx))),
            )
            .into_any_element(),
    ];
    if effects.is_empty() {
        parts.push(
            empty_state(Icon::Sparkles, "No effects yet", "Pick one above, or drag one onto the clip.", window)
                .into_any_element(),
        );
        return parts;
    }
    let last = effects.len() - 1;
    for (index, effect) in effects.iter().enumerate() {
        let kind = effect.kind;
        let step = move |by: isize| {
            page.click(move |project, cx| {
                change(project, true, cx, &|effects| {
                    let Some(at) = effects.iter().position(|effect| effect.kind == kind) else { return };
                    if let Some(to) = at.checked_add_signed(by).filter(|to| *to < effects.len()) {
                        effects.swap(at, to);
                    }
                })
            })
        };
        let button = |name: &'static str, icon, tip| Button::icon((name, index), icon, tip).size(ButtonSize::IconXSmall);
        parts.push(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .mx_3()
                .mb_2()
                .p_2()
                .rounded(px(8.))
                .bg(colors.secondary.opacity(0.6))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .child(div().w(px(16.)).text_color(colors.muted_foreground).child(format!("{}", index + 1)))
                        .child(one_line(kind.label()).flex_1().font_weight(FontWeight::MEDIUM))
                        .child(button("effect-up", Icon::ArrowUp, "Lay it on earlier").disabled(index == 0).on_click(step(-1)))
                        .child(
                            button("effect-down", Icon::ArrowDown, "Lay it on later")
                                .disabled(index == last)
                                .on_click(step(1)),
                        )
                        .child(button("effect-remove", Icon::Trash2, "Remove").on_click(page.click(move |project, cx| {
                            change(project, true, cx, &|effects| effects.retain(|effect| effect.kind != kind))
                        }))),
                )
                .child(page.slider(
                    ("effect-strength", id * EffectKind::ALL.len() as u64 + kind as u64),
                    "Strength",
                    shared(&clips.pictures, |id| {
                        project.video.effects(id).iter().find(|effect| effect.kind == kind).map(|effect| effect.intensity)
                    }),
                    range(0., 1., 0.5),
                    None,
                    window,
                    |row| {
                        row.percent().on_change(page.live(move |project, value: f32, begins, cx| {
                            change(project, begins, cx, &|effects| {
                                for effect in effects.iter_mut().filter(|effect| effect.kind == kind) {
                                    effect.intensity = value;
                                }
                            })
                        }))
                    },
                ))
                .into_any_element(),
        );
    }
    if last > 0 {
        parts.push(div().px_3().pb_3().child(note("Laid on the picture from top to bottom.", window)).into_any_element());
    }
    parts
}
