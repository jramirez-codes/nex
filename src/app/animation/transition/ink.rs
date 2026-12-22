//! `tab-animation = ink`: the new tab soaks through the old one from a drop under its tab,
//! like water bleeding through a sheet of paper (the math is in `ui::surfaces::ink`).
//!
//! Only shapes the front is crossing are tessellated and shaded; the rest are drawn as they
//! are (or not at all), which keeps a frame of the bleed cheap. Liquid Glass can't be
//! tessellated, so where the front crosses it it fades as a whole at the opacity the front has
//! at its center.

use std::ops::Range;

use egui::epaint::{ClippedShape, Mesh, Tessellator};
use egui::layers::{PaintList, ShapeIdx};
use egui::{Painter, Rect, Shape};

use crate::ui::surfaces::ink::{self, Bleed, Cover};

use super::{Switch, Transition, tessellator};

/// One shape of the old sheet, split into parts the first time the front reaches it.
struct OldShape {
    clip: Rect,
    bounds: Rect,
    shape: Shape,
    parts: Option<Vec<Part>>,
}

/// A piece of a shape the front is crossing: a mesh to shade, or a paint callback (Liquid
/// Glass), which can't be tessellated and fades as a whole.
#[derive(Clone)]
enum Part {
    Mesh(Mesh),
    Callback(Shape),
}

pub(super) struct InkSwitch {
    bleed: Bleed,
    old: Vec<OldShape>,
}

impl InkSwitch {
    pub(super) fn new(s: Switch) -> Self {
        let old = s
            .old
            .into_iter()
            .map(|mut cs| {
                // Glass painted last frame is replayed in later passes: it must not use that pass's plan.
                egui_glass::restyle(&mut cs.shape, 1.0);
                OldShape { clip: cs.clip_rect, bounds: bounds(&cs), shape: cs.shape, parts: None }
            })
            .collect();
        Self { bleed: Bleed::new(s.origin, s.area, s.start), old }
    }
}

/// The shape drawn this frame for `parts` the front is crossing.
fn front(bleed: &Bleed, parts: impl IntoIterator<Item = Part>, now: f64, new: bool) -> Shape {
    Shape::Vec(
        parts
            .into_iter()
            .map(|part| match part {
                Part::Mesh(mut m) => {
                    bleed.shade(&mut m, now, new);
                    Shape::mesh(m)
                }
                Part::Callback(mut s) => {
                    if let Some(g) = egui_glass::glass_in(&s).first() {
                        egui_glass::restyle(&mut s, bleed.alpha(g.rect.center(), now, new));
                    }
                    s
                }
            })
            .collect(),
    )
}

impl Transition for InkSwitch {
    fn done(&self, now: f64) -> bool {
        self.bleed.done(now)
    }

    fn paint_old(&mut self, ctx: &egui::Context, painter: &Painter, now: f64) {
        let mut tess = None;
        for o in &mut self.old {
            let shape = match self.bleed.cover(o.bounds, now, false) {
                Cover::Gone => continue,
                Cover::Whole => o.shape.clone(),
                Cover::Front => {
                    let tess = tess.get_or_insert_with(|| tessellator(ctx));
                    let parts = o.parts.get_or_insert_with(|| parts(tess, o.clip, o.shape.clone()));
                    front(&self.bleed, parts.iter().cloned(), now, false)
                }
            };
            painter.with_clip_rect(o.clip).add(shape);
        }
    }

    fn style_new(&self, list: &mut PaintList, range: Range<usize>, tess: Option<&mut Tessellator>, now: f64) {
        let Some(tess) = tess else { return };
        for i in range {
            list.mutate_shape(ShapeIdx(i), |cs| match self.bleed.cover(bounds(cs), now, true) {
                Cover::Whole => {}
                Cover::Gone => cs.shape = Shape::Noop,
                Cover::Front => {
                    let shape = std::mem::replace(&mut cs.shape, Shape::Noop);
                    cs.shape = front(&self.bleed, parts(tess, cs.clip_rect, shape), now, true);
                }
            });
        }
    }

    fn needs_tessellator(&self) -> bool {
        true
    }
}

/// Where a painted shape can show: its bounds within its clip rect.
fn bounds(cs: &ClippedShape) -> Rect {
    cs.shape.visual_bounding_rect().intersect(cs.clip_rect)
}

