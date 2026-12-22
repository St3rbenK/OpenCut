//! Ready-made animations and the keyframes of a clip.

use gpui::{AnyElement, IntoElement, Window, prelude::*};

use super::Clips;
use super::controls::{Chip, Page, action, buttons, note, range, shared};
use super::picture::{each, easing};
use crate::assets::Icon;
use crate::components::Section;
use crate::keyframes::Property;
use editor::animation::{
    Animation, AnimationKind, Animations, DEFAULT_ANIMATION, DEFAULT_LOOP, LoopKind, MAX_ANIMATION, MIN_ANIMATION,
};

fn icon(kind: AnimationKind) -> Icon {
    match kind {
        AnimationKind::Fade => Icon::Blend,
        AnimationKind::ZoomIn => Icon::ZoomIn,
        AnimationKind::ZoomOut => Icon::ZoomOut,
        AnimationKind::SlideLeft => Icon::ArrowLeft,
        AnimationKind::SlideRight => Icon::ArrowRight,
        AnimationKind::SlideUp => Icon::ArrowUp,
        AnimationKind::SlideDown => Icon::ArrowDown,
        AnimationKind::Spin => Icon::RotateCw,
        AnimationKind::Bounce => Icon::Activity,
        AnimationKind::Wipe => Icon::ArrowRightToLine,
    }
}

fn loop_icon(kind: LoopKind) -> Icon {
    match kind {
        LoopKind::Pulse => Icon::CircleDot,
        LoopKind::Swing => Icon::RotateCw,
        LoopKind::Float => Icon::ArrowUpDown,
    }
}

/// One of the three animations: its name, where it is, what there is to
/// choose, and how long it takes at first.
struct Part<K: 'static> {
    key: &'static str,
    choices: &'static str,
    title: &'static str,
    length: &'static str,
    kinds: &'static [K],
    first: f64,
    field: fn(&mut Animations) -> &mut Option<Animation<K>>,
    chip: fn(K) -> Chip,
}

fn part<K: Copy + PartialEq + 'static>(page: Page, clips: &Clips, part: Part<K>, window: &mut Window) -> AnyElement {
    let Part { key, choices, title, length, kinds, first, field, chip } = part;
    let id = clips.id;
    let now = |id| page.project.video.animations(id).map(|mut animations| *field(&mut animations));
    let kind = shared(&clips.pictures, |id| Some(now(id)?.map(|animation| animation.kind)));
    let duration = shared(&clips.pictures, |id| now(id)?.map(|animation| animation.duration as f32));
    let mut chips = vec![Chip::new("None", Icon::X)];
    chips.extend(kinds.iter().map(|kind| chip(*kind)));
    let selected = kind.map(|kind| kind.map_or(0, |kind| kinds.iter().position(|k| *k == kind).unwrap_or(0) + 1));
    // Longer than the clip there is nothing to see of it.
    let clip = page.project.video.timing(id).map_or(3.0, |(.., length)| length);
    let most = clip.clamp(0.5, if first == DEFAULT_LOOP { 6.0 } else { 3.0 }) as f32;
    Section::new(key, title)
        .child(page.chips(choices, chips, selected, window, move |project, index, cx| {
            each(project, id, true, cx, |video, id| {
                let Some(mut animations) = video.animations(id) else { return };
                let field = field(&mut animations);
                *field = index.checked_sub(1).map(|index| Animation {
                    kind: kinds[index],
                    duration: field.map_or(first, |animation| animation.duration),
                });
                video.set_animations(id, animations);
            })
        }))
        .when(selected != Some(0), |section| {
            let rest = first.min(most as f64) as f32;
            section.child(page.slider((length, id), length, duration, range(0.1, most, rest), None, window, |row| {
                row.decimals(1).unit(" s").limits(MIN_ANIMATION as f32, MAX_ANIMATION as f32).on_change(page.live(
                    move |project, value: f32, begins, cx| {
                        each(project, id, begins, cx, |video, id| {
                            let Some(mut animations) = video.animations(id) else { return };
                            if let Some(animation) = field(&mut animations) {
                                animation.duration = value as f64;
                            }
                            video.set_animations(id, animations);
                        })
                    },
                ))
            }))
        })
        .into_any_element()
}

