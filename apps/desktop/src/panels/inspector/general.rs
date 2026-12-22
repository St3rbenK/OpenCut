//! What shows when no clip or text is selected: a transition, or the
//! project itself.

use gpui::{AnyElement, IntoElement, SharedString, Window, div, prelude::*};

use super::controls::{Chip, Page, action, buttons, note, range};
use super::picture::background;
use crate::assets::Icon;
use crate::components::{Section, level_meter};
use crate::panels::format_duration;
use crate::project::Project;
use crate::theme::ActiveTheme;
use crate::video_track::{Aspect, ClipId, DEFAULT_TRANSITION, MAX_TRANSITION, MAX_VOLUME, Transition, TransitionKind};

fn name(kind: TransitionKind) -> (&'static str, Icon) {
    match kind {
        TransitionKind::Dissolve => ("Dissolve", Icon::Blend),
        TransitionKind::FadeBlack => ("Fade black", Icon::Moon),
        TransitionKind::FadeWhite => ("Flash white", Icon::Sun),
        TransitionKind::WipeLeft => (kind.label(), Icon::ArrowRightToLine),
        TransitionKind::WipeRight => (kind.label(), Icon::ArrowLeftToLine),
        TransitionKind::SlideLeft => (kind.label(), Icon::ArrowLeft),
        TransitionKind::SlideRight => (kind.label(), Icon::ArrowRight),
        TransitionKind::SlideUp => (kind.label(), Icon::ArrowUp),
        TransitionKind::SlideDown => (kind.label(), Icon::ArrowDown),
        TransitionKind::Zoom => ("Zoom", Icon::ZoomIn),
        TransitionKind::Circle => ("Circle", Icon::Circle),
    }
}

/// How many cuts there are between clips of the main track.
fn cuts(project: &Project) -> usize {
    project.video.placed().count().saturating_sub(1)
}

pub(super) fn transition(page: Page, clip: ClipId, now: Transition, window: &mut Window) -> Vec<AnyElement> {
    let chips = TransitionKind::ALL.map(|kind| {
        let (name, icon) = name(kind);
        Chip::new(name, icon)
    });
    let cuts = cuts(page.project);
    let mut row = Vec::new();
    if cuts > 1 {
        row.push(
            action("transition-all", Icon::Layers, format!("Use on all {cuts} cuts"))
                .on_click(page.click(move |project, cx| project.transition_to_all(Some(now), cx))),
        );
    }
    row.push(
        action("transition-remove", Icon::Trash2, "Remove")
            .on_click(page.click(|project, cx| project.set_transition(None, cx))),
    );
    vec![
        Section::new("inspector-transition", "Kind")
            .child(page.chips(
                "transition-kind",
                chips.into(),
                TransitionKind::ALL.iter().position(|kind| *kind == now.kind),
                window,
                move |project, index, cx| {
                    let kind = TransitionKind::ALL[index];
                    project.set_transition(Some(Transition { kind, ..now }), cx)
                },
            ))
            .into_any_element(),
        Section::new("inspector-transition-length", "Length")
            .child(page.slider(
                ("transition-length", clip),
                "Length",
                Some(now.duration as f32),
                range(0.1, MAX_TRANSITION as f32, DEFAULT_TRANSITION as f32),
                None,
                window,
                |row| {
                    row.decimals(1).unit(" s").on_change(page.live(move |project, value: f32, begins, cx| {
                        if begins {
                            project.checkpoint();
                        }
                        let duration = value as f64;
                        project.video.set_transition(clip, Some(Transition { duration, ..now }));
                        cx.notify();
                    }))
                },
            ))
            .child(note("The two clips overlap around the cut; the timeline keeps its length.", window))
            .into_any_element(),
        div().p_3().child(buttons(row)).into_any_element(),
    ]
}

pub(super) fn project(page: Page, window: &mut Window) -> Vec<AnyElement> {
    let project = page.project;
    let video = &project.video;
    let icon = |aspect| match aspect {
        Aspect::Original => Icon::Film,
        Aspect::Landscape16x9 | Aspect::Landscape4x3 => Icon::RectangleHorizontal,
        Aspect::Portrait9x16 | Aspect::Portrait4x5 => Icon::RectangleVertical,
        Aspect::Square => Icon::Square,
    };
    let aspect = video.aspect();
    let mut sections = vec![
        Section::new("inspector-format", "Format")
            .child(page.chips(
                "aspect",
                Aspect::ALL.map(|aspect| Chip::new(aspect.label(), icon(aspect))).into(),
                Aspect::ALL.iter().position(|other| *other == aspect),
                window,
                |project, index, cx| project.set_aspect(Aspect::ALL[index], cx),
            ))
            .child(note(aspect.hint(), window))
            .into_any_element(),
    ];
    let clips: Vec<ClipId> = video.placed().map(|placed| placed.clip.id).collect();
    if !clips.is_empty() {
        sections.push(
            Section::new("inspector-all-backgrounds", "Background")
                .children(background(page, "project-background", clips, window))
                .into_any_element(),
        );
    }
    sections.push(
        Section::new("inspector-master", "Sound")
            .child(page.slider(
                ("master", 0),
                "Master",
                Some(video.master_volume()),
                range(0., MAX_VOLUME, 1.),
                None,
                window,
                |row| {
                    row.percent().on_change(page.live(|project, value: f32, begins, cx| {
                        project.set_master_volume(value, begins, cx)
                    }))
                },
            ))
            .child(page.named("Level", window).child(div().flex_1().h_2().child(level_meter(project.levels, false, window))))
            .into_any_element(),
    );
    let (width, height) = video.output_size();
    let texts = project.texts.captions().len();
    let captions = project.captions.captions().len();
    let clips = video.placed().count() + video.lanes().iter().map(|lane| lane.clips.len()).sum::<usize>();
    let muted = window.theme().colors.muted_foreground;
    let facts: [(&'static str, SharedString); 6] = [
        ("Duration", format_duration(project.duration()).into()),
        ("Frame", format!("{width} x {height}, {:.3} fps", project.frame_rate()).replace(".000", "").into()),
        ("Media", counted(video.media().len(), "file").into()),
        ("Clips", clips.to_string().into()),
        ("Texts", texts.to_string().into()),
        ("Captions", captions.to_string().into()),
    ];
    sections.push(
        Section::new("inspector-facts", "Details")
            .children(facts.map(|(name, value)| {
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .child(div().text_color(muted).child(name))
                    .child(crate::components::one_line(value))
            }))
            .into_any_element(),
    );
    sections
}

pub(super) fn counted(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}
