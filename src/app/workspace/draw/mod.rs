//! Drawing the panes of the current tab: cards, terminals, file explorers, search. A pane's
//! header (its title and buttons) is drawn by `header.rs`.
//!
//! An idle window costs nothing here: a terminal's shapes are rebuilt only when its
//! [`FrameKey`] changes, the lists a frame needs are kept between frames ([`DrawBuffers`]), and
//! the next frame is scheduled for the cursor's blink only while something is blinking.

use std::collections::HashMap;
use std::time::Duration;

use egui::emath::TSTransform;
use egui::epaint::Shadow;
use egui::{Color32, CursorIcon, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_glass::Material;

use crate::app::workspace::layout::Divider;
use crate::pane::{Axis, PaneId, PaneKind};
use crate::render::cursor::{CursorCell, CursorState};
use crate::render::glyphs::GlyphCache;
use crate::render::moved::Moved;
use crate::render::{self, CellMetrics, FrameKey, PaintOptions};
use crate::terminal::GridSize;
use crate::terminal::search::Search;
use crate::ui::backdrop::Backdrop;
use crate::ui::paint;
use crate::ui::theme::{ERROR, Theme, darken};
use crate::ui::widgets::pressed_in;

use crate::app::actions::Action;
use crate::app::animation::handoff::FocusedCard;
use crate::app::animation::pane_motion::Ghost;
use crate::app::animation::tab_switch::Shown;
use crate::app::workspace::draw::metrics::{MetricsKey, cell_px};
use crate::app::workspace::panes::PaneRequest;
use crate::app::workspace::panes::pane_drag::DragFrame;
use crate::app::{App, PANE_GAP};

pub(in crate::app) mod header;
pub(in crate::app) mod metrics;

pub(in crate::app) use crate::app::workspace::draw::header::{TitleStyle, header_glyph_rect, header_label, header_title};

pub(in crate::app) const PANE_RADIUS: u8 = 12;
const BLINK_INTERVAL: Duration = Duration::from_millis(600);
/// How long a pane's border flashes after the terminal bell.
const BELL_FLASH: Duration = Duration::from_millis(200);

/// One pane being drawn this frame.
pub(super) struct PaneView {
    pub(super) id: PaneId,
    /// The whole card, header included, where it is drawn (mid-animation, maybe not yet
    /// where the layout puts it).
    pub(super) card: Rect,
    /// Where the layout puts the card: terminals are sized and hit-tested against this.
    pub(super) target: Rect,
    pub(super) focused: bool,
    /// How focused the pane looks, 0 to 1 (fades when focus moves).
    pub(super) focus: f32,
    /// The tab shows more than one pane (focus is highlighted, the rest dimmed).
    pub(super) multi: bool,
    /// Being dragged by its header: drawn on top, lifted off the page.
    pub(super) lifted: bool,
    /// Opacity (below 1 while fading in).
    alpha: f32,
    /// Drawn over the other panes (shrinking back from a zoom).
    on_top: bool,
    /// The content scales with the card rather than being clipped by it (zooming).
    scale_content: bool,
}

/// Where this frame put things, and what it measured them with: kept between frames for
/// hit-testing, focus moves and new panes' sizes. Kept by `App` as `frame`.
pub(in crate::app) struct FrameLayout {
    /// Cell metrics for every font size in use this frame, keyed by `f32::to_bits`.
    pub(in crate::app) metrics: HashMap<u32, CellMetrics>,
    /// What `metrics` was last built from: it is rebuilt only when this changes.
    pub(in crate::app) metrics_key: Option<MetricsKey>,
    /// Terminal (content) rects from the current frame, used for mouse hit-testing.
    pub(in crate::app) term_rects: Vec<(PaneId, Rect)>,
    /// Card rects (including header), used for directional focus.
    pub(in crate::app) card_rects: Vec<(PaneId, Rect)>,
    /// The lists drawing the panes fills each frame, kept for their allocations.
    pub(in crate::app) draw_bufs: DrawBuffers,
    /// Where the layout put the focused pane's card this frame, and how it looked (the
    /// connect handoff lands there).
    pub(in crate::app) focused_card: Option<crate::app::animation::handoff::FocusedCard>,
    /// Area available for panes in the current window (used to size new terminals).
    pub(in crate::app) content_area: Rect,
    /// Where each character's bitmap is in egui's font atlas (shared by all panes).
    pub(in crate::app) glyphs: GlyphCache,
    /// Each terminal's cursor cell from its last rebuild of shapes: the cursor is drawn from
    /// it every frame, over the cached shapes (which leave the cell out).
    pub(in crate::app) cursors: HashMap<PaneId, Option<CursorCell>>,
    /// The buffers of panes drawn moved last frame (gliding, zooming, dragged), so moving
    /// them again writes into the same allocations.
    pub(in crate::app) moved: HashMap<PaneId, Moved>,
    /// A moved pane's shapes on their way to the painter, kept for its allocation.
    moved_shapes: Vec<egui::Shape>,
}

impl Default for FrameLayout {
    fn default() -> Self {
        FrameLayout {
            metrics: HashMap::new(),
            metrics_key: None,
            term_rects: Vec::new(),
            card_rects: Vec::new(),
            draw_bufs: Default::default(),
            focused_card: None,
            content_area: Rect::NOTHING,
            glyphs: GlyphCache::default(),
            cursors: HashMap::new(),
            moved: HashMap::new(),
            moved_shapes: Vec::new(),
        }
    }
}

/// The lists `panes_area` fills each frame. They stay on `App` between frames, like
/// `term_rects`, so a frame reuses their allocations instead of making new ones.
#[derive(Default)]
pub(in crate::app) struct DrawBuffers {
    /// Where the layout puts each pane of the shown tab.
    rects: Vec<(PaneId, Rect)>,
    dividers: Vec<Divider>,
    /// The panes to draw, in paint order, apart from those in `lifted`.
    views: Vec<PaneView>,
    /// The dragged card, drawn over the others.
    lifted: Vec<PaneView>,
}

impl DrawBuffers {
    fn clear(&mut self) {
        self.rects.clear();
        self.dividers.clear();
        self.views.clear();
        self.lifted.clear();
    }
}

/// How long until the cursor's next blink, `now` seconds into the app's run.
fn next_blink(now: f64) -> Duration {
    let (ms, interval) = (now * 1000.0, BLINK_INTERVAL.as_millis() as f64);
    Duration::from_millis((interval - ms % interval) as u64 + 1)
}

impl App {
    pub(in crate::app) fn panes_area(&mut self, ui: &mut Ui, area: Rect, theme: &Theme) {
        let mut bufs = std::mem::take(&mut self.frame.draw_bufs);
        self.panes_area_with(ui, area, theme, &mut bufs);
        self.frame.draw_bufs = bufs;
        let panes = &self.panes;
        self.anim.title_rolls.retain(|id| panes.get(id).is_some());
        self.frame.cursors.retain(|id, _| panes.get(*id).is_some());
        self.frame.moved.retain(|id, _| panes.get(*id).is_some());
    }

    /// [`Self::panes_area`], with the frame's lists in `bufs`.
    fn panes_area_with(&mut self, ui: &mut Ui, area: Rect, theme: &Theme, bufs: &mut DrawBuffers) {
        self.frame.term_rects.clear();
        self.frame.card_rects.clear();
        self.frame.focused_card = None;
        let ctx = ui.ctx().clone();
        let headers = self.cfg.pane_headers.then(|| self.header_height());
        let ppp = ctx.pixels_per_point();
        let zoom = self.zoom_scale(area, ppp, bufs);
        self.set_zoom_font(&ctx, zoom);
        let Some(tab_uid) = self.cur_tab().map(|t| t.uid) else { return };
        // A newly shown tab takes over from the last one (`tab-animation`).
        let shown = Shown {
            uid: tab_uid,
            pos: if self.tabs.home_shown() { -1 } else { self.tabs.active() as isize },
            area,
            origin: self.drop_origin(tab_uid, area),
            vertical: self.cfg.sidebar(),
            style: self.cfg.tab_animation,
        };
        let sheet = self.anim.switch.begin(ui, &shown);
        bufs.clear();
        let DrawBuffers { rects, dividers, views, lifted } = bufs;
        match self.cur_tab() {
            Some(tab) if tab.zoomed => rects.push((tab.focused, area)),
            Some(tab) => tab.root.layout(area, PANE_GAP, rects, dividers),
            None => return,
        }
        let DragFrame { goals, held, mini, dropped } = self.track_pane_drag(&ctx, area, rects);
        let dragging = held.map(|(id, _)| id);
        if dragging.is_some() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        // Carried over from another tab: drawn over this one's panes, not laid out with them.
        let visitor = held.filter(|(id, _)| !rects.iter().any(|(r, _)| r == id));
        let sticky = self.sticky.clone();
        // Closing panes are unfocused glass over the wallpaper.
        let backdrop = Backdrop::get(&ctx);
        let ghost_glass = backdrop.wallpaper.then(|| paint::pane_material(self.cfg.background, self.cfg.background_opacity, backdrop.blurred, 0.0));
        let Some(tab) = self.cur_tab_mut() else { return };
        let focused = tab.focused;
        let multi = rects.len() > 1;
        for p in tab.motion.frame(&ctx, rects, &goals, held) {
            views.push(PaneView {
                id: p.id,
                card: p.card,
                target: p.target,
                focused: p.id == focused,
                focus: tab.motion.focus_amount(&ctx, p.id, p.id == focused),
                multi,
                lifted: Some(p.id) == dragging,
                alpha: p.alpha,
                on_top: p.on_top,
                scale_content: p.scale_content || (mini && Some(p.id) == dragging),
            });
        }
        // The dragged card goes over the others (and a pane shrinking out of a zoom over
        // the panes fading back in).
        views.sort_by_key(|v| (v.lifted, v.on_top));
        // Drawn after the tab's sheet, so a tab switch doesn't carry them off with the old
        // tab: the pinned panes (each glides to its place in the new tab), then the dragged card.
        let pinned: Vec<PaneView> = views.extract_if(.., |v| sticky.contains(&v.id)).collect();
        if let Some(i) = views.iter().position(|v| v.lifted) {
            lifted.extend(views.drain(i..));
        }
        // Closed panes fade out underneath the panes growing into their space.
        let now = ctx.input(|i| i.time);
        for g in tab.motion.ghosts() {
            paint_ghost(ui.painter(), g, now, theme, headers, ghost_glass);
        }
        self.pending.extend(dropped);
        for (id, t) in self.panes.terminals() {
            t.set_visible(rects.iter().any(|(r, _)| *r == id) || visitor.is_some_and(|(v, _)| v == id));
        }
        self.drag_dividers(ui, tab_uid, dividers);

        let blink_on = {
            let ms = ui.input(|i| i.time * 1000.0) as u128;
            (ms / BLINK_INTERVAL.as_millis()).is_multiple_of(2)
        };
        // Where the connect screen's card lands (`animation/handoff.rs`): the layout's rect,
        // not where the card is drawn mid-animation.
        self.frame.focused_card = views.iter().find(|v| v.focused).map(|v| FocusedCard {
            rect: v.target,
            ring: if v.multi { v.focus } else { 0.0 },
            focus: glass_focus(v),
            label: None,
        });
        // Whether anything drawn blinks, and so needs the next frame on time.
        let mut blinks = false;
        for pane in views.iter() {
            blinks |= self.draw_pane(ui, pane, theme, blink_on);
        }
        self.anim.switch.end(ui, sheet);
        // A pinned pane not drawn this frame (the tab is zoomed on another) appears in place
        // next time instead of gliding from a stale spot.
        self.anim.sticky_glide.retain(|id, _| pinned.iter().any(|v| v.id == *id));
        for mut pane in pinned {
            let (card, gliding) = self.anim.sticky_glide.entry(pane.id).or_default().frame(&ctx, tab_uid, pane.card);
            pane.card = card;
            pane.scale_content |= gliding;
            blinks |= self.draw_pane(ui, &pane, theme, blink_on);
        }
        for pane in lifted.iter() {
            blinks |= self.draw_pane(ui, pane, theme, blink_on);
        }
        if let Some((id, card)) = visitor {
            self.visiting_pane(ui, id, card, mini, theme, blink_on);
        }

        // Keep blinking cursors blinking. Nothing blinks in an idle or unfocused window, and
        // it is left asleep rather than woken every interval to draw the same frame.
        if blinks {
            ui.ctx().request_repaint_after(next_blink(ui.input(|i| i.time)));
        }
    }

    /// One pane of the shown tab: a terminal, a file explorer, a Changes or an Agents pane.
    /// Returns whether it shows something blinking.
    fn draw_pane(&mut self, ui: &mut Ui, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        let Some(kind) = self.pane_kind(pane.id) else { return false };
        let blinks = self.draw_content(ui, kind, pane, theme, blink_on);
        self.frame.card_rects.push((pane.id, pane.target));
        blinks
    }

    /// The card of pane `pane`, a `kind` pane: its header and what it shows. Returns whether
    /// it shows something blinking (a terminal's cursor, the search field's caret).
    fn draw_content(&mut self, ui: &mut Ui, kind: PaneKind, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        match kind {
            PaneKind::Terminal => return self.terminal_pane(ui, pane, theme, blink_on),
            PaneKind::Explorer => self.explorer_pane(ui, pane, theme),
            PaneKind::Diff => self.diff_pane(ui, pane, theme),
            PaneKind::Agents => self.agents_pane(ui, pane, theme),
            PaneKind::Note => self.note_pane(ui, pane, theme),
        }
        false
    }

    /// A pane dragged here from another tab, held at `card`. Its terminal keeps the size of
    /// its slot back home, and it takes no part in this tab's hit-testing.
    fn visiting_pane(&mut self, ui: &mut Ui, id: PaneId, card: Rect, mini: bool, theme: &Theme, blink_on: bool) {
        let Some(slot) = self.input.pane_drag.as_ref().map(|d| d.slot) else { return };
        let pane =
            PaneView { id, card, target: slot, focused: false, focus: 1.0, multi: true, lifted: true, alpha: 1.0, on_top: true, scale_content: mini };
        let Some(kind) = self.pane_kind(id) else { return };
        self.draw_content(ui, kind, &pane, theme, blink_on);
        // It takes no part in this tab's mouse hit-testing.
        self.frame.term_rects.retain(|(p, _)| *p != id);
    }

    /// Where tab `uid` is in the strip (its tab, or the Files label), brought onto the
    /// nearest edge of the pane area: where the ink drops when it is shown.
    fn drop_origin(&self, uid: u64, area: Rect) -> Pos2 {
        let at = if self.tabs.home_shown() { self.chrome.strip.files_rect } else { self.chrome.strip.tab_rects.get(&uid).map(|d| d.rect) };
        at.map_or(area.center_top(), |r| area.clamp(r.center()))
    }

    /// While the shown tab is zoomed: its zoomed pane and how much bigger its terminal area
    /// is than in its slot, so its text scales up to keep the same grid.
    fn zoom_scale(&self, area: Rect, ppp: f32, bufs: &mut DrawBuffers) -> Option<(PaneId, f32)> {
        let tab = self.cur_tab().filter(|t| t.zoomed)?;
        bufs.clear();
        tab.root.layout(area, PANE_GAP, &mut bufs.rects, &mut bufs.dividers);
        let slot = bufs.rects.iter().find(|(id, _)| *id == tab.focused)?.1;
        let (full, slot) = (self.term_rect_for(area, ppp), self.term_rect_for(slot, ppp));
        if !slot.is_positive() {
            return None;
        }
        Some((tab.focused, (full.width() / slot.width()).min(full.height() / slot.height()).max(1.0)))
    }

    /// Dragging the gaps between split panes resizes them.
    fn drag_dividers(&mut self, ui: &Ui, tab_uid: u64, dividers: &[Divider]) {
        for div in dividers {
            let resp = ui.interact(div.rect, Id::new(("divider", tab_uid, &div.path)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(match div.axis {
                    Axis::Horizontal => CursorIcon::ResizeHorizontal,
                    Axis::Vertical => CursorIcon::ResizeVertical,
                });
            }
            if !resp.dragged() {
                continue;
            }
            if let Some(pos) = resp.interact_pointer_pos() {
                let ratio = match div.axis {
                    Axis::Horizontal => (pos.x - div.parent.left()) / div.parent.width(),
                    Axis::Vertical => (pos.y - div.parent.top()) / div.parent.height(),
                };
                if let Some(r) = self.cur_tab_mut().and_then(|t| t.root.ratio_mut(&div.path)) {
                    *r = ratio.clamp(0.08, 0.92);
                }
            }
        }
    }

    /// The card and (if enabled) header every pane has. Returns the top of the content area.
    fn pane_frame(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, accent: Option<Color32>) -> f32 {
        let painter = &pane_painter(ui, pane);
        let ring = if pane.multi { pane.focus } else { 0.0 };
        if pane.lifted {
            let shadow = Shadow { offset: [0, 10], blur: 36, spread: 2, color: Color32::from_black_alpha(130) };
            painter.add(shadow.as_shape(pane.card, PANE_RADIUS));
        }
        let backdrop = Backdrop::get(ui.ctx());
        if backdrop.wallpaper {
            let mat = paint::pane_material(self.cfg.background, self.cfg.background_opacity, backdrop.blurred, glass_focus(pane));
            paint::pane_glass(painter, pane.card, PANE_RADIUS, &mat, accent);
        } else {
            paint::card(painter, pane.card, PANE_RADIUS, theme.card, ring, accent);
        }
        if !self.cfg.pane_headers {
            return pane.card.top() + self.cfg.window_padding * 0.5;
        }
        let header = Rect::from_min_size(pane.card.min, Vec2::new(pane.card.width(), self.header_height()));
        self.pane_header(ui, header, pane, theme);
        header.bottom()
    }

    /// Unfocused splits are dimmed (`unfocused-split-opacity`), fading in and out with focus.
    /// Over the wallpaper their glass is tinted more instead.
    fn dim_unfocused(&self, painter: &Painter, pane: &PaneView) {
        let dim = (1.0 - self.cfg.unfocused_split_opacity) * (1.0 - pane.focus);
        if pane.multi && dim > 0.0 && !Backdrop::get(painter.ctx()).wallpaper {
            painter.rect_filled(pane.card, PANE_RADIUS, darken(self.cfg.background, 0.5).gamma_multiply(dim));
        }
    }

    /// A terminal pane. Returns whether it shows something blinking: its cursor, or the
    /// search field's caret.
    fn terminal_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        let ctx = ui.ctx().clone();
        let painter = &pane_painter(ui, pane);
        let id = pane.id;
        let bell = self.panes.terminal(id).is_some_and(|t| t.bell_at.is_some_and(|at| at.elapsed() < BELL_FLASH));
        let accent = bell.then_some(self.cfg.palette[3]);
        let content_top = self.pane_frame(ui, pane, theme, accent);

        // Sized for where the layout puts the pane, so an animating card never resizes the PTY.
        let term_rect = self.term_rect_for(pane.target, ctx.pixels_per_point());
        // Where the content is drawn mid-zoom, scaled to fit the card.
        let card_term = self.term_rect_for(pane.card, ctx.pixels_per_point());
        let m = self.pane_metrics(id);
        let cell_px = cell_px(&ctx, m);
        let cols = ((term_rect.width() / m.width).floor() as usize).max(2);
        let lines = ((term_rect.height() / m.height).floor() as usize).max(1);
        let Some(t) = self.panes.terminal_mut(id) else { return false };
        t.resize(GridSize { cols, lines }, cell_px);
        let typing = t.last_input.elapsed() < BLINK_INTERVAL;

        // One lock for everything read from the terminal here.
        let (search, offset, selection, blinking) = {
            let mut term = t.term.lock();
            // Keep search results in sync with the terminal contents.
            let search = self.input.search.as_mut().filter(|s| s.pane == id).map(|s| {
                if let Some(p) = s.refresh(&term, t.generation) {
                    term.scroll_to_point(p);
                }
                &*s
            });
            // Read after the search refresh, which may scroll to a match.
            let selection = term.selection.as_ref().and_then(|s| s.to_range(&term));
            (search, term.grid().display_offset(), selection, term.cursor_style().blinking)
        };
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
        // The cached shapes leave the cursor's cell out, and hold a copy of it as built (see
        // `render::cursor`). Each frame draws its own instead: its background under the
        // pane's shapes, the rest over them.
        let cell = self.frame.cursors.get(&id).and_then(Option::as_ref);
        let body = cell.map_or(shapes, |c| c.body(shapes));
        let mut under = cell
            .map(|c| render::cursor::cursor_shapes(painter, &mut self.frame.glyphs, term_rect, m, c, CursorState { focused, visible }, bg_alpha))
            .unwrap_or_default();
        let mut over = if under.is_empty() { Vec::new() } else { under.split_off(1) };
        // Mid-animation the content rides along with the card's corner, clipped to the card;
        // while zooming it scales with the card too.
        let clip = painter.with_clip_rect(pane.card.shrink(1.0));
        let shift = pane.card.min - pane.target.min;
        let transform = if pane.scale_content && pane.card != pane.target {
            let at = card_term;
            let scale = (at.width() / term_rect.width()).min(at.height() / term_rect.height()).max(0.0);
            Some(TSTransform::new(at.min.to_vec2() - term_rect.min.to_vec2() * scale, scale))
        } else if shift != Vec2::ZERO {
            Some(TSTransform::from_translation(shift))
        } else {
            None
        };
        if let Some(t) = transform {
            // New shapes, so nothing shared to copy.
            for s in under.iter_mut().chain(&mut over) {
                s.transform(t);
            }
            clip.extend(under);
            let moved = &mut self.frame.moved_shapes;
            self.frame.moved.entry(id).or_default().transform(body, t, moved);
            clip.extend(moved.drain(..));
        } else {
            self.frame.moved.remove(&id);
            clip.extend(under);
            clip.extend(body.iter().cloned());
        }
        clip.extend(over);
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

    /// What the explorer, Changes and Agents panes share: the card and header, a press
    /// anywhere on the body focusing the pane, `paint` drawing the body, and the dimming of
    /// an unfocused split over it. `paint` is given a painter clipped to the card and the
    /// body's rect: inside the card's padding like a terminal's grid, or with `edge_to_edge`
    /// the whole card below the header. It also hands on what the pane asked for while
    /// painting, straight into `App`'s list of requests.
    fn pane_body(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, edge_to_edge: bool, paint: impl FnOnce(&mut Self, &Painter, Rect)) {
        let top = self.pane_frame(ui, pane, theme, None);
        let painter = pane_painter(ui, pane);
        // An edge-to-edge body stays inside the card's border, but is pressed up to it.
        let (pressable, content) = if edge_to_edge {
            let below = Rect::from_min_max(Pos2::new(pane.card.left(), top), pane.card.max);
            (below, below.shrink2(Vec2::new(1.0, 0.0)))
        } else {
            let padded = self.term_rect_for(pane.card, ui.ctx().pixels_per_point());
            (padded, padded)
        };
        if pressed_in(ui, pressable) {
            self.pending.push(Action::FocusPane(pane.id));
        }
        paint(self, &painter.with_clip_rect(pane.card.shrink(1.0)), content);
        self.dim_unfocused(&painter, pane);
    }

    /// A file-explorer pane: the usual card and header, and the listing. It isn't added to
    /// `term_rects`, so terminal mouse handling ignores it.
    fn explorer_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let id = pane.id;
        self.pane_body(ui, pane, theme, false, |app, painter, content| {
            if let Some(b) = app.panes.explorer_mut(id) {
                b.paint(ui, painter, content, id, theme);
                app.pane_requests.extend(b.requests.drain(..).map(|r| (id, PaneRequest::Explorer(r))));
            }
        });
    }

    /// A Changes (git diff) pane: the usual card and header, then the pane's own toolbar,
    /// file list and diff, edge to edge of the card below the header.
    fn diff_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        let size = self.render_font(id);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            if let Some(d) = app.panes.diff_mut(id) {
                d.paint_with(crate::git_diff::PaintArgs {
                    ui,
                    painter,
                    rect: content,
                    pane: id,
                    focused,
                    corner: PANE_RADIUS - 1,
                    theme,
                    code_size: size,
                });
                app.pane_requests.extend(d.requests.drain(..).map(|r| (id, PaneRequest::Diff(r))));
            }
        });
    }

    /// An Agents pane: the usual card and header, then the pane's title, filter and agent
    /// cards, edge to edge of the card below the header.
    fn agents_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            let viewing = app.viewing(id);
            let shown_note = app.shown_note();
            if let Some(a) = app.panes.agents_mut(id) {
                let args = crate::agents::PaintArgs {
                    pane: id,
                    focused,
                    c: theme,
                    agents: app.agents.tracker.agents(),
                    notes: &app.ssh.agent_notes,
                    viewing: &viewing,
                    project_notes: &app.project_notes,
                    open_note: shown_note.as_ref().map(|(d, f)| (d, f.as_str())),
                };
                a.paint(ui, painter, content, args);
                app.pane_requests.extend(a.requests.drain(..).map(|r| (id, PaneRequest::Agents(r))));
            }
        });
    }

    /// A note pane: the usual card and header, then the note's byline and its editor.
    fn note_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            let back = app.cfg.sidebar();
            let zoom = app.render_font(id) / app.cfg.font_size;
            // Where the round keyboard button shows, it is the focused pane's (`keyboard_target`).
            let round = (app.chrome.soft_keyboard && focused).then(|| crate::app::chrome::keyboard_button::button_rect(app.frame.content_area));
            let args = crate::project_notes::pane::NotePaint { pane: id, focused, theme, back, zoom, round };
            let action = app.panes.note_mut(id).and_then(|n| n.paint(ui, painter, content, args));
            match action {
                Some(crate::project_notes::pane::NoteAction::Back) => app.pending.push(Action::GoBack),
                Some(crate::project_notes::pane::NoteAction::Menu(style)) => app.open_edit_menu(id, style),
                None => {}
            }
        });
    }
}

