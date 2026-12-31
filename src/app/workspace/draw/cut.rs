//! Keeps other panes out from under a pinned card easing to its place in the tab switched to.
//! The card is see-through glass, and slides over the pane that shares its band in one of the
//! tabs (or, coming from a zoom, over all of them, other pinned ones too), whose text would
//! show through its own.

use egui::epaint::ClippedShape;
use egui::layers::{PaintList, ShapeIdx};
use egui::{Rect, Shape, Ui};

/// Clips what `ui`'s layer has painted since `start` to outside `hole`. A shape with something
/// left on more than one side of it is painted once for each, in its place in the order.
pub(super) fn cut_out(ui: &Ui, start: ShapeIdx, hole: Rect) {
    ui.ctx().graphics_mut(|g| {
        let list: &mut PaintList = g.entry(ui.layer_id());
        let end = list.next_idx().0;
        let mut cut: Vec<ClippedShape> = Vec::with_capacity(end - start.0);
        for i in start.0..end {
            list.mutate_shape(ShapeIdx(i), |cs| {
                let (clip, shape) = (cs.clip_rect, std::mem::replace(&mut cs.shape, Shape::Noop));
                let seen = shape.visual_bounding_rect().intersect(clip);
                if !seen.is_positive() || !seen.intersect(hole).is_positive() {
                    cut.push(ClippedShape { clip_rect: clip, shape });
                    return;
                }
                let mut parts: Vec<Rect> = around(seen, hole).into_iter().filter(Rect::is_positive).collect();
                // Liquid Glass shows what is painted under it, its own first part included: it
                // is painted once, on its largest side. (Cards aren't, only small marks in them.)
                if parts.len() > 1 && has_callback(&shape) {
                    parts.sort_by(|a, b| b.area().total_cmp(&a.area()));
                    parts.truncate(1);
                }
                cut.extend(parts.into_iter().map(|clip_rect| ClippedShape { clip_rect, shape: shape.clone() }));
            });
        }
        // A list only grows at its end: what no longer fits in the old range goes there.
        for (i, ClippedShape { clip_rect, shape }) in (start.0..).zip(cut) {
            if i < end {
                list.set(ShapeIdx(i), clip_rect, shape);
            } else {
                list.add(clip_rect, shape);
            }
        }
    });
}

/// `r` without `hole`, in parts that don't overlap: left and right of it, above and below it.
/// Those with nothing in them aren't positive.
fn around(r: Rect, hole: Rect) -> [Rect; 4] {
    let mid = r.with_min_x(r.min.x.max(hole.min.x)).with_max_x(r.max.x.min(hole.max.x));
    [
        r.with_max_x(r.max.x.min(hole.min.x)),
        r.with_min_x(r.min.x.max(hole.max.x)),
        mid.with_max_y(r.max.y.min(hole.min.y)),
        mid.with_min_y(r.min.y.max(hole.max.y)),
    ]
}

fn has_callback(shape: &Shape) -> bool {
    match shape {
        Shape::Callback(_) => true,
        Shape::Vec(shapes) => shapes.iter().any(has_callback),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    }

    #[test]
    fn what_is_left_is_all_of_the_pane_outside_the_hole() {
        let left = |r: Rect, hole: Rect| -> Vec<Rect> { around(r, hole).into_iter().filter(Rect::is_positive).collect() };
        let company = rect(50.0, 50.0, 100.0, 100.0);
        assert_eq!(left(company, rect(50.0, 0.0, 100.0, 70.0)), [rect(50.0, 70.0, 100.0, 100.0)]);
        assert_eq!(left(company, rect(50.0, 80.0, 100.0, 120.0)), [rect(50.0, 50.0, 100.0, 80.0)]);
        assert_eq!(left(rect(10.0, 0.0, 60.0, 100.0), rect(50.0, 0.0, 100.0, 100.0)), [rect(10.0, 0.0, 50.0, 100.0)]);
        assert_eq!(left(company, rect(40.0, 0.0, 110.0, 110.0)), []);
        // A corner covered: beside the hole, and under it.
        assert_eq!(left(company, rect(70.0, 0.0, 120.0, 80.0)), [rect(50.0, 50.0, 70.0, 100.0), rect(70.0, 80.0, 100.0, 100.0)]);
        // A hole inside: all four, which with it make up the whole.
        let hole = rect(60.0, 70.0, 80.0, 90.0);
        let parts = left(company, hole);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts.iter().map(Rect::area).sum::<f32>() + hole.area(), company.area());
    }

    /// What is painted by `paint` and then cut by `hole`: `(bounds, where it shows)`.
    fn cut(hole: Rect, paint: impl Fn(&egui::Painter)) -> Vec<(Rect, Rect)> {
        let out = egui::Context::default().run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let start = ui.painter().add(Shape::Noop);
                paint(ui.painter());
                cut_out(ui, start, hole);
            });
        });
        let seen = |cs: &ClippedShape| (cs.shape.visual_bounding_rect(), cs.shape.visual_bounding_rect().intersect(cs.clip_rect));
        out.shapes.iter().map(seen).filter(|(_, r)| r.is_positive()).collect()
    }

    #[test]
    fn the_parts_of_a_shape_stay_in_its_place_in_the_order() {
        let (card, text) = (rect(0.0, 0.0, 100.0, 100.0), rect(10.0, 10.0, 20.0, 20.0));
        let fill = |p: &egui::Painter, r: Rect| {
            p.rect_filled(r, 0.0, egui::Color32::RED);
        };
        let seen = cut(rect(50.0, 0.0, 120.0, 60.0), |p| {
            fill(p, card);
            fill(p, text);
        });
        assert_eq!(seen, [(card, rect(0.0, 0.0, 50.0, 100.0)), (card, rect(50.0, 60.0, 100.0, 100.0)), (text, text)]);
    }

    #[test]
    fn liquid_glass_is_painted_once() {
        let r = rect(0.0, 0.0, 100.0, 100.0);
        let seen = cut(rect(50.0, 0.0, 120.0, 60.0), |p| {
            p.add(egui::PaintCallback { rect: r, callback: std::sync::Arc::new(()) });
        });
        assert_eq!(seen, [(r, rect(0.0, 0.0, 50.0, 100.0))]);
    }

    #[test]
    fn only_what_was_painted_since_the_start_and_is_under_a_hole_is_cut() {
        let ctx = egui::Context::default();
        let (card, clear) = (rect(50.0, 50.0, 100.0, 100.0), rect(0.0, 0.0, 40.0, 100.0));
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let fill = |r: Rect| {
                    ui.painter().rect_filled(r, 0.0, egui::Color32::RED);
                };
                fill(card);
                let start = ui.painter().add(Shape::Noop);
                for r in [card, clear, rect(60.0, 10.0, 90.0, 60.0)] {
                    fill(r);
                }
                cut_out(ui, start, rect(50.0, 0.0, 100.0, 70.0));
            });
        });
        let seen: Vec<Rect> = out
            .shapes
            .iter()
            .filter(|cs| matches!(cs.shape, Shape::Rect(_)))
            .map(|cs| cs.shape.visual_bounding_rect().intersect(cs.clip_rect))
            .filter(Rect::is_positive)
            .collect();
        assert_eq!(seen, [card, rect(50.0, 70.0, 100.0, 100.0), clear]);
    }
}
