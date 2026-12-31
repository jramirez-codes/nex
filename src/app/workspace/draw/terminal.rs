//! A terminal pane: sizes its terminal to the slot, paints its cached shapes and cursor,
//! and over them the search field and the scrollback badge.

use std::time::Duration;

use alacritty_terminal::selection::SelectionRange;
use egui::emath::TSTransform;
use egui::{Color32, FontId, Painter, Pos2, Rect, Ui, Vec2};

use crate::app::App;
use crate::app::workspace::draw::frame::BLINK_INTERVAL;
use crate::app::workspace::draw::metrics::cell_px;
use crate::app::workspace::draw::pane::{CARD_BORDER, pane_painter};
use crate::app::workspace::draw::{FrameLayout, PaneView};
use crate::pane::PaneId;
use crate::render::cursor::CursorState;
use crate::render::{self, CellMetrics, FrameKey, PaintOptions};
use crate::terminal::search::Search;
use crate::terminal::{GridSize, Terminal};
use crate::ui::search_bar::{SearchField, search_bar};
use crate::ui::theme::Theme;

/// How long a pane's border flashes after the terminal bell.
const BELL_FLASH: Duration = Duration::from_millis(200);
/// The palette entry it flashes in (yellow).
const BELL_COLOR: usize = 3;
/// The text size of the scrollback badge.
const BADGE_FONT: f32 = 11.0;
/// How far left of the card's right edge the badge's box starts, past its text's width (the
/// text itself starts half of [`BADGE_PADDING`] further in).
const BADGE_INSET: f32 = 22.0;
/// How far below the content's top the badge sits.
const BADGE_TOP: f32 = 6.0;
/// The room around the badge's text, both sides together.
const BADGE_PADDING: Vec2 = Vec2::new(12.0, 6.0);
/// The badge's corner radius.
const BADGE_ROUNDING: u8 = 6;
/// How dark the badge's box is (alpha of black).
const BADGE_ALPHA: u8 = 140;

/// Where a terminal pane's content goes, and the cell size it is laid out with.
struct Placement {
    /// In the pane's slot: what the terminal is sized and (but for `easing`) hit-tested against.
    term_rect: Rect,
    /// In the card where it is drawn.
    card_term: Rect,
    m: CellMetrics,
    /// How many of its top rows are out of view above the card's content area.
    rows_above: usize,
    /// A pinned card easing to its place, its content clipped by it rather than scaled.
    easing: bool,
}

impl App {
    /// A terminal pane. Returns whether it shows something blinking: its cursor, or the
    /// search field's caret.
    pub(super) fn terminal_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        let ctx = ui.ctx().clone();
        let painter = &pane_painter(ui, pane);
        let id = pane.id;
        let content_top = self.terminal_frame(ui, pane, theme);

        let Some((at, typing)) = self.size_terminal(&ctx, pane) else { return false };
        let Placement { term_rect, m, .. } = at;
        let Some(t) = self.panes.terminal_mut(id) else { return false };

        let (search, offset, selection, blinking) = read_terminal(t, &mut self.input.search, id);
        let link = self.input.hover_link.as_ref().filter(|(pid, _)| *pid == id).map(|(_, l)| &l.range);
        let window_focused = ctx.input(|i| i.focused);
        // What blinks: the focused pane's cursor, if its style says so, and the search field's
        // caret, both only in a focused window. Whatever doesn't blink is shown steadily, as
        // no frame is scheduled to bring it back.
        let cursor_blinks = cursor_blinks(pane.focused, window_focused, blinking);
        let caret_blinks = search.is_some() && window_focused;
        let opts = PaintOptions {
            focused: pane.focused && window_focused,
            cursor_visible: !cursor_blinks || typing || blink_on,
            bg_alpha: self.cfg.background_opacity,
            matches: search.map(|s| s.matches.as_slice()).unwrap_or_default(),
            current_match: search.and_then(|s| s.current()),
            link,
        };
        let key = FrameKey {
            generation: t.generation,
            display_offset: offset,
            selection,
            rect: term_rect,
            metrics: m,
            bg_alpha: opts.bg_alpha,
            search: search.map(|s| (s.results_generation(), s.index)),
            link: link.cloned(),
            glyph_epoch: self.frame.glyphs.epoch(),
        };
        let (focused, visible, bg_alpha) = (opts.focused, opts.cursor_visible, opts.bg_alpha);
        // Set only when the shapes are rebuilt; otherwise the cell kept from then is still right,
        // as all it depends on is in the key or the terminal's generation.
        let mut built = None;
        let (glyphs, cfg) = (&mut self.frame.glyphs, &self.cfg);
        let shapes = t.frame_shapes(key, |snap| {
            let (shapes, cell) = render::terminal_shapes(painter, term_rect, snap, glyphs, cfg, m, opts);
            built = Some(cell);
            shapes
        });
        if let Some(cell) = built {
            self.frame.cursors.insert(id, cell);
        }
        paint_contents(painter, &mut self.frame, pane, &at, shapes, CursorState { focused, visible }, bg_alpha);
        if let Some(s) = search {
            let field = SearchField { query: &s.query, index: s.index, count: s.matches.len() };
            search_bar(painter, pane.card, content_top, field, theme, !caret_blinks || blink_on);
        }
        self.dim_unfocused(painter, pane);

