//! The terminal cursor, drawn every frame over a pane's cached shapes.
//!
//! Blinking or moving focus used to change the pane's [`FrameKey`](crate::render::FrameKey)
//! and rebuild every shape of the grid. Now the cached shapes leave out the cell under the
//! cursor, and [`cursor_shapes`] draws that one cell each frame: its own colors, or the
//! cursor's (a focused block inverts the cell, other shapes outline or underline it).
//! Leaving the cell out, rather than painting the cursor over it, keeps translucent
//! backgrounds exact: a quad over the cell would let the cell's own background show through.
//!
//! The cell is painted in two parts, as a cell of the cached shapes would be: its background
//! under every other shape of the pane (a neighbour's glyph that spills into the cell, such
//! as a wide prompt icon, stays on top of the cursor), and its glyph, decorations and cursor
//! outline over them. [`cursor_shapes`] returns the background first, and the pane paints it
//! before the cached shapes and the rest after.
//!
//! The cached list holds the cell as drawn when it was built, the same way round: its
//! background as the list's first shape and the rest as its last [`CursorCell::tail`] shapes
//! ([`CursorCell::body`] is what is left). A live pane draws only the body; copies of the
//! list (a closing pane's ghost, a pane hidden by zoom) keep it all, so they still show the
//! cursor.

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::CursorShape;
use egui::{Color32, Painter, Rect, Shape};

use crate::render::glyphs::GlyphCache;
use crate::render::{CellMetrics, CellPos, Layers};

/// What drawing the cell under the cursor takes, captured when the pane's shapes are built,
/// so the cursor can be drawn every frame without the terminal or a rebuild.
#[derive(Clone, Debug, PartialEq)]
pub struct CursorCell {
    /// Where the cell is on screen: line and column in the pane's grid, 1 or 2 columns wide.
    pub line: usize,
    pub col: usize,
    pub width: usize,
    /// The character (' ' for hidden cells), its combining marks and its style.
    pub c: char,
    pub zerowidth: Option<Vec<char>>,
    /// BOLD / ITALIC only, as `Layers::text` takes it.
    pub style: Flags,
    /// The cell's own flags (underlines, strikethrough) and whether it is in the hovered link.
    pub flags: Flags,
    pub in_link: bool,
    /// Its colors without the cursor: `(foreground, background)` as `CellStyler::colors` gives them.
    pub fg: Color32,
    pub bg: Option<Color32>,
    /// The block cursor's colors: text in the default background, on the cursor color.
    pub default_bg: Color32,
    pub cursor_color: Color32,
    pub shape: CursorShape,
    /// How many shapes at the end of the cached list are this cell (over the rest) as drawn
    /// at build time. Its background is the list's first shape.
    pub tail: usize,
}

impl CursorCell {
    /// The cached list `shapes` without this cell's own shapes: what a live pane draws, with
    /// [`cursor_shapes`] around it.
    pub fn body<'s>(&self, shapes: &'s [Shape]) -> &'s [Shape] {
        shapes.get(1..shapes.len().saturating_sub(self.tail)).unwrap_or_default()
    }
}

/// How the cursor looks this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorState {
    /// The pane and window have focus: a block cursor is solid, else hollow.
    pub focused: bool,
    /// Blink phase (always true for a cursor that doesn't blink).
    pub visible: bool,
}

