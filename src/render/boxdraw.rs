//! Procedurally drawn box-drawing, block and Powerline glyphs.
//!
//! Font glyphs for these rarely line up across cells (especially with extra line spacing),
//! leaving gaps in TUI borders. Like Ghostty, we draw them as geometry filling the cell exactly.
//! Straight lines and blocks come out as axis-aligned rects, which the caller puts into the
//! pane's mesh; only curves and Powerline paths are egui shapes.

use egui::epaint::{PathShape, QuadraticBezierShape};
use egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2};

/// Line weight per arm: 0 none, 1 light, 2 heavy, 3 double.
type Arms = [u8; 4]; // left, right, up, down

fn arms(c: char) -> Option<(Arms, bool /* dashed */)> {
    let a = match c {
        '─' => [1, 1, 0, 0],
        '━' => [2, 2, 0, 0],
        '│' => [0, 0, 1, 1],
        '┃' => [0, 0, 2, 2],
        '┌' => [0, 1, 0, 1],
        '┐' => [1, 0, 0, 1],
        '└' => [0, 1, 1, 0],
        '┘' => [1, 0, 1, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '┏' => [0, 2, 0, 2],
        '┓' => [2, 0, 0, 2],
        '┗' => [0, 2, 2, 0],
        '┛' => [2, 0, 2, 0],
        '┣' => [0, 2, 2, 2],
        '┫' => [2, 0, 2, 2],
        '┳' => [2, 2, 0, 2],
        '┻' => [2, 2, 2, 0],
        '╋' => [2, 2, 2, 2],
        '═' => [3, 3, 0, 0],
        '║' => [0, 0, 3, 3],
        '╔' => [0, 3, 0, 3],
        '╗' => [3, 0, 0, 3],
        '╚' => [0, 3, 3, 0],
        '╝' => [3, 0, 3, 0],
        '╠' => [0, 3, 3, 3],
        '╣' => [3, 0, 3, 3],
        '╦' => [3, 3, 0, 3],
        '╩' => [3, 3, 3, 0],
        '╬' => [3, 3, 3, 3],
        '╴' => [1, 0, 0, 0],
        '╵' => [0, 0, 1, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 0, 1],
        '╸' => [2, 0, 0, 0],
        '╹' => [0, 0, 2, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 0, 2],
        '┄' | '┈' | '╌' => return Some(([1, 1, 0, 0], true)),
        '┅' | '┉' | '╍' => return Some(([2, 2, 0, 0], true)),
        '┆' | '┊' | '╎' => return Some(([0, 0, 1, 1], true)),
        '┇' | '┋' | '╏' => return Some(([0, 0, 2, 2], true)),
        _ => return None,
    };
    Some((a, false))
}

/// One glyph as data: what [`paint`] draws for a character.
#[derive(Clone, Copy)]
enum Spec {
    /// Straight lines from the center to the cell's edges; dashed ones are split into dashes.
    Lines { arms: Arms, dashed: bool },
    /// A rounded corner: a quadratic curve from one edge's middle to another's, bending at
    /// the cell's center.
    Arc { from: Anchor, to: Anchor },
    /// A rectangle given as fractions of the cell (x0, y0, x1, y1), drawn with `alpha`
    /// applied to the color (1.0 draws it as is).
    Fill { rect: [f32; 4], alpha: f32 },
    /// The quarter blocks: upper-left, upper-right, lower-left, lower-right.
    Quadrants([bool; 4]),
    /// A braille pattern: bit `i` is dot `i + 1` of U+2800 + bits.
    Braille(u8),
    /// A Powerline separator: pointing right (U+E0B0, U+E0B1) or left (U+E0B2, U+E0B3),
    /// as a filled triangle or an outline.
    Powerline { right: bool, filled: bool },
}

/// The middle of one edge of the cell, snapped like the lines: the horizontal anchors sit on
/// the horizontal center line, the vertical ones on the vertical one.
#[derive(Clone, Copy)]
enum Anchor {
    Left,
    Right,
    Top,
    Bottom,
}

/// What to draw for `c`, or `None` if it isn't one of ours.
fn spec(c: char) -> Option<Spec> {
    if let Some((arms, dashed)) = arms(c) {
        return Some(Spec::Lines { arms, dashed });
    }
    let fill = |rect: [f32; 4]| Spec::Fill { rect, alpha: 1.0 };
    let shade = |alpha: f32| Spec::Fill { rect: [0.0, 0.0, 1.0, 1.0], alpha };
    Some(match c {
        '╭' => Spec::Arc { from: Anchor::Right, to: Anchor::Bottom },
        '╮' => Spec::Arc { from: Anchor::Left, to: Anchor::Bottom },
        '╯' => Spec::Arc { from: Anchor::Left, to: Anchor::Top },
        '╰' => Spec::Arc { from: Anchor::Right, to: Anchor::Top },
        '█' => fill([0.0, 0.0, 1.0, 1.0]),
        '▀' => fill([0.0, 0.0, 1.0, 0.5]),
        '▔' => fill([0.0, 0.0, 1.0, 0.125]),
        '▕' => fill([0.875, 0.0, 1.0, 1.0]),
        '▐' => fill([0.5, 0.0, 1.0, 1.0]),
        // Lower one-eighth .. seven-eighths.
        '▁'..='▇' => {
            let n = (c as u32 - '▁' as u32 + 1) as f32 / 8.0;
            fill([0.0, 1.0 - n, 1.0, 1.0])
        }
        // Left seven-eighths .. one-eighth.
        '▉'..='▏' => {
            let n = (8 - (c as u32 - '▉' as u32 + 1)) as f32 / 8.0;
            fill([0.0, 0.0, n, 1.0])
        }
        '░' => shade(0.25),
        '▒' => shade(0.5),
        '▓' => shade(0.75),
        // Quadrants: bits = upper-left, upper-right, lower-left, lower-right.
        '▖' => Spec::Quadrants([false, false, true, false]),
        '▗' => Spec::Quadrants([false, false, false, true]),
        '▘' => Spec::Quadrants([true, false, false, false]),
        '▝' => Spec::Quadrants([false, true, false, false]),
        '▙' => Spec::Quadrants([true, false, true, true]),
        '▚' => Spec::Quadrants([true, false, false, true]),
        '▛' => Spec::Quadrants([true, true, true, false]),
        '▜' => Spec::Quadrants([true, true, false, true]),
        '▞' => Spec::Quadrants([false, true, true, false]),
        '▟' => Spec::Quadrants([false, true, true, true]),
        // Braille patterns (used for graphs by btop, gping, etc.): 2×4 dots. U+2800 is the
        // blank pattern: ours, but nothing to draw.
        '\u{2800}'..='\u{28FF}' => Spec::Braille((c as u32 - 0x2800) as u8),
        '\u{E0B0}' => Spec::Powerline { right: true, filled: true },
        '\u{E0B1}' => Spec::Powerline { right: true, filled: false },
        '\u{E0B2}' => Spec::Powerline { right: false, filled: true },
        '\u{E0B3}' => Spec::Powerline { right: false, filled: false },
        _ => return None,
    })
}

/// Draw `c` into `cell` if it's a glyph we render procedurally. Returns false otherwise.
/// Filled axis-aligned rects go to `rects`; curves and Powerline paths to `out`.
pub fn draw(c: char, cell: Rect, color: Color32, ppp: f32, rects: &mut Vec<(Rect, Color32)>, out: &mut Vec<Shape>) -> bool {
    let Some(spec) = spec(c) else { return false };
    paint(spec, cell, color, ppp, rects, out);
    true
}

fn paint(spec: Spec, cell: Rect, color: Color32, ppp: f32, rects: &mut Vec<(Rect, Color32)>, out: &mut Vec<Shape>) {
    let snap = |v: f32| (v * ppp).round() / ppp;
    let px = 1.0 / ppp;
    let light = (snap(cell.width() / 9.0)).max(px);
    let heavy = light * 2.0;
    let cx = snap(cell.center().x - light / 2.0) + light / 2.0;
    let cy = snap(cell.center().y - light / 2.0) + light / 2.0;
    let frac = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(
            Pos2::new(snap(cell.left() + cell.width() * x0), snap(cell.top() + cell.height() * y0)),
            Pos2::new(snap(cell.left() + cell.width() * x1), snap(cell.top() + cell.height() * y1)),
        )
    };

    match spec {
        Spec::Lines { arms: [l, r, u, d], dashed } => {
            let thick = |w: u8| if w == 2 { heavy } else { light };
            // Horizontal arms.
            for (w, x0, x1) in [(l, cell.left(), cx), (r, cx, cell.right())] {
                if w == 0 {
                    continue;
                }
                // Extend into the center so corners join cleanly.
                let ext = thick(u.max(d).min(2)) / 2.0;
                let (x0, x1) = if x0 < cx { (x0, x1 + ext) } else { (x0 - ext, x1) };
                let offsets: &[f32] = if w == 3 { &[-light, light] } else { &[0.0] };
                for off in offsets {
                    let t = thick(w);
                    let rect = Rect::from_min_max(Pos2::new(x0, cy + off - t / 2.0), Pos2::new(x1, cy + off + t / 2.0));
                    push_line(rects, rect, color, dashed, true);
                }
            }
            // Vertical arms.
            for (w, y0, y1) in [(u, cell.top(), cy), (d, cy, cell.bottom())] {
                if w == 0 {
                    continue;
                }
                let ext = thick(l.max(r).min(2)) / 2.0;
                let (y0, y1) = if y0 < cy { (y0, y1 + ext) } else { (y0 - ext, y1) };
                let offsets: &[f32] = if w == 3 { &[-light, light] } else { &[0.0] };
                for off in offsets {
                    let t = thick(w);
                    let rect = Rect::from_min_max(Pos2::new(cx + off - t / 2.0, y0), Pos2::new(cx + off + t / 2.0, y1));
                    push_line(rects, rect, color, dashed, false);
                }
            }
        }
        Spec::Arc { from, to } => {
            let point = |a: Anchor| match a {
                Anchor::Left => Pos2::new(cell.left(), cy),
                Anchor::Right => Pos2::new(cell.right(), cy),
                Anchor::Top => Pos2::new(cx, cell.top()),
                Anchor::Bottom => Pos2::new(cx, cell.bottom()),
            };
            let center = Pos2::new(cx, cy);
            out.push(Shape::QuadraticBezier(QuadraticBezierShape::from_points_stroke(
                [point(from), center, point(to)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(light, color),
            )));
        }
        Spec::Fill { rect: [x0, y0, x1, y1], alpha } => {
            let col = if alpha == 1.0 { color } else { color.gamma_multiply(alpha) };
            rects.push((frac(x0, y0, x1, y1), col));
        }
        Spec::Quadrants(bits) => {
            let quads = [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)];
            for (on, (x, y)) in bits.into_iter().zip(quads) {
                if on {
                    rects.push((frac(x, y, x + 0.5, y + 0.5), color));
                }
            }
        }
        Spec::Braille(bits) => {
            // Unicode dot numbering → (column, row) for bits 0..8.
            const DOTS: [(f32, f32); 8] = [(0., 0.), (0., 1.), (0., 2.), (1., 0.), (1., 1.), (1., 2.), (0., 3.), (1., 3.)];
            let size = snap((cell.width() / 4.0).min(cell.height() / 8.0) * 1.15).max(px);
            for (i, (col, row)) in DOTS.iter().enumerate() {
                if bits & (1 << i) != 0 {
                    let center = Pos2::new(cell.left() + cell.width() * (0.25 + 0.5 * col), cell.top() + cell.height() * (0.125 + 0.25 * row));
                    let min = Pos2::new(snap(center.x - size / 2.0), snap(center.y - size / 2.0));
                    rects.push((Rect::from_min_size(min, Vec2::splat(size)), color));
                }
            }
        }
        Spec::Powerline { right, filled } => {
            let pts = if right {
                vec![cell.left_top(), Pos2::new(cell.right(), cell.center().y), cell.left_bottom()]
            } else {
                vec![cell.right_top(), Pos2::new(cell.left(), cell.center().y), cell.right_bottom()]
            };
            out.push(if filled {
                Shape::Path(PathShape::convex_polygon(pts, color, Stroke::NONE))
            } else {
                Shape::line(pts, Stroke::new(light, color))
            });
        }
    }
}

