//! The tabs of things to click or drag onto the edit: texts, shapes,
//! effects, filters and transitions.

use gpui::{AnyElement, ClickEvent, Context, Div, ObjectFit, Stateful, Window, div, img, prelude::*, px};

use super::{Browser, GAP, PADDING, heading, hint, scrolling};
use crate::assets::Icon;
use crate::captions::{ShapeKind, TextPreset};
use crate::components::{Button, ButtonSize, ButtonVariant, icon_view, one_line, tile, tile_grid};
use crate::drag::{DragItem, Dragged, drag_preview};
use crate::look::FilterKind;
use crate::project::{InspectorTab, TextPreset as QuickText};
use crate::theme::ActiveTheme;
use crate::video_track::TransitionKind;
use editor::effects::EffectKind;

/// The narrowest card.
const CARD: f32 = 104.;
/// Of the picture in a card, inside its border.
pub(super) const CORNER: gpui::Pixels = px(6.);

/// A title over cards that go on the timeline, and how they get there.
fn titled(title: &'static str, window: &Window) -> Div {
    div().flex().flex_col().gap_0p5().child(heading(title)).child(hint("Click to add at the playhead, or drag one", window))
}

impl Browser {
    /// A card with its picture, moving under the mouse when it has something
    /// to show. It can be dragged; add what a click does.
    pub(super) fn sample_card(
        &self,
        what: Dragged,
        height: f32,
        selected: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = window.theme().colors;
        let label = DragItem::new(what).label;
        let still = self.samples.picture(what);
        // Under two names: the frame reached in one is not in the other.
        let picture = match (self.samples.moving(what), still.clone()) {
            (Some(moving), _) => {
                img(moving).id("moving").size_full().rounded(CORNER).object_fit(ObjectFit::Cover).into_any_element()
            }
            (None, Some(still)) => img(still).size_full().rounded(CORNER).object_fit(ObjectFit::Cover).into_any_element(),
            (None, None) => icon_view(DragItem::new(what).icon, 18., colors.muted_foreground).into_any_element(),
        };
        let mark = selected.then(|| {
            div()
                .absolute()
                .top(px(4.))
                .right(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .rounded_full()
                .bg(colors.primary)
                .child(icon_view(Icon::Check, 10., colors.primary_foreground))
                .into_any_element()
        });
        let item = DragItem { label: label.clone(), picture: still, ..DragItem::new(what) };
        tile(label.clone(), label, height, picture, mark.into_iter().collect(), selected, window)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.hover_sample(what, *hovered, cx)))
            .on_drag(item, drag_preview)
    }

    pub(super) fn card_size(&self) -> (u16, f32) {
        let (columns, width) = self.columns(CARD);
        (columns, width * 9. / 16.)
    }

    /// The first card of filters and transitions: takes it off.
    fn none_card(&self, height: f32, selected: bool, window: &Window) -> Stateful<Div> {
        let colors = window.theme().colors;
        let icon = div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .child(icon_view(Icon::X, 18., colors.muted_foreground));
        tile("none", "None", height, icon, Vec::new(), selected, window)
    }

    /// What the cards of a tab act on, over them.
    fn target_line(&self, window: &Window, cx: &Context<Self>) -> Div {
        let colors = window.theme().colors;
        let project = self.project.read(cx);
        let clip = project.picture_target();
        let name = clip
            .and_then(|clip| project.clip_media(clip))
            .and_then(|media| project.video.asset(media))
            .map(|asset| asset.name.clone());
        let more = project.video.selection().len().saturating_sub(1);
        let text = match name {
            Some(name) if more > 0 && clip == project.video.selected() => format!("On {name} and {more} more"),
            Some(name) => format!("On {name}"),
            None => "Select a clip, or drag a card onto one".into(),
        };
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(icon_view(if clip.is_some() { Icon::Film } else { Icon::MousePointer2 }, 13., colors.muted_foreground))
            .child(one_line(text).flex_1())
    }

    /// `use_card`, for what is added anew each time: a double click adds one.
    fn add_card(&mut self, what: Dragged, event: &ClickEvent, cx: &mut Context<Self>) {
        if event.click_count() < 2 {
            self.use_card(what, cx);
        }
    }

    fn use_card(&mut self, what: Dragged, cx: &mut Context<Self>) {
        self.project.update(cx, |project, cx| project.use_item(what, cx));
    }

    pub(super) fn texts_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.need_drawn(cx);
        let (columns, height) = self.card_size();
        let quick = [
            (QuickText::Title, Icon::Heading, "Heading"),
            (QuickText::Plain, Icon::Type, "Text"),
            (QuickText::Label, Icon::ALargeSmall, "Label"),
        ];
        let quick = quick.map(|(preset, icon, label)| {
            let button = Button::new(label, label);
            div().flex_1().min_w_0().child(
                if self.width < 300. { button } else { button.with_icon(icon) }
                    .variant(ButtonVariant::Secondary)
                    .full_width()
                    .tooltip(format!("Add a plain {} at the playhead", label.to_lowercase()))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if event.click_count() > 1 {
                            return;
                        }
                        this.project.update(cx, |project, cx| {
                            project.add_text(preset, cx);
                            project.open_inspector(InspectorTab::Text, cx);
                        })
                    })),
            )
        });
        let cards = TextPreset::ALL.map(|preset| {
            let what = Dragged::Text(preset);
            self.sample_card(what, height, false, window, cx)
                .on_click(cx.listener(move |this, event, _, cx| this.add_card(what, event, cx)))
        });
        scrolling("texts")
            .child(div().flex().flex_none().gap_1p5().children(quick))
            .child(titled("Styles", window))
            .child(tile_grid(columns).gap(px(GAP)).children(cards))
            .into_any_element()
    }

    pub(super) fn shapes_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.need_drawn(cx);
        let (columns, height) = self.card_size();
        let cards = ShapeKind::ALL.map(|kind| {
            let what = Dragged::Shape(kind);
            self.sample_card(what, height, false, window, cx)
                .on_click(cx.listener(move |this, event, _, cx| this.add_card(what, event, cx)))
        });
        scrolling("shapes")
            .child(titled("Shapes", window))
            .child(tile_grid(columns).gap(px(GAP)).children(cards))
            .child(hint("Words typed for a shape are written inside it.", window))
            .into_any_element()
    }

    pub(super) fn effects_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.need_looks(cx);
        let (columns, height) = self.card_size();
        let project = self.project.read(cx);
        let target = project.picture_target();
        let on: Vec<EffectKind> = target
            .map(|clip| project.video.effects(clip).iter().map(|effect| effect.kind).collect())
            .unwrap_or_default();
        let cards = EffectKind::ALL.map(|kind| {
            let what = Dragged::Effect(kind);
            let has = on.contains(&kind);
            self.sample_card(what, height, has, window, cx).on_click(cx.listener(move |this, _, _, cx| {
                let Some(clip) = target.filter(|_| has) else {
                    return this.use_card(what, cx);
                };
                this.project.update(cx, |project, cx| {
                    let mut effects = project.video.effects(clip).to_vec();
                    effects.retain(|effect| effect.kind != kind);
                    project.set_effects(clip, effects, true, cx);
                })
            }))
        });
        scrolling("effects")
            .child(self.target_line(window, cx))
            .child(tile_grid(columns).gap(px(GAP)).children(cards))
            .into_any_element()
    }

    pub(super) fn filters_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.need_looks(cx);
        let (columns, height) = self.card_size();
        let project = self.project.read(cx);
        let target = project.picture_target();
        let on = target.and_then(|clip| project.look_now(clip)).and_then(|look| look.filter).map(|filter| filter.kind);
        let none = self.none_card(height, target.is_some() && on.is_none(), window).on_click(cx.listener(
            move |this, _, _, cx| {
                if let Some(clip) = target.filter(|_| on.is_some()) {
                    this.project.update(cx, |project, cx| project.set_filter(clip, None, cx));
                }
            },
        ));
        let cards = FilterKind::ALL.map(|kind| {
            let what = Dragged::Filter(kind);
            self.sample_card(what, height, on == Some(kind), window, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.use_card(what, cx)))
        });
        scrolling("filters")
            .child(self.target_line(window, cx))
            .child(tile_grid(columns).gap(px(GAP)).child(none).children(cards))
            .into_any_element()
    }

    pub(super) fn transitions_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.need_transitions(cx);
        let colors = window.theme().colors;
        let (columns, height) = self.card_size();
        let project = self.project.read(cx);
        // The one selected on the timeline, or where a click would put it.
        let cut = project.selected_transition.or_else(|| project.nearest_cut(project.playhead).map(|(clip, _)| clip));
        let current = cut.and_then(|clip| project.video.transition_after(clip));
        let at = cut.and_then(|clip| project.video.clip_span(clip)).map(|(_, end)| end);
        let clips: Vec<_> = project.video.placed().map(|placed| placed.clip.id).collect();
        let used = clips.iter().any(|clip| project.video.transition_after(*clip).is_some());
        let all_cuts = clips.len() > 2 && (current.is_some() || used);
        let place = match at {
            Some(at) => format!("At the cut at {}", crate::panels::format_duration(at)),
            None => "Put two clips on the main track first".into(),
        };
        let none = self.none_card(height, cut.is_some() && current.is_none(), window).on_click(cx.listener(
            move |this, _, _, cx| {
                if let Some(clip) = cut.filter(|_| current.is_some()) {
                    this.project.update(cx, |project, cx| {
                        project.select_transition(clip, cx);
                        project.set_transition(None, cx);
                        project.selected_transition = None;
                    });
                }
            },
        ));
        let cards = TransitionKind::ALL.map(|kind| {
            let what = Dragged::Transition(kind);
            let on = current.is_some_and(|current| current.kind == kind);
            self.sample_card(what, height, on, window, cx).on_click(
                cx.listener(move |this, _, _, cx| {
                    let at = at.unwrap_or(this.project.read(cx).playhead);
                    this.project.update(cx, |project, cx| project.drop_transition(kind, at, cx));
                }),
            )
        });
        scrolling("transitions")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .min_h(px(22.))
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(icon_view(Icon::SquareSplitHorizontal, 13., colors.muted_foreground))
                    .child(one_line(place).flex_1())
                    .when(all_cuts, |this| {
                        this.child(
                            Button::new("all-cuts", if current.is_some() { "Use on all cuts" } else { "Clear all cuts" })
                                .size(ButtonSize::XSmall)
                                .variant(ButtonVariant::Secondary)
                                .tooltip("Make every cut like this one")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.project.update(cx, |project, cx| project.transition_to_all(current, cx))
                                })),
                        )
                    }),
            )
            .child(tile_grid(columns).gap(px(GAP)).child(none).children(cards))
            .pb(px(PADDING))
            .into_any_element()
    }
}
