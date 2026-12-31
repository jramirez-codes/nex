//! Keeps the two tabs' panes out from under a pinned card easing to its place in the tab
//! switched to. The card is see-through glass, and slides over the pane that shares its band
//! in one of them, whose text would show through its own.

use egui::layers::{PaintList, ShapeIdx};
use egui::{Rect, Shape, Ui};

/// Clips what `ui`'s layer has painted since `start` to outside each of `holes`.
pub(super) fn cut_out(ui: &Ui, start: ShapeIdx, holes: &[Rect]) {
    if holes.is_empty() {
        return;
    }
    ui.ctx().graphics_mut(|g| {
        let list: &mut PaintList = g.entry(ui.layer_id());
        for i in start.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |cs| {
                for &hole in holes {
                    let seen = cs.shape.visual_bounding_rect().intersect(cs.clip_rect);
                    if !seen.is_positive() || !seen.intersect(hole).is_positive() {
                        continue;
                    }
                    match beside(seen, hole) {
                        Some(clip) => cs.clip_rect = clip,
                        None => cs.shape = Shape::Noop,
                    }
                }
            });
        }
    });
}

/// The largest part of `r` on one side of `hole`: a pane beside the card, or further along
/// its band, is on one side of it. `None` if `hole` covers all of `r`.
fn beside(r: Rect, hole: Rect) -> Option<Rect> {
    let sides = [
        r.with_max_x(r.max.x.min(hole.min.x)),
        r.with_min_x(r.min.x.max(hole.max.x)),
        r.with_max_y(r.max.y.min(hole.min.y)),
        r.with_min_y(r.min.y.max(hole.max.y)),
    ];
    sides.into_iter().filter(Rect::is_positive).max_by(|a, b| a.area().total_cmp(&b.area()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    }

    #[test]
    fn what_is_left_is_the_side_of_the_hole_the_pane_is_on() {
        let company = rect(50.0, 50.0, 100.0, 100.0);
        assert_eq!(beside(company, rect(50.0, 0.0, 100.0, 70.0)), Some(rect(50.0, 70.0, 100.0, 100.0)));
        assert_eq!(beside(company, rect(50.0, 80.0, 100.0, 120.0)), Some(rect(50.0, 50.0, 100.0, 80.0)));
        assert_eq!(beside(rect(10.0, 0.0, 60.0, 100.0), rect(50.0, 0.0, 100.0, 100.0)), Some(rect(10.0, 0.0, 50.0, 100.0)));
        assert_eq!(beside(company, rect(40.0, 0.0, 110.0, 110.0)), None);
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
                cut_out(ui, start, &[rect(50.0, 0.0, 100.0, 70.0)]);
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