/// One painted shape as parts, in paint order: paint callbacks as they are, the runs of shapes
/// between them as meshes split finely enough for the front to fade across.
fn parts(tess: &mut Tessellator, clip: Rect, shape: Shape) -> Vec<Part> {
    fn flatten(shape: Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => shapes.into_iter().for_each(|s| flatten(s, out)),
            s => out.push(s),
        }
    }
    fn flush(tess: &mut Tessellator, run: &mut Vec<Shape>, out: &mut Vec<Part>) {
        if run.is_empty() {
            return;
        }
        let mut meshes = Vec::new();
        ink::tessellate(tess, Shape::Vec(std::mem::take(run)), &mut meshes);
        for mut m in meshes {
            ink::subdivide(&mut m, ink::MAX_EDGE);
            out.push(Part::Mesh(m));
        }
    }
    tess.set_clip_rect(clip);
    let mut flat = Vec::new();
    flatten(shape, &mut flat);
    let (mut out, mut run) = (Vec::new(), Vec::new());
    for s in flat {
        if matches!(s, Shape::Callback(_)) {
            flush(tess, &mut run, &mut out);
            out.push(Part::Callback(s));
        } else {
            run.push(s);
        }
    }
    flush(tess, &mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::surfaces::ink::INK_ANIM;
    use egui::{Color32, Pos2};
    use egui_glass::{Glass, Material, glass_in};

    const AREA: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 500.0));
    const CARD: Rect = Rect::from_min_max(Pos2::new(300.0, 150.0), Pos2::new(500.0, 350.0));

    /// A glass card with a white rect on it ("text"), painted in one pass.
    fn glass_sheet() -> Vec<ClippedShape> {
        let ctx = egui::Context::default();
        ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            egui_glass::testing::paint(&p, CARD, 12.0, &Material::REGULAR);
            p.add(Shape::rect_filled(CARD.shrink(8.0), 0.0, Color32::WHITE));
        })
        .shapes
    }

    fn glass_of(shapes: &[ClippedShape]) -> Vec<Glass> {
        shapes.iter().flat_map(|cs| glass_in(&cs.shape)).collect()
    }

    /// The vertices of every mesh in `shapes`.
    fn vertices_of(shapes: &[ClippedShape]) -> Vec<egui::epaint::Vertex> {
        fn walk(s: &Shape, out: &mut Vec<egui::epaint::Vertex>) {
            match s {
                Shape::Mesh(m) => out.extend(m.vertices.iter().copied()),
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|cs| walk(&cs.shape, &mut out));
        out
    }

    fn switch() -> InkSwitch {
        InkSwitch::new(Switch { old: glass_sheet(), area: AREA, origin: AREA.left_top(), travel: egui::Vec2::ZERO, start: 0.0 })
    }

    /// What `paint_old` paints at `now`.
    fn old_painted(ink: &mut InkSwitch, now: f64) -> Vec<ClippedShape> {
        let ctx = egui::Context::default();
        ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            ink.paint_old(ctx, &p, now);
        })
        .shapes
    }

    /// The new sheet through `style_new` at `now`.
    fn new_styled(ink: &InkSwitch, now: f64) -> Vec<ClippedShape> {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let mut tess = tessellator(&ctx);
        let sheet = glass_sheet();
        let n = sheet.len();
        let mut list = PaintList::default();
        for cs in sheet {
            list.add(cs.clip_rect, cs.shape);
        }
        ink.style_new(&mut list, 0..n, Some(&mut tess), now);
        list.all_entries().cloned().collect()
    }

    /// A time at which the front is crossing both the glass and the rect on it, and the card is
    /// neither gone nor whole at its center.
    fn front_time(ink: &InkSwitch, new: bool) -> f64 {
        let sheet = glass_sheet();
        let steps = (0..=100).map(|i| INK_ANIM * i as f64 / 100.0);
        let t = steps.into_iter().find(|&t| {
            (0.05..0.95).contains(&ink.bleed.alpha(CARD.center(), t, new))
                && sheet.iter().all(|cs| ink.bleed.cover(bounds(cs), t, new) == Cover::Front)
        });
        t.expect("the front crosses the card")
    }

    fn assert_fades_with_front(ink: &InkSwitch, shapes: &[ClippedShape], t: f64, new: bool) {
        let alpha = ink.bleed.alpha(CARD.center(), t, new);
        let glass = glass_of(shapes);
        assert_eq!(glass.len(), 1);
        assert_eq!(glass[0].rect, CARD);
        assert!((glass[0].opacity - Material::REGULAR.opacity * alpha).abs() < 1e-5, "{} vs {alpha}", glass[0].opacity);
        assert_eq!(glass[0].planned, None);
        let nearest = vertices_of(shapes).into_iter().min_by(|a, b| a.pos.distance(CARD.center()).total_cmp(&b.pos.distance(CARD.center()))).unwrap();
        let shown = nearest.color.a() as f32 / 255.0;
        assert!((shown - alpha).abs() < 0.05, "mesh {shown} vs glass {alpha}");
    }

    #[test]
    fn the_old_sheets_glass_fades_with_the_front() {
        let mut ink = switch();
        let t = front_time(&ink, false);
        let shapes = old_painted(&mut ink, t);
        assert_fades_with_front(&ink, &shapes, t, false);
    }

    #[test]
    fn the_new_sheets_glass_fades_with_the_front() {
        let ink = switch();
        let t = front_time(&ink, true);
        let shapes = new_styled(&ink, t);
        assert_fades_with_front(&ink, &shapes, t, true);
    }

    #[test]
    fn glass_is_whole_before_the_front_and_gone_after() {
        let mut ink = switch();
        let whole = glass_of(&old_painted(&mut ink, 0.0));
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].opacity, Material::REGULAR.opacity);
        assert!(glass_of(&old_painted(&mut ink, INK_ANIM)).is_empty());
        assert!(glass_of(&new_styled(&ink, 0.0)).is_empty());
    }
}
