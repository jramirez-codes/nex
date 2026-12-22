//! A terminal pane: sizes its terminal to the slot, paints its cached shapes and cursor,
//! and over them the search field and the scrollback badge.

use std::time::Duration;

use alacritty_terminal::selection::SelectionRange;
use egui::emath::TSTransform;
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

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
use crate::ui::theme::{ERROR, Theme};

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
/// The search field's width (less on a narrow card).
const SEARCH_WIDTH: f32 = 300.0;
/// The search field's height.
const SEARCH_HEIGHT: f32 = 30.0;
/// The search field's distance from the card's sides.
const SEARCH_INSET: f32 = 12.0;
/// How far below the content's top the search field sits.
const SEARCH_TOP: f32 = 4.0;
/// The search field's corner radius.
const SEARCH_ROUNDING: u8 = 8;
/// The search field's background.
const SEARCH_FILL: Color32 = Color32::from_rgb(0x2a, 0x27, 0x30);
/// The text size in the search field.
const SEARCH_FONT: f32 = 12.5;
/// How far below the search field its shadow falls.
const SEARCH_SHADOW_DROP: f32 = 2.0;
/// How dark the search field's shadow is (alpha of black).
const SEARCH_SHADOW_ALPHA: u8 = 80;
/// How bright the search field's border is (alpha of white).
const SEARCH_BORDER_ALPHA: u8 = 40;
/// The magnifier's lens: its center, from the field's left edge and above its middle.
const MAGNIFIER_AT: Vec2 = Vec2::new(16.0, -1.0);
/// The radius of the magnifier's lens.
const MAGNIFIER_RADIUS: f32 = 4.5;
/// The width of the magnifier's lines.
const MAGNIFIER_STROKE: f32 = 1.4;
/// Where the magnifier's handle starts and ends, down and right of the lens's center.
const MAGNIFIER_HANDLE: (f32, f32) = (3.2, 6.5);
/// Where the query starts, from the field's left edge (past the magnifier).
const SEARCH_TEXT_LEFT: f32 = 30.0;
/// The gap between the match count and the field's right edge.
const SEARCH_COUNT_RIGHT: f32 = 10.0;
/// The gap between the query and the match count.
const SEARCH_COUNT_GAP: f32 = 8.0;
/// The room kept after a query too long for the field, for its caret.
const SEARCH_TEXT_END: f32 = 3.0;
/// How much the "Search…" placeholder is faded.
const SEARCH_PLACEHOLDER_FADE: f32 = 0.7;
/// The gap between the query's last letter and the caret.
const CARET_GAP: f32 = 1.0;
/// Half the caret's height.
const CARET_HALF_HEIGHT: f32 = 7.0;
/// The caret's width.
const CARET_STROKE: f32 = 1.2;

/// Where a terminal pane's content goes, and the cell size it is laid out with.
struct Placement {
    /// In the pane's slot: what the terminal is sized and hit-tested against.
    term_rect: Rect,
    /// In the card where it is drawn.
    card_term: Rect,
    m: CellMetrics,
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
            search_bar(painter, pane.card, content_top, s, theme, !caret_blinks || blink_on);
        }
        self.dim_unfocused(painter, pane);

        if offset > 0 {
            scrollback_badge(painter, pane.card, content_top, offset, theme);
        }
        self.frame.term_rects.push((id, term_rect));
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
        let term_rect = self.term_rect_for(pane.target, ctx.pixels_per_point());
        // Where the content is drawn mid-zoom, scaled to fit the card.
        let card_term = self.term_rect_for(pane.card, ctx.pixels_per_point());
        let m = self.pane_metrics(pane.id);
        let cell_px = cell_px(ctx, m);
        let cols = ((term_rect.width() / m.width).floor() as usize).max(2);
        let lines = ((term_rect.height() / m.height).floor() as usize).max(1);
        let t = self.panes.terminal_mut(pane.id)?;
        t.resize(GridSize { cols, lines }, cell_px);
        let typing = t.last_input.elapsed() < BLINK_INTERVAL;
        Some((Placement { term_rect, card_term, m }, typing))
    }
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
    let clip = painter.with_clip_rect(pane.card.shrink(CARD_BORDER));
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
    let shift = pane.card.min - pane.target.min;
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

/// Ghostty-style floating search field in the top-right of the pane.
fn search_bar(painter: &Painter, card: Rect, top: f32, s: &Search, theme: &Theme, caret_on: bool) {
    let w = SEARCH_WIDTH.min(card.width() - 2.0 * SEARCH_INSET);
    let r = Rect::from_min_size(Pos2::new(card.right() - w - SEARCH_INSET, top + SEARCH_TOP), Vec2::new(w, SEARCH_HEIGHT));
    painter.rect_filled(r.translate(Vec2::new(0.0, SEARCH_SHADOW_DROP)), SEARCH_ROUNDING, Color32::from_black_alpha(SEARCH_SHADOW_ALPHA));
    painter.rect_filled(r, SEARCH_ROUNDING, SEARCH_FILL);
    painter.rect_stroke(r, SEARCH_ROUNDING, Stroke::new(1.0_f32, Color32::from_white_alpha(SEARCH_BORDER_ALPHA)), StrokeKind::Inside);

    // Magnifier icon.
    let c = Pos2::new(r.left(), r.center().y) + MAGNIFIER_AT;
    painter.circle_stroke(c, MAGNIFIER_RADIUS, Stroke::new(MAGNIFIER_STROKE, theme.text_dim));
    let (from, to) = MAGNIFIER_HANDLE;
    painter.line_segment([c + Vec2::splat(from), c + Vec2::splat(to)], Stroke::new(MAGNIFIER_STROKE, theme.text_dim));

    let count = match (s.query.is_empty(), s.index) {
        (true, _) => String::new(),
        (false, Some(i)) => format!("{}/{}", i + 1, s.matches.len()),
        (false, None) => "0/0".into(),
    };
    let font = FontId::proportional(SEARCH_FONT);
    let count_galley = painter.layout_no_wrap(count, font.clone(), theme.text_dim);
    let count_x = r.right() - SEARCH_COUNT_RIGHT - count_galley.size().x;
    painter.galley(Pos2::new(count_x, r.center().y - count_galley.size().y / 2.0), count_galley, theme.text_dim);

    let text_rect = Rect::from_min_max(Pos2::new(r.left() + SEARCH_TEXT_LEFT, r.top()), Pos2::new(count_x - SEARCH_COUNT_GAP, r.bottom()));
    let clip = painter.with_clip_rect(text_rect);
    let (text, color) = if s.query.is_empty() {
        ("Search…".to_string(), theme.text_dim.gamma_multiply(SEARCH_PLACEHOLDER_FADE))
    } else {
        (s.query.clone(), if s.matches.is_empty() { ERROR } else { theme.text })
    };
    let galley = painter.layout_no_wrap(text, font, color);
    // Keep the end of long queries visible.
    let tx = text_rect.left().min(text_rect.right() - galley.size().x - SEARCH_TEXT_END);
    let caret_x = if s.query.is_empty() { text_rect.left() } else { tx + galley.size().x + CARET_GAP };
    clip.galley(Pos2::new(tx, r.center().y - galley.size().y / 2.0), galley, color);
    if caret_on {
        let (top, bottom) = (r.center().y - CARET_HALF_HEIGHT, r.center().y + CARET_HALF_HEIGHT);
        clip.line_segment([Pos2::new(caret_x, top), Pos2::new(caret_x, bottom)], Stroke::new(CARET_STROKE, theme.text));
    }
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
