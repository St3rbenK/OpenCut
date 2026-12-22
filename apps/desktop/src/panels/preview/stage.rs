//! The picture itself, fit to the room there really is, with what is drawn
//! over it: selection, handles, guides, crop and mask.

use std::sync::Arc;

use gpui::{
    BorderStyle, Bounds, ContentMask, Context, Corners, CursorStyle, Entity, HitboxBehavior, Hsla, MouseButton,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, RenderImage, TransformationMatrix, Window, canvas, fill,
    outline, point, prelude::*, px, rgb, size,
};

use super::geometry::{Area, Guide, picture_area};
use super::grab::{Handle, Held, Hover, Subject, Target, tool_clip, uncropped};
use super::{Preview, View};
use crate::assets::Icon;
use crate::project::Project;
use crate::theme::ActiveTheme;
use editor::mask::MaskShape;

/// Kept clear around the picture when it fits the panel.
const MARGIN: f32 = 14.0;
/// Seen well over any picture.
const GUIDE: u32 = 0x35D0E6;

/// Everything to draw for one frame of the interface.
struct Scene {
    view: View,
    frame: Bounds<Pixels>,
    image: Option<Arc<RenderImage>>,
    selected: Vec<Area>,
    hovered: Option<Area>,
    held: Option<Held>,
    guides: Vec<Guide>,
    /// The whole picture behind the part a crop keeps.
    cropped: Option<Area>,
    mask: Option<(MaskShape, f32)>,
    safe_areas: bool,
    thirds: bool,
    cursor: CursorStyle,
    dragging: bool,
}

impl Preview {
    /// Where the frame goes in `stage`, on whole pixels.
    fn lay_out(&self, stage: Bounds<Pixels>, output: (u32, u32), fullscreen: bool, scale_factor: f32) -> View {
        let margin = if fullscreen { 0.0 } else { MARGIN };
        let (width, height) = (f32::from(stage.size.width), f32::from(stage.size.height));
        let across = (width - margin * 2.0).max(16.0) / output.0 as f32;
        let down = (height - margin * 2.0).max(16.0) / output.1 as f32;
        let fit = across.min(down);
        let zoom = self.zoom.filter(|_| !fullscreen);
        let scale = zoom.map_or(fit, |zoom| zoom / scale_factor);
        let pan = zoom.map_or((0.0, 0.0), |_| self.pan);
        let whole = |value: f32| (value * scale_factor).round() / scale_factor;
        let start = |stage: Pixels, room: f32, side: u32, pan: f32| {
            stage + px(whole((room - side as f32 * scale) / 2.0 + pan))
        };
        let origin = point(
            start(stage.left(), width, output.0, pan.0),
            start(stage.top(), height, output.1, pan.1),
        );
        View { stage, origin, scale }
    }