        if offset > 0 {
            scrollback_badge(painter, pane.card, content_top, offset, theme);
        }
        if at.easing {
            // The mouse goes by what is painted: the grid where it was moved to, and only as
            // much of it as the card shows.
            let origin = term_rect.min + content_shift(pane, &at);
            self.frame.term_rects.push((id, Rect::from_min_max(origin, at.card_term.max)));
            self.frame.term_views.push((id, at.card_term));
        } else {
            self.frame.term_rects.push((id, term_rect));
        }
        cursor_blinks || caret_blinks
    }

    /// The terminal's card and header, flashing its border just after the bell rang.
    /// Returns the top of the content area.
    fn terminal_frame(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) -> f32 {
        let bell = self.panes.terminal(pane.id).is_some_and(|t| t.bell_at.is_some_and(|at| at.elapsed() < BELL_FLASH));
        let accent = bell.then_some(self.cfg.palette[BELL_COLOR]);
        self.pane_frame(ui, pane, theme, accent)
    }

    /// Sizes the pane's terminal to the grid its slot holds. Returns where it goes, and
    /// whether it got input too recently for its cursor to blink. `None` without a terminal.
    fn size_terminal(&mut self, ctx: &egui::Context, pane: &PaneView) -> Option<(Placement, bool)> {
        // Sized for where the layout puts the pane, so an animating card never resizes the PTY.
        let mut term_rect = self.term_rect_for(pane.target, ctx.pixels_per_point());
        // Where the content is drawn mid-zoom, scaled to fit the card.
        let card_term = self.term_rect_for(pane.card, ctx.pixels_per_point());
        let m = self.pane_metrics(pane.id);
        let cell_px = cell_px(ctx, m);
        let cols = ((term_rect.width() / m.width).floor() as usize).max(2);
        let rows_in = |height: f32| ((height / m.height).floor() as usize).max(1);
        let lines = rows_in(term_rect.height());
        let t = self.panes.terminal_mut(pane.id)?;
        let easing = pane.arriving && !pane.scale_content;
        // A pinned card on its way to fewer rows keeps the rows it has until it is there: they
        // are still in view. Fewer columns would wrap differently, so those come at once.
        let held = Some(t.size()).filter(|s| easing && s.cols == cols && s.lines > lines);
        t.resize(GridSize { cols, lines: held.map_or(lines, |s| s.lines) }, cell_px);
        if let Some(s) = held {
            // The rect is that of the grid drawn: its shapes are kept until one of them changes.
            term_rect.set_height(s.lines as f32 * m.height);
        }
        let rows_above = if easing { rows_above(t, rows_in(card_term.height())) } else { 0 };
        let typing = t.last_input.elapsed() < BLINK_INTERVAL;
        Some((Placement { term_rect, card_term, m, rows_above, easing }, typing))
    }
}

/// How many of `t`'s top rows scroll out of a view of `rows` rows that keeps the cursor's in
/// sight: as many as resizing it to `rows` would push into its scrollback, so the text of an
/// easing card moves as if it were resized every frame. None while scrolled back.
fn rows_above(t: &Terminal, rows: usize) -> usize {
    let term = t.term.lock();
    let grid = term.grid();
    if grid.display_offset() > 0 {
        return 0;
    }
    (grid.cursor.point.line.0.max(0) as usize + 1).saturating_sub(rows)
}

/// What a frame reads from the terminal, under one lock: the pane's search (brought up to
/// date with the output), the scrollback offset, the selection and whether the cursor blinks.
fn read_terminal<'a>(t: &Terminal, search: &'a mut Option<Search>, id: PaneId) -> (Option<&'a Search>, usize, Option<SelectionRange>, bool) {
    // One lock for everything read from the terminal here.
    let mut term = t.term.lock();
    // Keep search results in sync with the terminal contents.
    let search = search.as_mut().filter(|s| s.pane == id).map(|s| {
        if let Some(p) = s.refresh(&term, t.generation) {
            term.scroll_to_point(p);
        }
        &*s
    });
    // Read after the search refresh, which may scroll to a match.
    let selection = term.selection.as_ref().and_then(|s| s.to_range(&term));
    (search, term.grid().display_offset(), selection, term.cursor_style().blinking)
}