fn push_line(rects: &mut Vec<(Rect, Color32)>, rect: Rect, color: Color32, dashed: bool, horizontal: bool) {
    if !dashed {
        rects.push((rect, color));
        return;
    }
    // Two dashes per cell with gaps at the ends so adjacent cells form an even pattern.
    let len = if horizontal { rect.width() } else { rect.height() };
    let dash = len / 4.0;
    for i in 0..2 {
        let start = dash * 0.5 + i as f32 * dash * 2.0;
        let r = if horizontal {
            Rect::from_min_size(rect.min + Vec2::new(start, 0.0), Vec2::new(dash, rect.height()))
        } else {
            Rect::from_min_size(rect.min + Vec2::new(0.0, start), Vec2::new(rect.width(), dash))
        };
        rects.push((r, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The code as it was before the table rewrite: the reference the new one must match.
    /// Draw `c` into `cell` if it's a glyph we render procedurally. Returns false otherwise.
    /// Filled axis-aligned rects go to `rects`; curves and Powerline paths to `out`.
    fn old_draw(c: char, cell: Rect, color: Color32, ppp: f32, rects: &mut Vec<(Rect, Color32)>, out: &mut Vec<Shape>) -> bool {
        let snap = |v: f32| (v * ppp).round() / ppp;
        let px = 1.0 / ppp;
        let light = (snap(cell.width() / 9.0)).max(px);
        let heavy = light * 2.0;
        let cx = snap(cell.center().x - light / 2.0) + light / 2.0;
        let cy = snap(cell.center().y - light / 2.0) + light / 2.0;

        if let Some((a, dashed)) = arms(c) {
            let [l, r, u, d] = a;
            let thick = |w: u8| if w == 2 { heavy } else { light };
            // Horizontal arms.
            for (w, x0, x1) in [(l, cell.left(), cx), (r, cx, cell.right())] {
                if w == 0 {
                    continue;
                }
                // Extend into the center so corners join cleanly.
                let ext = thick(u.max(d).min(2)) / 2.0;
                let (x0, x1) = if x0 < cx { (x0, x1 + ext) } else { (x0 - ext, x1) };
                let offsets: &[f32] = if w == 3 { &[-light, light] } else { &[0.0] };
                for off in offsets {
                    let t = thick(w);
                    let rect = Rect::from_min_max(Pos2::new(x0, cy + off - t / 2.0), Pos2::new(x1, cy + off + t / 2.0));
                    old_push_line(rects, rect, color, dashed, true);
                }
            }
            // Vertical arms.
            for (w, y0, y1) in [(u, cell.top(), cy), (d, cy, cell.bottom())] {
                if w == 0 {
                    continue;
                }
                let ext = thick(l.max(r).min(2)) / 2.0;
                let (y0, y1) = if y0 < cy { (y0, y1 + ext) } else { (y0 - ext, y1) };
                let offsets: &[f32] = if w == 3 { &[-light, light] } else { &[0.0] };
                for off in offsets {
                    let t = thick(w);
                    let rect = Rect::from_min_max(Pos2::new(cx + off - t / 2.0, y0), Pos2::new(cx + off + t / 2.0, y1));
                    old_push_line(rects, rect, color, dashed, false);
                }
            }
            return true;
        }

        // Rounded corners.
        let center = Pos2::new(cx, cy);
        let rounded = match c {
            '╭' => Some((Pos2::new(cell.right(), cy), Pos2::new(cx, cell.bottom()))),
            '╮' => Some((Pos2::new(cell.left(), cy), Pos2::new(cx, cell.bottom()))),
            '╯' => Some((Pos2::new(cell.left(), cy), Pos2::new(cx, cell.top()))),
            '╰' => Some((Pos2::new(cell.right(), cy), Pos2::new(cx, cell.top()))),
            _ => None,
        };
        if let Some((a, b)) = rounded {
            out.push(Shape::QuadraticBezier(QuadraticBezierShape::from_points_stroke(
                [a, center, b],
                false,
                Color32::TRANSPARENT,
                Stroke::new(light, color),
            )));
            return true;
        }

        // Block elements.
        let frac = |x0: f32, y0: f32, x1: f32, y1: f32| {
            Rect::from_min_max(
                Pos2::new(snap(cell.left() + cell.width() * x0), snap(cell.top() + cell.height() * y0)),
                Pos2::new(snap(cell.left() + cell.width() * x1), snap(cell.top() + cell.height() * y1)),
            )
        };
        let fill = |rects: &mut Vec<(Rect, Color32)>, r: Rect, col: Color32| rects.push((r, col));
        match c {
            '█' => fill(rects, frac(0.0, 0.0, 1.0, 1.0), color),
            '▀' => fill(rects, frac(0.0, 0.0, 1.0, 0.5), color),
            '▔' => fill(rects, frac(0.0, 0.0, 1.0, 0.125), color),
            '▕' => fill(rects, frac(0.875, 0.0, 1.0, 1.0), color),
            '▐' => fill(rects, frac(0.5, 0.0, 1.0, 1.0), color),
            '▁'..='▇' => {
                // Lower one-eighth .. seven-eighths.
                let n = (c as u32 - '▁' as u32 + 1) as f32 / 8.0;
                fill(rects, frac(0.0, 1.0 - n, 1.0, 1.0), color);
            }
            '▉'..='▏' => {
                // Left seven-eighths .. one-eighth.
                let n = (8 - (c as u32 - '▉' as u32 + 1)) as f32 / 8.0;
                fill(rects, frac(0.0, 0.0, n, 1.0), color);
            }
            '░' => fill(rects, frac(0.0, 0.0, 1.0, 1.0), color.gamma_multiply(0.25)),
            '▒' => fill(rects, frac(0.0, 0.0, 1.0, 1.0), color.gamma_multiply(0.5)),
            '▓' => fill(rects, frac(0.0, 0.0, 1.0, 1.0), color.gamma_multiply(0.75)),
            '▖' | '▗' | '▘' | '▙' | '▚' | '▛' | '▜' | '▝' | '▞' | '▟' => {
                // Quadrants: bits = upper-left, upper-right, lower-left, lower-right.
                let bits: [bool; 4] = match c {
                    '▖' => [false, false, true, false],
                    '▗' => [false, false, false, true],
                    '▘' => [true, false, false, false],
                    '▝' => [false, true, false, false],
                    '▙' => [true, false, true, true],
                    '▚' => [true, false, false, true],
                    '▛' => [true, true, true, false],
                    '▜' => [true, true, false, true],
                    '▞' => [false, true, true, false],
                    _ => [false, true, true, true], // ▟
                };
                let quads = [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)];
                for (on, (x, y)) in bits.into_iter().zip(quads) {
                    if on {
                        fill(rects, frac(x, y, x + 0.5, y + 0.5), color);
                    }
                }
            }
            // Braille patterns (used for graphs by btop, gping, etc.): 2×4 dots.
            '\u{2801}'..='\u{28FF}' => {
                let bits = c as u32 - 0x2800;
                // Unicode dot numbering → (column, row) for bits 0..8.
                const DOTS: [(f32, f32); 8] = [(0., 0.), (0., 1.), (0., 2.), (1., 0.), (1., 1.), (1., 2.), (0., 3.), (1., 3.)];
                let size = snap((cell.width() / 4.0).min(cell.height() / 8.0) * 1.15).max(px);
                for (i, (col, row)) in DOTS.iter().enumerate() {
                    if bits & (1 << i) != 0 {
                        let center = Pos2::new(cell.left() + cell.width() * (0.25 + 0.5 * col), cell.top() + cell.height() * (0.125 + 0.25 * row));
                        let min = Pos2::new(snap(center.x - size / 2.0), snap(center.y - size / 2.0));
                        fill(rects, Rect::from_min_size(min, Vec2::splat(size)), color);
                    }
                }
            }
            '\u{2800}' => {} // blank braille
            // Powerline separators.
            '\u{E0B0}' | '\u{E0B2}' => {
                let pts = if c == '\u{E0B0}' {
                    vec![cell.left_top(), Pos2::new(cell.right(), cell.center().y), cell.left_bottom()]
                } else {
                    vec![cell.right_top(), Pos2::new(cell.left(), cell.center().y), cell.right_bottom()]
                };
                out.push(Shape::Path(PathShape::convex_polygon(pts, color, Stroke::NONE)));
            }
            '\u{E0B1}' | '\u{E0B3}' => {
                let pts = if c == '\u{E0B1}' {
                    vec![cell.left_top(), Pos2::new(cell.right(), cell.center().y), cell.left_bottom()]
                } else {
                    vec![cell.right_top(), Pos2::new(cell.left(), cell.center().y), cell.right_bottom()]
                };
                out.push(Shape::line(pts, Stroke::new(light, color)));
            }
            _ => return false,
        }
        true
    }

    fn old_push_line(rects: &mut Vec<(Rect, Color32)>, rect: Rect, color: Color32, dashed: bool, horizontal: bool) {
        if !dashed {
            rects.push((rect, color));
            return;
        }
        // Two dashes per cell with gaps at the ends so adjacent cells form an even pattern.
        let len = if horizontal { rect.width() } else { rect.height() };
        let dash = len / 4.0;
        for i in 0..2 {
            let start = dash * 0.5 + i as f32 * dash * 2.0;
            let r = if horizontal {
                Rect::from_min_size(rect.min + Vec2::new(start, 0.0), Vec2::new(dash, rect.height()))
            } else {
                Rect::from_min_size(rect.min + Vec2::new(0.0, start), Vec2::new(rect.width(), dash))
            };
            rects.push((r, color));
        }
    }

    const CELLS: [(f32, f32, f32, f32); 3] = [(0.0, 0.0, 8.0, 17.0), (3.3, 101.7, 7.5, 16.25), (120.0, 40.0, 9.6, 20.4)];

    #[test]
    fn draws_exactly_as_before() {
        let chars = ('\u{2500}'..='\u{259F}').chain('\u{2800}'..='\u{28FF}').chain('\u{E0B0}'..='\u{E0B3}');
        let colors = [Color32::WHITE, Color32::from_rgba_unmultiplied(10, 200, 30, 128)];
        for c in chars {
            for (x, y, w, h) in CELLS {
                let cell = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
                for ppp in [1.0, 1.25, 1.5, 2.0, 3.0] {
                    for color in colors {
                        let (mut old_rects, mut old_out) = (Vec::new(), Vec::new());
                        let (mut new_rects, mut new_out) = (Vec::new(), Vec::new());
                        let was = old_draw(c, cell, color, ppp, &mut old_rects, &mut old_out);
                        let is = draw(c, cell, color, ppp, &mut new_rects, &mut new_out);
                        assert_eq!(was, is, "{c:?} U+{:04X}", c as u32);
                        assert_eq!(old_rects, new_rects, "{c:?} U+{:04X} rects", c as u32);
                        assert_eq!(old_out, new_out, "{c:?} U+{:04X} shapes", c as u32);
                    }
                }
            }
        }
    }

    fn cell() -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(8.0, 17.0))
    }

    #[test]
    fn unknown_chars_draw_nothing() {
        for c in ['a', ' ', '€', '\u{2600}'] {
            let (mut rects, mut out) = (Vec::new(), Vec::new());
            assert!(!draw(c, cell(), Color32::WHITE, 1.0, &mut rects, &mut out), "{c:?}");
            assert!(rects.is_empty() && out.is_empty(), "{c:?}");
        }
    }

    #[test]
    fn curves_and_powerline_stay_shapes() {
        let (mut rects, mut out) = (Vec::new(), Vec::new());
        assert!(draw('╭', cell(), Color32::WHITE, 1.0, &mut rects, &mut out));
        assert!(rects.is_empty());
        assert!(matches!(out.as_slice(), [Shape::QuadraticBezier(_)]));

        let (mut rects, mut out) = (Vec::new(), Vec::new());
        assert!(draw('\u{E0B0}', cell(), Color32::WHITE, 1.0, &mut rects, &mut out));
        assert!(rects.is_empty());
        assert!(matches!(out.as_slice(), [Shape::Path(_)]));

        let (mut rects, mut out) = (Vec::new(), Vec::new());
        assert!(draw('\u{E0B1}', cell(), Color32::WHITE, 1.0, &mut rects, &mut out));
        assert!(rects.is_empty());
        assert_eq!(out.len(), 1);

        let (mut rects, mut out) = (Vec::new(), Vec::new());
        assert!(draw('─', cell(), Color32::WHITE, 1.0, &mut rects, &mut out));
        assert!(!rects.is_empty() && out.is_empty());
    }
}