    fn scene(&self, view: View, project: &Project) -> Scene {
        let output = project.video.output_size();
        let frame =
            Bounds::new(view.origin, size(px(output.0 as f32 * view.scale), px(output.1 as f32 * view.scale)));
        let fullscreen = project.ui.fullscreen;
        let held = self.held(project);
        let tool = held.is_some_and(|held| !matches!(held.target, Target::Place(_)));
        let selected = if tool || fullscreen { Vec::new() } else { self.selected_areas(project) };
        let hovered = match self.hover {
            Some(Hover::Thing(subject)) if self.grab.is_none() && !fullscreen && !project.is_playing() => {
                // The background is always under the mouse: no news.
                let main = matches!(subject, Subject::Clip(id) if project.video.lane_clip(id).is_none());
                self.area_of(project, subject).filter(|area| !main && !selected.contains(area))
            }
            _ => None,
        };
        let look = tool_clip(project);
        let cropped = look
            .filter(|_| held.is_some_and(|held| matches!(held.target, Target::Crop(_))))
            .and_then(|(_, id, look)| picture_area(&project.video, id, &uncropped(look)));
        let mask = look
            .filter(|_| held.is_some_and(|held| matches!(held.target, Target::Mask(_))))
            .and_then(|(_, _, look)| look.mask.map(|mask| (mask.shape, mask.corner)));
        let cursor = match (&self.grab, self.hover) {
            _ if self.panning.is_some() => CursorStyle::ClosedHand,
            (Some(grab), _) => match grab.handle() {
                Handle::Body | Handle::Turn if grab.moved => CursorStyle::ClosedHand,
                handle => grab.held().cursor(handle),
            },
            _ if fullscreen => if self.idle { CursorStyle::None } else { CursorStyle::Arrow },
            (None, Some(Hover::Handle(handle))) => held.map_or(CursorStyle::Arrow, |held| held.cursor(handle)),
            (None, Some(Hover::Thing(_))) => CursorStyle::PointingHand,
            (None, None) => CursorStyle::Arrow,
        };
        Scene {
            view,
            frame,
            image: self.image.clone(),
            selected,
            hovered,
            held,
            guides: self.grab.as_ref().map(|grab| grab.guides.clone()).unwrap_or_default(),
            cropped,
            mask,
            safe_areas: self.safe_areas && !fullscreen,
            thirds: self.thirds && !fullscreen,
            cursor,
            dragging: self.grab.is_some() || self.panning.is_some(),
        }
    }