/// The cursor's cell, with the cursor drawn as `state` says, in paint order. The first shape
/// is the cell's background (a mesh, maybe empty): paint it before the pane's cached shapes,
/// and the rest after them. `rect` is the pane's terminal rect, as `terminal_shapes` gets it.
pub fn cursor_shapes(
    painter: &Painter,
    glyphs: &mut GlyphCache,
    rect: Rect,
    m: CellMetrics,
    cell: &CursorCell,
    state: CursorState,
    bg_alpha: f32,
) -> Vec<Shape> {
    let shown = state.visible && cell.shape != CursorShape::Hidden;
    let block = shown && state.focused && cell.shape == CursorShape::Block;
    // A focused block inverts the cell.
    let (fg, bg) = if block { (cell.default_bg, Some(cell.cursor_color)) } else { (cell.fg, cell.bg) };

    let mut layers = Layers::scratch(painter, glyphs, rect, m);
    let at = CellPos { line: cell.line, col: cell.col, width: cell.width };
    layers.background(at, bg);
    let r = layers.cell_rect(cell.line, cell.col, cell.width);
    layers.decorations(r, cell.flags, cell.in_link, fg);
    layers.text(at, cell.c, cell.zerowidth.as_deref(), fg, cell.style);
    layers.flush_bg();
    if shown {
        layers.cursor(r, cell.shape, cell.cursor_color, state.focused);
    }
    layers.finish(bg_alpha)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::TermMode;
    use alacritty_terminal::term::cell::Cell;
    use alacritty_terminal::term::color::Colors;
    use alacritty_terminal::vte::ansi::{Color, Rgb};
    use egui::{LayerId, Pos2, Stroke, StrokeKind, Vec2};

    use super::*;
    use crate::config::Config;
    use crate::render::{PaintOptions, terminal_shapes};
    use crate::terminal::snapshot::{SnapCell, Snapshot};
    use alacritty_terminal::term::RenderableCursor;

    const M: CellMetrics = CellMetrics { width: 8.0, height: 16.0, baseline_offset: 0.0, font_size: 14.0, ppp: 1.0 };
    const RED: Color32 = Color32::from_rgb(200, 30, 30);

    /// A context with nex's fonts, after one pass so they are loaded.
    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &Config::default());
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    /// Runs `f` inside a frame with a painter and a fresh glyph cache.
    fn in_frame<R>(f: impl FnOnce(&Painter, &mut GlyphCache) -> R) -> R {
        let ctx = ctx();
        let (mut f, mut out) = (Some(f), None);
        let _ = ctx.run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let mut glyphs = GlyphCache::default();
            glyphs.begin_frame(ctx);
            out = Some((f.take().unwrap())(&painter, &mut glyphs));
        });
        out.unwrap()
    }

    fn cell(c: char, flags: Flags) -> Cell {
        Cell { c, flags, ..Default::default() }
    }

    /// 3 lines of 10 columns: "ab─c" on the first (a bold, b underlined, c on a red
    /// background), "x" at column 2 of the second, the third empty. The cursor is at
    /// (line, col).
    fn snapshot(shape: CursorShape, line: i32, col: usize) -> Snapshot {
        let mut red = cell('c', Flags::empty());
        red.bg = Color::Spec(Rgb { r: RED.r(), g: RED.g(), b: RED.b() });
        let cells = [
            (0, 0, cell('a', Flags::BOLD)),
            (0, 1, cell('b', Flags::UNDERLINE)),
            (0, 2, cell('─', Flags::empty())),
            (0, 3, red),
            (1, 2, cell('x', Flags::empty())),
        ];
        Snapshot {
            cells: cells.into_iter().map(|(l, c, cell)| SnapCell { cell, point: Point::new(Line(l), Column(c)) }).collect(),
            colors: Colors::default(),
            cursor: RenderableCursor { shape, point: Point::new(Line(line), Column(col)) },
            selection: None,
            mode: TermMode::SHOW_CURSOR,
            display_offset: 0,
            screen_lines: 3,
        }
    }

    const RECT_MIN: Pos2 = Pos2::new(20.0, 30.0);

    fn rect() -> Rect {
        Rect::from_min_size(RECT_MIN, Vec2::new(80.0, 48.0))
    }

    fn cell_rect(line: usize, col: usize) -> Rect {
        Rect::from_min_size(RECT_MIN + Vec2::new(col as f32 * M.width, line as f32 * M.height), Vec2::new(M.width, M.height))
    }

    fn opts(focused: bool, cursor_visible: bool) -> PaintOptions<'static> {
        PaintOptions { focused, cursor_visible, bg_alpha: 0.9, matches: &[], current_match: None, link: None }
    }

    fn build(snap: &Snapshot, focused: bool, visible: bool) -> (Vec<Shape>, Option<CursorCell>) {
        in_frame(|painter, glyphs| terminal_shapes(painter, rect(), snap, glyphs, &Config::default(), M, opts(focused, visible)))
    }

    fn overlay(cell: &CursorCell, state: CursorState) -> Vec<Shape> {
        in_frame(|painter, glyphs| cursor_shapes(painter, glyphs, rect(), M, cell, state, 0.9))
    }

    /// Whether any triangle of any mesh covers `p`.
    fn covers(shapes: &[Shape], p: Pos2) -> bool {
        shapes.iter().any(|s| {
            let Shape::Mesh(mesh) = s else { return false };
            mesh.indices.chunks(3).any(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize].pos);
                // The quads are axis-aligned: two triangles of a rectangle.
                let r = Rect::from_min_max(a.min(b).min(c), a.max(b).max(c));
                r.contains(p)
            })
        })
    }

    fn mesh(shapes: &[Shape], i: usize) -> &egui::Mesh {
        let Shape::Mesh(m) = &shapes[i] else { panic!("shape {i} is not a mesh") };
        m
    }

    #[test]
    fn the_cursor_cell_is_left_out_of_the_cache_and_kept_in_its_tail() {
        // On the red cell, which has a background, a glyph and (after it) neighbours.
        let snap = snapshot(CursorShape::Block, 0, 3);
        // One frame for both, so both draw glyphs from the same atlas.
        let (shapes, cell, again) = in_frame(|painter, glyphs| {
            let (shapes, cell) = terminal_shapes(painter, rect(), &snap, glyphs, &Config::default(), M, opts(true, true));
            let again = cursor_shapes(painter, glyphs, rect(), M, cell.as_ref().unwrap(), CursorState { focused: true, visible: true }, 0.9);
            (shapes, cell, again)
        });
        let cell = cell.expect("a cursor cell");
        assert_eq!((cell.line, cell.col, cell.width, cell.c), (0, 3, 1, 'c'));
        assert_eq!(cell.bg, Some(RED));
        assert_eq!(cell.shape, CursorShape::Block);
        assert!(cell.tail > 0 && cell.tail + 1 < shapes.len());

        let body = cell.body(&shapes);
        assert_eq!(body.len(), shapes.len() - cell.tail - 1);
        let center = cell_rect(0, 3).center();
        assert!(!covers(body, center), "something of the cursor's cell is still in the cached shapes");
        // Its neighbours are.
        assert!(covers(body, cell_rect(0, 0).center()));

        // Its background is first, under everything; the rest is last.
        assert_eq!(shapes[0], again[0]);
        assert!(covers(&shapes[..1], center));
        let tail = &shapes[shapes.len() - cell.tail..];
        assert_eq!(tail, &again[1..]);
        assert!(covers(tail, center), "its glyph");
    }

    /// A neighbour's glyph that spills into the cursor's cell (a wide prompt icon) is painted
    /// over the cursor's background, as it is over any cell's background.
    #[test]
    fn the_cursor_background_goes_under_the_neighbours_glyphs() {
        let snap = snapshot(CursorShape::Block, 1, 2);
        let (shapes, cell, own) = in_frame(|painter, glyphs| {
            let (shapes, cell) = terminal_shapes(painter, rect(), &snap, glyphs, &Config::default(), M, opts(true, true));
            let own = cursor_shapes(painter, glyphs, rect(), M, cell.as_ref().unwrap(), CursorState { focused: true, visible: true }, 0.9);
            (shapes, cell.unwrap(), own)
        });
        let r = cell_rect(1, 2);
        // The block's background is the first shape: the cell's own background quad.
        let bg = mesh(&own, 0);
        assert!(!bg.is_empty() && bg.vertices.iter().all(|v| v.color == cell.cursor_color.gamma_multiply(0.9)));
        assert!(covers(&own[..1], r.center()));
        assert!(!covers(&own[1..], r.center()) || mesh(&own, 1).vertices.iter().all(|v| v.color == cell.default_bg));
        // And the body starts with the pane's backgrounds, then its glyphs: all after it.
        let body = cell.body(&shapes);
        assert!(matches!(&body[0], Shape::Mesh(_)) && matches!(&body[1], Shape::Mesh(_)));
        assert_eq!(&shapes[1..1 + body.len()], body);
    }

    #[test]
    fn a_focused_block_is_the_cell_inverted() {
        let snap = snapshot(CursorShape::Block, 1, 2);
        let (_, cell) = build(&snap, true, true);
        let cell = cell.unwrap();
        assert_eq!(cell.c, 'x');
        let shapes = overlay(&cell, CursorState { focused: true, visible: true });
        let r = cell_rect(1, 2);

        let bg = mesh(&shapes, 0);
        let expected = cell.cursor_color.gamma_multiply(0.9_f32.max(0.85));
        assert_eq!(bg.vertices.len(), 4);
        assert!(bg.vertices.iter().all(|v| v.color == expected));
        let bounds = Rect::from_points(&bg.vertices.iter().map(|v| v.pos).collect::<Vec<_>>());
        assert_eq!(bounds, r);

        let glyph = mesh(&shapes, 1);
        assert_eq!(glyph.vertices.len(), 4);
        assert!(glyph.vertices.iter().all(|v| v.color == cell.default_bg));
        // Nothing else: no outline, no underline.
        assert!(shapes[2..].iter().all(|s| matches!(s, Shape::Mesh(m) if m.is_empty())), "{:?}", &shapes[2..]);
    }

    #[test]
    fn blinked_off_is_the_plain_cell() {
        // The red cell: its own background and glyph, whatever the cursor does.
        let snap = snapshot(CursorShape::Block, 0, 3);
        let (_, cell) = build(&snap, true, true);
        let cell = cell.unwrap();
        let off = overlay(&cell, CursorState { focused: true, visible: false });
        let plain = overlay(&CursorCell { shape: CursorShape::Hidden, ..cell.clone() }, CursorState { focused: true, visible: true });
        assert_eq!(off, plain);
        let bg = mesh(&off, 0);
        assert!(bg.vertices.iter().all(|v| v.color == RED.gamma_multiply(0.9_f32.max(0.85))));
        assert!(mesh(&off, 1).vertices.iter().all(|v| v.color == cell.fg));

        // And an underlined cell keeps its underline.
        let (_, under) = build(&snapshot(CursorShape::Beam, 0, 1), true, true);
        let off = overlay(&under.unwrap(), CursorState { focused: false, visible: false });
        assert!(off.iter().any(|s| matches!(s, Shape::LineSegment { .. })), "{off:?}");
        assert!(!off.iter().any(|s| matches!(s, Shape::Rect(_))));
    }

    #[test]
    fn unfocused_and_other_styles_draw_as_before() {
        let thickness = (M.width * 0.12).clamp(1.5, 3.0);
        let cases = [
            (CursorShape::Block, false),
            (CursorShape::HollowBlock, true),
            (CursorShape::HollowBlock, false),
            (CursorShape::Beam, true),
            (CursorShape::Beam, false),
            (CursorShape::Underline, true),
            (CursorShape::Underline, false),
        ];
        for (shape, focused) in cases {
            let (_, cell) = build(&snapshot(shape, 1, 2), focused, true);
            let cell = cell.unwrap();
            let shapes = overlay(&cell, CursorState { focused, visible: true });
            let r = cell_rect(1, 2);
            let color = cell.cursor_color;
            let expected = match shape {
                CursorShape::Block | CursorShape::HollowBlock => {
                    Shape::rect_stroke(r.shrink(0.5), 1.0, Stroke::new(1.0_f32, color), StrokeKind::Inside)
                }
                CursorShape::Beam => Shape::rect_filled(Rect::from_min_size(r.min, Vec2::new(thickness, r.height())), 0.0, color),
                CursorShape::Underline => Shape::rect_filled(Rect::from_min_max(Pos2::new(r.left(), r.bottom() - thickness), r.max), 0.0, color),
                CursorShape::Hidden => unreachable!(),
            };
            assert_eq!(shapes.last(), Some(&expected), "{shape:?} focused={focused}");
            // The cell keeps its own colors.
            assert!(mesh(&shapes, 0).is_empty(), "{shape:?} focused={focused}");
            assert!(mesh(&shapes, 1).vertices.iter().all(|v| v.color == cell.fg));
        }
    }

    #[test]
    fn hidden_and_scrolled_back_have_no_cursor_cell() {
        let center = cell_rect(0, 3).center();
        let mut cases = Vec::new();
        let mut no_show = snapshot(CursorShape::Block, 0, 3);
        no_show.mode = TermMode::empty();
        cases.push(no_show);
        let mut scrolled = snapshot(CursorShape::Block, 0, 3);
        scrolled.display_offset = 1;
        // Cells keep their on-screen place: line = point.line + offset.
        for c in &mut scrolled.cells {
            c.point.line.0 -= 1;
        }
        cases.push(scrolled);
        cases.push(snapshot(CursorShape::Hidden, 0, 3));
        for snap in cases {
            let (shapes, cell) = build(&snap, true, true);
            assert!(cell.is_none());
            assert!(covers(&shapes, center), "the cell is left out although there is no cursor");
        }
    }

    #[test]
    fn a_cursor_on_a_wide_chars_spacer_is_a_blank_cell() {
        // Column 4 is where a wide character's spacer would be: no snapshot cell there.
        let (shapes, cell) = build(&snapshot(CursorShape::Beam, 2, 4), true, true);
        let cell = cell.unwrap();
        assert_eq!((cell.c, cell.width, cell.bg, cell.zerowidth.clone()), (' ', 1, None, None));
        let state = CursorState { focused: true, visible: true };
        let own = overlay(&cell, state);
        assert_eq!(shapes[0], own[0]);
        assert_eq!(shapes[shapes.len() - cell.tail..], own[1..]);
    }

    /// What a blink used to cost (a full build) against what it costs now (the overlay).
    #[test]
    #[ignore = "measures; run with --release -- --ignored --nocapture"]
    fn measure_blink() {
        let (cols, lines) = (240, 70);
        let mut snap = snapshot(CursorShape::Block, 10, 20);
        snap.screen_lines = lines;
        snap.cells = (0..lines)
            .flat_map(|l| (0..cols).map(move |c| (l, c)))
            .map(|(l, c)| SnapCell {
                cell: cell(char::from(b'a' + ((l + c) % 26) as u8), if c % 17 == 0 { Flags::BOLD } else { Flags::empty() }),
                point: Point::new(Line(l as i32), Column(c)),
            })
            .collect();
        let rect = Rect::from_min_size(RECT_MIN, Vec2::new(cols as f32 * M.width, lines as f32 * M.height));
        let cfg = Config::default();
        in_frame(|painter, glyphs| {
            const N: u32 = 200;
            let (_, cell) = terminal_shapes(painter, rect, &snap, glyphs, &cfg, M, opts(true, true));
            let cell = cell.unwrap();
            let t = Instant::now();
            for _ in 0..N {
                std::hint::black_box(terminal_shapes(painter, rect, &snap, glyphs, &cfg, M, opts(true, true)));
            }
            let build = t.elapsed();
            let t = Instant::now();
            for _ in 0..N {
                std::hint::black_box(cursor_shapes(painter, glyphs, rect, M, &cell, CursorState { focused: true, visible: true }, 0.9));
            }
            let overlay = t.elapsed();
            eprintln!("terminal_shapes {N}x: {build:?} total, {:?} each", build / N);
            eprintln!("cursor_shapes   {N}x: {overlay:?} total, {:?} each", overlay / N);
        });
    }
}
