//! Reading what a frame drew: its texts, card rects, glass and header ink.

use super::*;

/// Every text a frame drew, whether it was cut short (with an ellipsis), and whether it's in
/// the bold font (a card's first line).
pub(super) fn drawn_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, bool, bool)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, bool, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let bold = t
                    .galley
                    .job
                    .sections
                    .first()
                    .is_some_and(|s| s.format.font_id.family == egui::FontFamily::Name(crate::ui::surfaces::paint::UI_BOLD.into()));
                out.push((t.galley.text().to_string(), t.galley.elided, bold));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// The texts drawn in `shapes`, with the rect each takes on screen (clipped to its clip).
pub(super) fn texts_at(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect().intersect(clip);
                if r.is_positive() {
                    out.push((t.galley.text().to_string(), r))
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}

/// Each card's rect as drawn: the rects stroked with a card's corners.
pub(in crate::agents::view::tests) fn card_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius == egui::CornerRadius::same(crate::agents::view::paint::CARD_RADIUS) => {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// The full-strength glass drawn in a frame: each rect filled with its flat fill (glass
/// where it can't draw, as here with no GPU).
pub(in crate::agents::view::tests) fn selection_fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r)
                if r.fill == crate::agents::view::paint::glass_fill(crate::ui::theme::ACCENT, crate::agents::view::paint::GLASS_FULL) =>
            {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// The top of each section header's title as drawn, top to bottom (its glyph is level with
/// it, but each glyph's bounds differ).
pub(in crate::agents::view::tests) fn header_ink_tops(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane) -> Vec<f32> {
    let l = laid(pane);
    let texts = texts_at(shapes);
    l.layout
        .headers
        .iter()
        .map(|(section, _)| texts.iter().filter(|(t, _)| t == section.title()).map(|(_, r)| r.top()).fold(f32::INFINITY, f32::min))
        .collect()
}

/// The glass on the card at `key`: (its rect, strength) for its own glass and for the
/// gliding glass (drawn last), as last drawn.
pub(in crate::agents::view::tests) fn glasses_on(pane: &AgentsPane, k: AgentKey) -> Vec<(Rect, f32)> {
    pane.view.drawn_glass.iter().filter(|(g, _, _)| *g == k).map(|(_, r, s)| (*r, *s)).collect()
}

pub(in crate::agents::view::tests) fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
}