    /// Tells the controls how wide the panel is, when that changes.
    pub(super) fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        canvas(
            move |bounds, window, cx| {
                let width = f32::from(bounds.size.width);
                if (width - this.read(cx).drawn_width).abs() > 0.5 {
                    window.on_next_frame(move |_, cx| {
                        this.update(cx, |this, cx| {
                            this.drawn_width = width;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The canvas: laid out when its real size is known, so it never lags
    /// behind a panel being resized.
    pub(super) fn stage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (measured, painted) = (cx.entity(), cx.entity());
        canvas(
            move |bounds, window, cx| {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                let this = measured.read(cx);
                let project = this.project.read(cx);
                let view =
                    this.lay_out(bounds, project.video.output_size(), project.ui.fullscreen, window.scale_factor());
                this.view.set(view);
                let scene = this.scene(view, project);
                (hitbox, scene)
            },
            move |bounds, (hitbox, scene), window, cx| {
                if scene.dragging {
                    window.set_window_cursor_style(scene.cursor);
                } else {
                    window.set_cursor_style(scene.cursor, &hitbox);
                }
                window.on_mouse_event({
                    let this = painted.clone();
                    let hitbox = hitbox.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase.capture() {
                            this.update(cx, |this, cx| this.mouse_moved(event, cx));
                        } else {
                            let over = hitbox.is_hovered(window);
                            this.update(cx, |this, cx| this.mouse_over(event.position, over, cx));
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && matches!(event.button, MouseButton::Left | MouseButton::Middle) {
                        release(&painted, cx);
                    }
                });
                window.with_content_mask(Some(ContentMask { bounds }), |window| scene.paint(window, cx));
            },
        )
        .absolute()
        .size_full()
    }
}

fn release(preview: &Entity<Preview>, cx: &mut gpui::App) {
    let preview = preview.clone();
    preview.update(cx, |this, cx| {
        if this.panning.take().is_some() {
            cx.notify();
        }
        this.release(cx);
    });
}

fn line(window: &mut Window, points: &[Point<Pixels>], closed: bool, width: f32, color: Hsla) {
    let mut path = PathBuilder::stroke(px(width));
    path.add_polygon(points, closed);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn dot(window: &mut Window, center: Point<Pixels>, across: Pixels, down: Pixels, border: Hsla) {
    // A faint dark rim keeps it apart from a white picture.
    let rim = Bounds::centered_at(center, size(across + px(2.), down + px(2.)));
    window.paint_quad(fill(rim, gpui::black().opacity(0.25)).corner_radii(across.min(down) / 2. + px(1.)));
    let knob = Bounds::centered_at(center, size(across, down));
    let quad = fill(knob, gpui::white()).corner_radii(across.min(down) / 2.).border_widths(px(1.5)).border_color(border);
    window.paint_quad(quad);
}

impl Scene {
    fn paint(&self, window: &mut Window, cx: &gpui::App) {
        let accent = window.theme().colors.primary;
        window.paint_quad(fill(self.frame, gpui::black()));
        if let Some(image) = &self.image {
            let _ = window.paint_image(self.frame, Corners::default(), image.clone(), 0, false);
        }
        self.paint_grids(window);
        if let Some(whole) = self.cropped {
            self.paint_crop(whole, window);
        }
        if let Some(area) = self.hovered {
            self.outline(&area, 1.0, accent.opacity(0.75), window);
        }
        for area in &self.selected {
            self.outline(area, 1.5, accent, window);
        }
        for guide in &self.guides {
            self.paint_guide(*guide, window);
        }
        if let Some(held) = &self.held {
            if matches!(held.target, Target::Crop(_)) {
                self.outline(&held.area, 1.5, gpui::white(), window);
            }
            if let Some((shape, corner)) = self.mask {
                self.paint_mask(&held.area, shape, corner, accent, window);
            }
            self.paint_handles(held, accent, window, cx);
        }
    }

    fn corners(&self, area: &Area) -> [Point<Pixels>; 4] {
        area.corners().map(|corner| self.view.point(corner))
    }

    fn outline(&self, area: &Area, width: f32, color: Hsla, window: &mut Window) {
        let corners = self.corners(area);
        if area.rotation.rem_euclid(90.0) == 0.0 {
            let from = corners.iter().fold(corners[0], |a, b| a.min(b));
            let to = corners.iter().fold(corners[0], |a, b| a.max(b));
            let quad = outline(Bounds::from_corners(from, to), color, BorderStyle::Solid);
            window.paint_quad(quad.border_widths(px(width)));
        } else {
            line(window, &corners, true, width, color);
        }
    }

    /// Safe areas and thirds, for lining things up.
    fn paint_grids(&self, window: &mut Window) {
        let faint = gpui::white().opacity(0.55);
        let inset = |share: f32| {
            let (x, y) = (self.frame.size.width * share, self.frame.size.height * share);
            Bounds::from_corners(self.frame.origin + point(x, y), self.frame.bottom_right() - point(x, y))
        };
        if self.safe_areas {
            // What must be seen, and where titles stay readable.
            for share in [0.05, 0.1] {
                window.paint_quad(outline(inset(share), faint, BorderStyle::Dashed));
            }
        }
        if self.thirds {
            for share in [1.0 / 3.0, 2.0 / 3.0] {
                let (x, y) = (self.frame.size.width * share, self.frame.size.height * share);
                let down = Bounds::new(self.frame.origin + point(x, px(0.)), size(px(1.), self.frame.size.height));
                let across = Bounds::new(self.frame.origin + point(px(0.), y), size(self.frame.size.width, px(1.)));
                window.paint_quad(fill(down, faint));
                window.paint_quad(fill(across, faint));
            }
        }
    }

    fn paint_guide(&self, guide: Guide, window: &mut Window) {
        let bounds = match guide {
            Guide::Down(at) => {
                let x = self.view.point((at, 0.0)).x;
                Bounds::new(point(x - px(0.5), self.frame.top()), size(px(1.), self.frame.size.height))
            }
            Guide::Across(at) => {
                let y = self.view.point((0.0, at)).y;
                Bounds::new(point(self.frame.left(), y - px(0.5)), size(self.frame.size.width, px(1.)))
            }
        };
        window.paint_quad(fill(bounds, rgb(GUIDE)));
    }

    /// Dims what is cut off, and draws thirds over what stays.
    fn paint_crop(&self, whole: Area, window: &mut Window) {
        let Some(kept) = self.held.map(|held| held.area) else {
            return;
        };
        let (w, h) = (whole.size.0 / 2.0, whole.size.1 / 2.0);
        let (x, y) = whole.local(kept.center);
        let (left, right) = (x - kept.size.0 / 2.0, x + kept.size.0 / 2.0);
        let (top, bottom) = (y - kept.size.1 / 2.0, y + kept.size.1 / 2.0);
        for (from, to) in [
            ((-w, -h), (w, top)),
            ((-w, bottom), (w, h)),
            ((-w, top), (left, bottom)),
            ((right, top), (w, bottom)),
        ] {
            if to.0 - from.0 < 0.5 || to.1 - from.1 < 0.5 {
                continue;
            }
            let mut path = PathBuilder::fill();
            let corners = [from, (to.0, from.1), to, (from.0, to.1)];
            path.add_polygon(&corners.map(|corner| self.view.point(whole.spot(corner))), true);
            if let Ok(path) = path.build() {
                window.paint_path(path, gpui::black().opacity(0.6));
            }
        }
        for share in [-1.0 / 6.0, 1.0 / 6.0] {
            let (across, down) = (kept.size.0 / 2.0, kept.size.1 / 2.0);
            for ends in [
                [(kept.size.0 * share, -down), (kept.size.0 * share, down)],
                [(-across, kept.size.1 * share), (across, kept.size.1 * share)],
            ] {
                let ends = ends.map(|end| self.view.point(kept.spot(end)));
                line(window, &ends, false, 1.0, gpui::white().opacity(0.35));
            }
        }
    }

    fn paint_mask(&self, area: &Area, shape: MaskShape, corner: f32, color: Hsla, window: &mut Window) {
        let (w, h) = (area.size.0 / 2.0, area.size.1 / 2.0);
        let at = |local| self.view.point(area.spot(local));
        match shape {
            MaskShape::Linear => line(window, &[at((-w, 0.0)), at((w, 0.0))], false, 1.5, color),
            MaskShape::Mirror => {
                line(window, &[at((-w, -h)), at((w, -h))], false, 1.5, color);
                line(window, &[at((-w, h)), at((w, h))], false, 1.5, color);
            }
            MaskShape::Circle | MaskShape::Rectangle => {
                let round = if shape == MaskShape::Circle { (w, h) } else { (corner * w.min(h), corner * w.min(h)) };
                // Quarter circles joined by straight sides.
                let points: Vec<_> = (0..96)
                    .map(|step| {
                        let angle = (step as f32 + 0.5) / 96.0 * std::f32::consts::TAU;
                        let (sin, cos) = angle.sin_cos();
                        at((cos.signum() * (w - round.0) + cos * round.0, sin.signum() * (h - round.1) + sin * round.1))
                    })
                    .collect();
                line(window, &points, true, 1.5, color);
            }
            MaskShape::Heart | MaskShape::Star => self.outline(area, 1.0, color, window),
        }
    }

    fn paint_handles(&self, held: &Held, accent: Hsla, window: &mut Window, cx: &gpui::App) {
        for (handle, spot) in held.handles(&self.view) {
            let center = self.view.point(spot);
            match handle {
                Handle::Turn => {
                    dot(window, center, px(20.), px(20.), gpui::transparent_black());
                    let icon = Bounds::centered_at(center, size(px(12.), px(12.)));
                    let _ = window.paint_svg(
                        icon,
                        Icon::RotateCw.path().into(),
                        TransformationMatrix::unit(),
                        gpui::black().opacity(0.8),
                        cx,
                    );
                }
                // Bars lie along their side, as far as quads can.
                Handle::Side(index) => {
                    let lying = (index % 2 == 0) == ((held.area.rotation.rem_euclid(180.0) - 90.0).abs() > 45.0);
                    let (across, down) = if lying { (px(16.), px(6.)) } else { (px(6.), px(16.)) };
                    dot(window, center, across, down, accent);
                }
                _ => dot(window, center, px(10.), px(10.), accent),
            }
        }
    }
}