/// Paints the terminal's cached `shapes` and this frame's cursor, moved (and while zooming
/// scaled) to where the card is drawn.
fn paint_contents(
    painter: &Painter,
    frame: &mut FrameLayout,
    pane: &PaneView,
    at: &Placement,
    shapes: &[egui::Shape],
    cursor: CursorState,
    bg_alpha: f32,
) {
    let (id, term_rect, m) = (pane.id, at.term_rect, at.m);
    // The cached shapes leave the cursor's cell out, and hold a copy of it as built (see
    // `render::cursor`). Each frame draws its own instead: its background under the
    // pane's shapes, the rest over them.
    let cell = frame.cursors.get(&id).and_then(Option::as_ref);
    let body = cell.map_or(shapes, |c| c.body(shapes));
    let mut under = cell.map(|c| render::cursor::cursor_shapes(painter, &mut frame.glyphs, term_rect, m, c, cursor, bg_alpha)).unwrap_or_default();
    let mut over = if under.is_empty() { Vec::new() } else { under.split_off(1) };
    // Mid-animation the content rides along with the card's corner, clipped to the card;
    // while zooming it scales with the card too.
    let mut inside = pane.card.shrink(CARD_BORDER);
    if at.rows_above > 0 {
        // The rows above the view stay out of the header.
        inside.min.y = at.card_term.top();
    }
    let clip = painter.with_clip_rect(inside);
    let transform = content_transform(pane, at);
    if let Some(t) = transform {
        // New shapes, so nothing shared to copy.
        for s in under.iter_mut().chain(&mut over) {
            s.transform(t);
        }
        clip.extend(under);
        let moved = &mut frame.moved_shapes;
        frame.moved.entry(id).or_default().transform(body, t, moved);
        clip.extend(moved.drain(..));
    } else {
        frame.moved.remove(&id);
        clip.extend(under);
        clip.extend(body.iter().cloned());
    }
    clip.extend(over);
}

/// How the content shaped for the pane's slot is moved onto the card as drawn: scaled with
/// it while zooming, shifted with its corner while gliding, `None` once it is in place.
fn content_transform(pane: &PaneView, at: &Placement) -> Option<TSTransform> {
    let term_rect = at.term_rect;
    let shift = content_shift(pane, at);
    if pane.scale_content && pane.card != pane.target {
        let at = at.card_term;
        let scale = (at.width() / term_rect.width()).min(at.height() / term_rect.height()).max(0.0);
        Some(TSTransform::new(at.min.to_vec2() - term_rect.min.to_vec2() * scale, scale))
    } else if shift != Vec2::ZERO {
        Some(TSTransform::from_translation(shift))
    } else {
        None
    }
}

/// How far unscaled content is moved from its slot: with the card's corner, and up by the rows
/// above the view.
fn content_shift(pane: &PaneView, at: &Placement) -> Vec2 {
    pane.card.min - pane.target.min - Vec2::new(0.0, at.rows_above as f32 * at.m.height)
}

/// Whether a pane's cursor blinks: only the focused pane's, in a focused window, when the
/// terminal's cursor style blinks. Any other cursor is drawn steadily.
fn cursor_blinks(pane_focused: bool, window_focused: bool, style_blinks: bool) -> bool {
    pane_focused && window_focused && style_blinks
}

/// "↑ 42" in the top-right corner while scrolled back.
fn scrollback_badge(painter: &Painter, card: Rect, top: f32, offset: usize, theme: &Theme) {
    let galley = painter.layout_no_wrap(format!("↑ {offset}"), FontId::proportional(BADGE_FONT), theme.text);
    let r = Rect::from_min_size(Pos2::new(card.right() - galley.size().x - BADGE_INSET, top + BADGE_TOP), galley.size() + BADGE_PADDING);
    painter.rect_filled(r, BADGE_ROUNDING, Color32::from_black_alpha(BADGE_ALPHA));
    painter.galley(r.min + BADGE_PADDING * 0.5, galley, theme.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_focused_cursor_of_a_focused_window_blinks() {
        assert!(cursor_blinks(true, true, true));
        assert!(!cursor_blinks(false, true, true), "an unfocused pane's cursor is steady");
        assert!(!cursor_blinks(true, false, true), "so is every cursor of an unfocused window");
        assert!(!cursor_blinks(true, true, false), "and one whose style doesn't blink");
    }
}