/// Whether a pane's cursor blinks: only the focused pane's, in a focused window, when the
/// terminal's cursor style blinks. Any other cursor is drawn steadily.
fn cursor_blinks(pane_focused: bool, window_focused: bool, style_blinks: bool) -> bool {
    pane_focused && window_focused && style_blinks
}

/// How focused a pane's glass looks: a single pane counts as focused.
fn glass_focus(pane: &PaneView) -> f32 {
    if pane.multi { pane.focus } else { 1.0 }
}

/// A closed pane on its way out: its last frame, collapsing toward its outer edge and fading.
/// `header` is the pane-header height, if headers are shown.
/// The painter for one pane, faded while it fades in.
pub(super) fn pane_painter(ui: &Ui, pane: &PaneView) -> Painter {
    let mut p = ui.painter().clone();
    p.multiply_opacity(pane.alpha);
    p
}

fn paint_ghost(painter: &Painter, g: &Ghost, now: f64, theme: &Theme, header: Option<f32>, glass: Option<Material>) {
    let (card, shift, alpha) = g.at(now);
    let mut p = painter.clone();
    p.multiply_opacity(alpha);
    if let Some(mat) = glass {
        paint::pane_glass(&p, card, PANE_RADIUS, &mat, None);
    } else {
        paint::card(&p, card, PANE_RADIUS, theme.card, 0.0, None);
    }
    let clip = p.with_clip_rect(card.shrink(1.0));
    if let Some(h) = header {
        let header = Rect::from_min_size(card.min, Vec2::new(card.width(), h));
        header_label(
            &clip,
            header,
            &g.process,
            &g.title,
            TitleStyle { color: theme.text.gamma_multiply(0.85), right: header.right() - 20.0, font: 13.5 },
        );
    }
    clip.extend(g.shapes.iter().cloned().map(|mut s| {
        s.translate(shift);
        s
    }));
}