pub(super) fn sections(page: Page, clips: &Clips, window: &mut Window) -> Vec<AnyElement> {
    let chip = |kind: AnimationKind| Chip::new(kind.label(), icon(kind));
    vec![
        part(
            page,
            clips,
            Part {
                key: "inspector-enter",
                choices: "clip-enter",
                title: "In",
                length: "Length",
                kinds: &AnimationKind::ALL,
                first: DEFAULT_ANIMATION,
                field: |animations| &mut animations.enter,
                chip,
            },
            window,
        ),
        part(
            page,
            clips,
            Part {
                key: "inspector-exit",
                choices: "clip-exit",
                title: "Out",
                length: "Out length",
                kinds: &AnimationKind::ALL,
                first: DEFAULT_ANIMATION,
                field: |animations| &mut animations.exit,
                chip,
            },
            window,
        ),
        part(
            page,
            clips,
            Part {
                key: "inspector-loop",
                choices: "clip-loop",
                title: "Loop",
                length: "One round",
                kinds: &LoopKind::ALL,
                first: DEFAULT_LOOP,
                field: |animations| &mut animations.repeat,
                chip: |kind| Chip::new(kind.label(), loop_icon(kind)),
            },
            window,
        ),
        keyframes(page, clips, window),
    ]
}

fn keyframes(page: Page, clips: &Clips, window: &mut Window) -> AnyElement {
    let (project, id) = (page.project, clips.id);
    let section = Section::new("inspector-keyframes", "Keyframes");
    if clips.all.len() > 1 {
        return section.child(note("Select one clip to see its keyframes.", window)).into_any_element();
    }
    let times = project.video.keyframe_times(id, None);
    let at = project.time_in(id);
    let here = project.easing_at(id, at).is_some();
    let (before, after) =
        (project.video.previous_keyframe(id, None, at).is_some(), project.video.next_keyframe(id, None, at).is_some());
    let mut row = vec![
        action("key-before", Icon::StepBack, "").tooltip("Previous keyframe").disabled(!before).on_click(
            page.click(move |project, cx| project.seek_keyframe(id, None, false, cx)),
        ),
    ];
    row.push(if here {
        action("key-delete", Icon::DiamondMinus, "Remove here")
            .tooltip("Removes every keyframe at the playhead")
            .on_click(page.click(move |project, cx| project.delete_keyframes_at(id, at, cx)))
    } else {
        action("key-add", Icon::DiamondPlus, "Add here")
            .tooltip("Pins position, scale, rotation and opacity at the playhead")
            .on_click(page.click(move |project, cx| project.add_all_keyframes(id, cx)))
    });
    row.push(
        action("key-after", Icon::StepForward, "")
            .tooltip("Next keyframe")
            .disabled(!after)
            .on_click(page.click(move |project, cx| project.seek_keyframe(id, None, true, cx))),
    );
    if !times.is_empty() {
        row.push(action("key-clear", Icon::Trash2, "Clear all").on_click(page.click(move |project, cx| {
            let at = project.time_in(id);
            each(project, id, true, cx, |video, id| {
                Property::ALL.into_iter().for_each(|property| video.clear_keyframes(id, property, at))
            })
        })));
    }
    section
        .child(buttons(row))
        .children(easing(page, clips, window))
        .child(match times.len() {
            0 => note("Pin values at two moments and the clip moves between them. The diamonds beside a setting pin only that one.", window),
            1 => note("One keyframe: move the playhead and change something to add the next.", window),
            count => note(format!("{count} keyframes in this clip."), window),
        })
        .into_any_element()
}