/// "↑ 42" in the top-right corner while scrolled back.
fn scrollback_badge(painter: &Painter, card: Rect, top: f32, offset: usize, theme: &Theme) {
    let galley = painter.layout_no_wrap(format!("↑ {offset}"), FontId::proportional(11.0), theme.text);
    let r = Rect::from_min_size(Pos2::new(card.right() - galley.size().x - 22.0, top + 6.0), galley.size() + Vec2::new(12.0, 6.0));
    painter.rect_filled(r, 6, Color32::from_black_alpha(140));
    painter.galley(r.min + Vec2::new(6.0, 3.0), galley, theme.text);
}

/// Ghostty-style floating search field in the top-right of the pane.
fn search_bar(painter: &Painter, card: Rect, top: f32, s: &Search, theme: &Theme, caret_on: bool) {
    let w = 300.0_f32.min(card.width() - 24.0);
    let r = Rect::from_min_size(Pos2::new(card.right() - w - 12.0, top + 4.0), Vec2::new(w, 30.0));
    painter.rect_filled(r.translate(Vec2::new(0.0, 2.0)), 8, Color32::from_black_alpha(80));
    painter.rect_filled(r, 8, Color32::from_rgb(0x2a, 0x27, 0x30));
    painter.rect_stroke(r, 8, Stroke::new(1.0_f32, Color32::from_white_alpha(40)), StrokeKind::Inside);

    // Magnifier icon.
    let c = Pos2::new(r.left() + 16.0, r.center().y - 1.0);
    painter.circle_stroke(c, 4.5, Stroke::new(1.4_f32, theme.text_dim));
    painter.line_segment([c + Vec2::new(3.2, 3.2), c + Vec2::new(6.5, 6.5)], Stroke::new(1.4_f32, theme.text_dim));

    let count = match (s.query.is_empty(), s.index) {
        (true, _) => String::new(),
        (false, Some(i)) => format!("{}/{}", i + 1, s.matches.len()),
        (false, None) => "0/0".into(),
    };
    let font = FontId::proportional(12.5);
    let count_galley = painter.layout_no_wrap(count, font.clone(), theme.text_dim);
    let count_x = r.right() - 10.0 - count_galley.size().x;
    painter.galley(Pos2::new(count_x, r.center().y - count_galley.size().y / 2.0), count_galley, theme.text_dim);

    let text_rect = Rect::from_min_max(Pos2::new(r.left() + 30.0, r.top()), Pos2::new(count_x - 8.0, r.bottom()));
    let clip = painter.with_clip_rect(text_rect);
    let (text, color) = if s.query.is_empty() {
        ("Search…".to_string(), theme.text_dim.gamma_multiply(0.7))
    } else {
        (s.query.clone(), if s.matches.is_empty() { ERROR } else { theme.text })
    };
    let galley = painter.layout_no_wrap(text, font, color);
    // Keep the end of long queries visible.
    let tx = text_rect.left().min(text_rect.right() - galley.size().x - 3.0);
    let caret_x = if s.query.is_empty() { text_rect.left() } else { tx + galley.size().x + 1.0 };
    clip.galley(Pos2::new(tx, r.center().y - galley.size().y / 2.0), galley, color);
    if caret_on {
        clip.line_segment([Pos2::new(caret_x, r.center().y - 7.0), Pos2::new(caret_x, r.center().y + 7.0)], Stroke::new(1.2_f32, theme.text));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use egui::ViewportId;

    use super::*;
    use crate::app::tests::TestApp;
    use crate::config::Config;

    /// One frame, `time` seconds in, in a window that has the keyboard focus or not.
    /// Returns how long the app is content to sleep before its next frame.
    fn frame(s: &mut TestApp, time: f64, focused: bool) -> Duration {
        let mut input = s.input(Vec::new());
        input.time = Some(time);
        input.focused = focused;
        s.frame_with(input).viewport_output[&ViewportId::ROOT].repaint_delay
    }

    /// The longest the app would sleep over two seconds of frames, once the animations of
    /// its first seconds are over.
    fn longest_sleep(s: &mut TestApp, focused: bool) -> Duration {
        s.app.timers.last_proc_poll = std::time::Instant::now() + Duration::from_secs(3600);
        let frames = |from: f64| (0..40).map(move |i| from + f64::from(i) * 0.05);
        for time in frames(0.0) {
            frame(s, time, focused);
        }
        frames(2.0).map(|time| frame(s, time, focused)).max().unwrap()
    }

    /// A frame at each blink is scheduled only while something blinks: the focused
    /// terminal's blinking cursor, in a focused window. Otherwise the window sleeps longer.
    #[test]
    fn blink_frames_are_scheduled_only_for_a_blinking_cursor_in_a_focused_window() {
        let a_blink = BLINK_INTERVAL + Duration::from_millis(1);

        let window = Vec2::new(1000.0, 800.0);
        let mut blinking = TestApp::new(Config::default(), window);
        assert!(longest_sleep(&mut blinking, true) <= a_blink, "a blinking cursor needs a frame at every blink");
        assert!(longest_sleep(&mut blinking, false) > a_blink, "nothing blinks in an unfocused window");

        let mut steady = TestApp::new(Config { cursor_blink: false, ..Config::default() }, window);
        assert!(longest_sleep(&mut steady, true) > a_blink, "a steady cursor needs no frames");
    }

    #[test]
    fn only_the_focused_cursor_of_a_focused_window_blinks() {
        assert!(cursor_blinks(true, true, true));
        assert!(!cursor_blinks(false, true, true), "an unfocused pane's cursor is steady");
        assert!(!cursor_blinks(true, false, true), "so is every cursor of an unfocused window");
        assert!(!cursor_blinks(true, true, false), "and one whose style doesn't blink");
    }

    #[test]
    fn the_next_blink_is_at_the_next_multiple_of_the_interval() {
        assert_eq!(next_blink(0.0), Duration::from_millis(601));
        assert_eq!(next_blink(0.5), Duration::from_millis(101));
        assert_eq!(next_blink(1.25), Duration::from_millis(551));
    }

    /// The frame's lists go back to `App` when it is drawn, and the next frame fills the
    /// same allocations.
    #[test]
    fn frames_reuse_the_pane_lists() {
        let mut s = TestApp::new(Config::default(), Vec2::new(1000.0, 800.0));
        frame(&mut s, 0.0, true);
        let lists = |app: &App| (app.frame.draw_bufs.rects.as_ptr(), app.frame.draw_bufs.views.as_ptr());
        let first = lists(&s.app);
        assert_eq!(s.app.frame.draw_bufs.rects.len(), 1, "the one pane's rect, kept after the frame");
        assert_eq!(s.app.frame.draw_bufs.views.len(), 1);
        for i in 1..10 {
            frame(&mut s, f64::from(i) * 0.05, true);
            assert_eq!(lists(&s.app), first, "frame {i} allocated new lists");
        }
    }

    /// Whether any mesh of `shapes` has a vertex of `color`.
    fn paints(shapes: &[egui::epaint::ClippedShape], color: Color32) -> bool {
        fn has(s: &egui::Shape, color: Color32) -> bool {
            match s {
                egui::Shape::Mesh(m) => m.vertices.iter().any(|v| v.color == color),
                egui::Shape::Vec(v) => v.iter().any(|s| has(s, color)),
                _ => false,
            }
        }
        shapes.iter().any(|c| has(&c.shape, color))
    }

    /// A frame at `time` as `frame` makes it, with what it drew.
    fn output(s: &mut TestApp, time: f64, focused: bool) -> Vec<egui::epaint::ClippedShape> {
        let mut input = s.input(Vec::new());
        input.time = Some(time);
        input.focused = focused;
        s.frame_with(input).shapes
    }

    /// The window after its first two seconds of animations, with the shell not typing (a
    /// cursor stops blinking for a moment after input).
    fn settled() -> (TestApp, PaneId) {
        let mut s = TestApp::new(Config::default(), Vec2::new(1000.0, 800.0));
        for i in 0..40 {
            frame(&mut s, f64::from(i) * 0.05, true);
        }
        let id = s.terminals()[0];
        let t = s.app.panes.terminal_mut(id).unwrap();
        t.last_input = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        (s, id)
    }

    /// The first shape of the pane's cached list (its backgrounds mesh) and the terminal's
    /// generation. The shell may print while a test runs, which rebuilds the list for good
    /// reason, so a test compares frames only if the generation held still.
    fn cached(s: &TestApp, id: PaneId) -> (std::sync::Arc<egui::Mesh>, u64) {
        let t = s.app.panes.terminal(id).unwrap();
        let egui::Shape::Mesh(m) = t.shapes().swap_remove(0) else { panic!("the first cached shape is not a mesh") };
        (m, t.generation)
    }

    #[test]
    fn a_blink_reuses_the_cached_shapes() {
        let (mut s, id) = settled();
        let cfg = Config::default();
        let cursor = cfg.cursor_color.gamma_multiply(cfg.background_opacity.max(0.85));
        let step = BLINK_INTERVAL.as_secs_f64();
        let mut compared = false;
        for k in 0..20 {
            // Two blink intervals per round, so `on` stays at a blink-on time.
            let on = 2.5 + f64::from(k) * 2.0 * step;
            let shown = output(&mut s, on, true);
            let (first, gen_on) = cached(&s, id);
            let hidden = output(&mut s, on + step, true);
            let (second, gen_off) = cached(&s, id);
            assert!(paints(&shown, cursor), "no cursor on the blink-on frame");
            assert!(!paints(&hidden, cursor), "a cursor on the blink-off frame");
            if gen_on == gen_off {
                assert!(std::sync::Arc::ptr_eq(&first, &second), "the blink rebuilt the pane's shapes");
                compared = true;
                break;
            }
        }
        assert!(compared, "the terminal kept changing");
    }

    #[test]
    fn focus_changes_reuse_the_cached_shapes() {
        let (mut s, id) = settled();
        let mut compared = false;
        for k in 0..20 {
            let at = 2.5 + f64::from(k) * 0.2;
            output(&mut s, at, true);
            let (first, gen_a) = cached(&s, id);
            output(&mut s, at + 0.05, false);
            let (second, gen_b) = cached(&s, id);
            if gen_a == gen_b {
                assert!(std::sync::Arc::ptr_eq(&first, &second), "losing the window's focus rebuilt the pane's shapes");
                compared = true;
                break;
            }
        }
        assert!(compared, "the terminal kept changing");
    }

    /// While cards glide, each pane's moved meshes are written into the buffers of two
    /// frames before: with the default tab animation the tab switch keeps a copy of every
    /// frame's shapes until the next one, so last frame's buffers are still held.
    #[test]
    fn moving_panes_draw_from_kept_buffers() {
        // A command that prints nothing, so only the text written below changes the panes.
        let cfg = Config { command: Some("sleep 1000".into()), ..Config::default() };
        let mut s = TestApp::new(cfg, Vec2::new(1000.0, 800.0));
        for i in 0..40 {
            frame(&mut s, f64::from(i) * 0.05, true);
        }
        assert_ne!(s.app.cfg.tab_animation, crate::config::TabAnimation::None, "the default lets a tab switch start");
        assert!(s.app.frame.moved.is_empty(), "nothing moves in a settled window");
        s.app.pending.push(Action::Split(Axis::Horizontal));
        type Buffers = Vec<Vec<(*const egui::epaint::Vertex, usize, usize)>>;
        // Each moving pane's buffers, frame by frame.
        let mut seen: Vec<HashMap<PaneId, Buffers>> = Vec::new();
        for i in 1..=12 {
            // The same text in every pane every frame, so their meshes have vertices to move.
            for id in s.terminals() {
                let t = s.app.panes.terminal_mut(id).unwrap();
                let mut parser: Processor<StdSyncHandler> = Processor::new();
                parser.advance(&mut *t.term.lock(), b"\x1b[2J\x1b[Hsome text\r\nmore text");
                t.generation += 1;
            }
            frame(&mut s, 2.0 + f64::from(i) * 0.016, true);
            seen.push(s.app.frame.moved.iter().map(|(id, m)| (*id, m.buffers())).collect());
        }
        // A buffer written again keeps its allocation, unless it had to grow (then its
        // vertices move, which isn't a new buffer). A new buffer each frame would fail this.
        let mut compared = 0;
        for w in seen.windows(2) {
            for (id, before) in &w[0] {
                let Some(after) = w[1].get(id) else { continue };
                for (set_before, set_after) in before.iter().zip(after) {
                    for (&(ptr, _, cap), &(ptr_after, len_after, _)) in set_before.iter().zip(set_after) {
                        if cap > 0 && len_after <= cap {
                            assert_eq!(ptr, ptr_after, "pane {id:?} allocated a new buffer: {seen:?}");
                            compared += 1;
                        }
                    }
                }
            }
        }
        assert!(compared > 0, "no pane moved for long enough to reuse its buffers: {seen:?}");
        frame(&mut s, 4.5, true);
        frame(&mut s, 4.6, true);
        assert!(s.app.frame.moved.is_empty(), "the animation is over");
    }

    /// The cursor's background is painted before the pane's glyphs (a neighbour's glyph that
    /// spills into the cell stays visible over the block), its inverted glyph after them.
    #[test]
    fn the_block_cursor_goes_under_the_panes_glyphs() {
        let (mut s, id) = settled();
        let cfg = Config::default();
        let cursor = cfg.cursor_color.gamma_multiply(cfg.background_opacity.max(0.85));
        let step = BLINK_INTERVAL.as_secs_f64();
        for k in 0..20 {
            let on = 2.5 + f64::from(k) * 2.0 * step;
            let shown = output(&mut s, on, true);
            let t = s.app.panes.terminal(id).unwrap();
            let cached = t.shapes();
            let Some(cell) = s.app.frame.cursors.get(&id).cloned().flatten() else { continue };
            // The body's glyph mesh: the second shape of the body.
            let egui::Shape::Mesh(glyphs) = &cell.body(&cached)[1] else { panic!("no glyph mesh") };
            let at = |f: &dyn Fn(&egui::Shape) -> bool| shown.iter().position(|c| f(&c.shape));
            let glyphs_at = at(&|sh| matches!(sh, egui::Shape::Mesh(m) if std::sync::Arc::ptr_eq(m, glyphs)));
            let cursor_at = at(&|sh| matches!(sh, egui::Shape::Mesh(m) if m.vertices.iter().any(|v| v.color == cursor)));
            if let (Some(g), Some(c)) = (glyphs_at, cursor_at) {
                assert!(c < g, "the cursor's background is painted over the pane's glyphs");
                return;
            }
        }
        panic!("never saw the block cursor and the pane's glyphs in one frame");
    }
}
