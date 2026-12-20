//! The title bar's tab strip: its slots, scrolling on phones, and the ghosts of closing tabs.
//! The sidebar draws its vertical strip with the same code. Also here: the strip's state
//! between frames ([`TabStrip`]), each tab's icon and attention dot, and the new-tab button.
//! Attention marks pulse only while the window is focused, settle to a still dot after
//! [`ATTENTION_CYCLES`] pulses, and pulse again when something new asks for the user
//! ([`AttentionSources`]); moving tiles redraw at [`TILE_FPS`].

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::Duration;

use egui::emath::TSTransform;
use egui::{Color32, FontId, Id, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

use crate::agents::model::{AgentKey, AgentKind, Status, tile_phase};
use crate::agents::notify;
use crate::pane::PaneId;
use crate::ui::glide::Glide;
use crate::ui::theme::{HOVER, HOVER_STRONG, Theme, white_alpha};
use crate::ui::widgets::{HoverShape, IconButton};
use crate::ui::{Fling, glide, icons, paint};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::animation::tab_close::{GLYPH, TabDrawn, TabGhost};
use crate::app::chrome::titlebar::{PLUS_SIZE, sidebar_tile_parts};
use crate::app::input::press::HOLD;
use crate::app::workspace::pane_drag::{DropTarget, SPRING_DELAY};
use crate::app::workspace::tab_set::Shown;

const TAB_HEIGHT: f32 = 30.0;
/// Padding between the tab track's edge and the tabs inside it.
pub(in crate::app) const TRACK_PAD: f32 = 3.0;
const MIN_TAB_WIDTH: f32 = 80.0;
const MAX_TAB_WIDTH: f32 = 232.0;
/// Tabs across the track when they keep one width and swipe ([`TabScroll`]): the half tab
/// peeking out at the edge shows there are more.
const SCROLL_TABS_ACROSS: f32 = 2.5;
const TAB_HOVER: Color32 = white_alpha(10);
const TAB_SEPARATOR: Color32 = white_alpha(24);

/// Where the tabs sit this frame: `shown` slots of `size`, starting at `origin` and running
/// right (title bar) or down (sidebar).
pub(in crate::app) struct TabSlots {
    origin: Pos2,
    size: Vec2,
    vertical: bool,
    shown: usize,
    /// Position of the active pill, in slots (it glides between them). `-1.0` is the
    /// Files label, so the pill glides between it and the tabs too.
    pub(super) pill: Option<f32>,
    /// Slots left by closing tabs, still closing up: `(index, fraction of a slot)`. Tabs from
    /// `index` on are pushed along by that much.
    gaps: Vec<(usize, f32)>,
    /// The pill as painted this frame, if it is somewhere other than `pill` (mid close).
    pub(super) pill_shape: Option<Rect>,
    /// The track, when the tabs scroll inside it: tabs are painted and hit only within it.
    pub(super) clip: Option<Rect>,
}

impl TabSlots {
    fn rect(&self, slot: f32) -> Rect {
        let step = if self.vertical { Vec2::new(0.0, self.size.y) } else { Vec2::new(self.size.x, 0.0) };
        // Fractional slots (the gliding pill) ease across a gap rather than jumping it.
        let held: f32 = self.gaps.iter().map(|&(i, f)| f * (slot - i as f32 + 1.0).clamp(0.0, 1.0)).sum();
        Rect::from_min_size(self.origin + step * (slot + held), self.size)
    }

    /// The slot under `pos` (along the strip's direction).
    fn slot_at(&self, pos: Pos2) -> usize {
        let (along, end) = if self.vertical { (pos.y, Rect::bottom as fn(&Rect) -> f32) } else { (pos.x, Rect::right as fn(&Rect) -> f32) };
        (0..self.shown).find(|&k| along < end(&self.rect(k as f32))).unwrap_or(self.shown - 1)
    }

    /// Whether the pill covers the separator at `at` (along the strip), just after slot
    /// `boundary - 1`.
    fn pill_covers(&self, boundary: f32, at: f32) -> bool {
        match self.pill_shape {
            Some(p) if self.vertical => at > p.top() - 1.0 && at < p.bottom() + 1.0,
            Some(p) => at > p.left() - 1.0 && at < p.right() + 1.0,
            None => self.pill.is_some_and(|p| boundary > p - 0.05 && boundary < p + 1.05),
        }
    }

    /// Where the pill is this frame. Between the Files label (`-1.0`) and the first tab it
    /// morphs from the label's rect into the slot's.
    pub(in crate::app) fn pill_rect(&self, label: Rect) -> Option<Rect> {
        let p = self.pill?;
        Some(if p >= 0.0 { self.rect(p) } else { label.lerp_towards(&self.rect(0.0), p + 1.0) })
    }
}

/// The tab strip (title bar or sidebar) between frames: where each tab was drawn, the
/// active-tab pill and closing tabs animating, and the Files tab's dog. Kept by `App` as `chrome.strip`.
pub(in crate::app) struct TabStrip {
    /// Animated position of the active-tab highlight, in tab slots.
    pub(in crate::app) pill_glide: Glide,
    /// Where each title-bar tab was drawn last frame, by tab uid (closes start from there).
    pub(in crate::app) tab_rects: HashMap<u64, TabDrawn>,
    /// Closed tabs still folding away.
    pub(in crate::app) tab_ghosts: Vec<TabGhost>,
    /// Where the Files tab (the directory label, or the sidebar tile) was drawn this frame.
    pub(in crate::app) files_rect: Option<Rect>,
    /// Where the Files tab's dog is in its intro, as the time the intro would have started
    /// (set at launch; moved so the blep plays each time Files is shown), and whether Files
    /// was showing last frame.
    pub(in crate::app) dog_wake: Option<f64>,
    pub(in crate::app) dog_was_active: bool,
    /// Where the Files tab's dog was drawn this frame (the connect handoff's dog glides there).
    pub(in crate::app) dog_rect: Option<Rect>,
    /// Where each visible tab was drawn this frame (title bar or sidebar), by tab uid: where
    /// a dragged pane can be dropped into another tab.
    pub(in crate::app) tab_hits: Vec<(u64, Rect)>,
    /// The title bar or sidebar this frame: dropping a pane on its empty space gives the
    /// pane a tab of its own.
    pub(in crate::app) strip_rect: Option<Rect>,
    /// The title-bar tabs' sideways scroll, on phones.
    pub(in crate::app) scroll: TabScroll,
    /// What the Agents tab's badge showed last (it keeps showing it while it fades out).
    pub(in crate::app) badge: Option<notify::Badge>,
    /// What asks for the user in each tab (its panes that rang or have an agent wanting
    /// them), by tab uid: its attention dot pulses again when something new asks.
    pub(in crate::app) tab_attention: HashMap<u64, AttentionSources<Asking>>,
    /// The agents that need the user, for the Agents tab's badge in the same way.
    pub(in crate::app) badge_attention: AttentionSources<AgentKey>,
}

/// One thing asking for the user in a tab: a pane that rang (or sent a notification), or an
/// agent in one of its panes, in the state it asks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Asking {
    Bell(PaneId),
    /// A pane with an agent wanting the user (one of them may be working again, unlooked at).
    AgentPane(PaneId),
    Agent(AgentKey, Status),
}

/// What asks for the user's attention, and a generation that moves on each time something
/// asks that wasn't asking when last updated: an attention mark's pulse (see
/// [`attention_phase`]) starts over then, and only then, whether the count went up or one
/// source took another's place.
#[derive(Debug)]
pub(in crate::app) struct AttentionSources<K> {
    asking: HashSet<K>,
    generation: u64,
}

impl<K> Default for AttentionSources<K> {
    fn default() -> Self {
        Self { asking: HashSet::new(), generation: 0 }
    }
}

impl<K: Eq + Hash> AttentionSources<K> {
    /// Takes what asks now (`now`, gathered by the caller); returns the generation, moved on
    /// if any of it is new. Nothing asking costs no allocation.
    pub(in crate::app) fn update(&mut self, now: Vec<K>) -> u64 {
        if now.iter().any(|k| !self.asking.contains(k)) {
            self.generation += 1;
        }
        self.asking.clear();
        self.asking.extend(now);
        self.generation
    }

    /// Whether anything asks (the mark shows).
    pub(in crate::app) fn any(&self) -> bool {
        !self.asking.is_empty()
    }

    pub(in crate::app) fn generation(&self) -> u64 {
        self.generation
    }
}

/// Title-bar tabs that keep one width, [`SCROLL_TABS_ACROSS`] to the track, and swipe
/// sideways like a scroll view with no scroll bar (`platform::WINDOW.scroll_tabs`). A swipe
/// flings on after the finger lifts; a long press then drag reorders instead; and a newly
/// shown tab scrolls into view.
pub(in crate::app) struct TabScroll {
    pub(in crate::app) on: bool,
    /// How far the tabs are scrolled, in points from the first tab.
    pub(in crate::app) offset: f32,
    /// The finger's speed while it swipes, in points a second (positive scrolls toward later
    /// tabs): what the fling starts at.
    velocity: f32,
    /// Scrolling on after a swipe (`ui::Fling`, as every list does).
    fling: Option<Fling>,
    /// Easing toward this offset to bring the active tab into view.
    target: Option<f32>,
    /// A swipe is underway (the finger is down and moved off a tab).
    swiping: bool,
    /// The drag under way began with a long press: it moves the tab instead.
    reordering: bool,
    /// The tab last brought into view (by uid), and the layout it was brought into view in
    /// (tab count, tab width): a new tab, or the strip laid out again (the window reaching
    /// its size at launch), brings the active tab into view again.
    revealed: Option<(u64, usize, u32)>,
}

impl TabScroll {
    pub(in crate::app) fn new(on: bool) -> Self {
        TabScroll { on, offset: 0.0, velocity: 0.0, fling: None, target: None, swiping: false, reordering: false, revealed: None }
    }

    /// Advances the scroll one frame, with slots `width` apart, `max` the furthest it goes
    /// and `view` the track's inner width, and returns the offset. `active` is the shown
    /// tab's slot and uid.
    fn advance(&mut self, ctx: &egui::Context, width: f32, view: f32, max: f32, tabs: usize, active: Option<(usize, u64)>) -> f32 {
        let animate = glide::animations(ctx);
        let (down, delta, speed, dt) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.delta().x, i.pointer.velocity().x, i.stable_dt.min(0.1)));
        if let Some((slot, uid)) = active
            && self.revealed != Some((uid, tabs, width.to_bits()))
        {
            self.revealed = Some((uid, tabs, width.to_bits()));
            let left = slot as f32 * width;
            let to = if left < self.offset {
                Some(left)
            } else if left + width > self.offset + view {
                Some(left + width - view)
            } else {
                None
            };
            if let Some(to) = to {
                self.fling = None;
                if animate { self.target = Some(to) } else { self.offset = to }
            }
        }
        if self.swiping {
            if down {
                self.offset -= delta;
                self.velocity = -speed;
                self.target = None;
            } else {
                self.swiping = false;
                self.fling = Fling::start(ctx, self.velocity);
            }
        } else if let Some(to) = self.target {
            self.offset += (to - self.offset) * (dt * 14.0).min(1.0);
            if (to - self.offset).abs() < 0.5 {
                self.offset = to;
                self.target = None;
            }
            ctx.request_repaint();
        } else if let Some(fling) = &mut self.fling {
            self.offset += fling.step(ctx, dt);
            if fling.done() {
                self.fling = None;
            }
        }
        if !down {
            self.reordering = false;
        }
        let clamped = self.offset.clamp(0.0, max);
        if clamped != self.offset {
            self.offset = clamped;
            self.fling = None;
        }
        self.offset
    }
}

impl App {
    /// Start closed tabs' animations on their first frame and drop finished ones.
    pub(super) fn advance_tab_ghosts(&mut self, ctx: &egui::Context, now: f64) {
        if !glide::animations(ctx) {
            self.chrome.strip.tab_ghosts.clear();
            return;
        }
        for g in &mut self.chrome.strip.tab_ghosts {
            g.start.get_or_insert(now);
        }
        self.chrome.strip.tab_ghosts.retain(|g| !g.done(now));
        if !self.chrome.strip.tab_ghosts.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Closed tabs going into their ×. A background tab (tint, icon and title) is painted as
    /// it was and then scaled, as one piece, toward the × center; the active tab's title and
    /// icon fade under the folding pill (painted already). The × itself goes last.
    pub(super) fn paint_tab_ghosts(&self, ui: &Ui, now: f64, theme: &Theme) {
        let painter = ui.painter();
        for g in &self.chrome.strip.tab_ghosts {
            let (f, d) = (g.frame(now), &g.drawn);
            if f.scale > 0.0 && (f.content > 0.0 || f.tint > 0.0) {
                let start = painter.add(Shape::Noop);
                if f.tint > 0.0 {
                    let fill = TAB_HOVER.gamma_multiply(f.tint);
                    painter.rect_filled(d.rect.shrink(1.0), 8, fill);
                    painter.rect_stroke(d.rect.shrink(1.0), 8, Stroke::new(1.0_f32, TAB_SEPARATOR.gamma_multiply(f.tint * 0.6)), StrokeKind::Inside);
                }
                if f.content > 0.0 {
                    let mut p = painter.clone();
                    p.multiply_opacity(f.content);
                    icons::app_tile(&p, d.icon, &g.process, g.mark.as_deref(), None);
                    let color = if d.active { theme.text_bright } else { theme.text_dim };
                    let right = if self.chrome.strip.scroll.on { d.rect.right() - 10.0 } else { d.close.left() - 2.0 };
                    let width = right - d.text_left;
                    paint::faded_text(&p, Pos2::new(d.text_left, d.rect.center().y), &g.title, FontId::proportional(13.5), color, width, 26.0);
                }
                let end = painter.add(Shape::Noop);
                if f.scale < 1.0 {
                    // Scale about the × center: x' = s·x + (1 − s)·pivot.
                    let shrink = TSTransform::new(g.pivot().to_vec2() * (1.0 - f.scale), f.scale);
                    ui.ctx().graphics_mut(|l| l.entry(painter.layer_id()).transform_range(start, end, shrink));
                }
            }
            if f.glyph > 0.0 {
                let r = Rect::from_center_size(g.pivot(), Vec2::splat(GLYPH * f.glyph_scale));
                icons::icon_close(painter, r, theme.text_bright.gamma_multiply(f.glyph));
            }
        }
    }

    /// Lays out the terminal tabs in a recessed segmented-control style track between `x`
    /// and `right`, paints the track, and advances the pill toward the active tab (or the
    /// Files label).
    /// Slots left by closing tabs count as part-tabs while they close up, so the other tabs
    /// widen and the track narrows smoothly.
    pub(super) fn horizontal_tab_slots(&mut self, ui: &Ui, x: f32, right: f32, cy: f32, now: f64) -> TabSlots {
        let gaps: Vec<(usize, f32)> = self.chrome.strip.tab_ghosts.iter().map(|g| (g.index, g.frame(now).gap)).filter(|&(_, f)| f > 0.0).collect();
        let held: f32 = gaps.iter().map(|&(_, f)| f).sum();
        let n = self.tabs.len();
        let avail = (right - x - 2.0 * TRACK_PAD).max(MIN_TAB_WIDTH);
        if self.chrome.strip.scroll.on {
            return self.scrolling_tab_slots(ui, x, cy, avail, held, gaps);
        }
        let width = (avail / (n as f32 + held).max(1.0)).clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
        let visible = ((avail / width - held).floor() as usize).clamp(1, n.max(1));
        let across = (visible.min(n) as f32 + held).max(1.0).min(avail / width);
        let track = Rect::from_min_size(
            Pos2::new(x, cy - TAB_HEIGHT / 2.0 - TRACK_PAD),
            Vec2::new(width * across + 2.0 * TRACK_PAD, TAB_HEIGHT + 2.0 * TRACK_PAD),
        );
        let mut slots = self.tab_track(ui, track, Vec2::new(width, TAB_HEIGHT), visible, false);
        slots.gaps = gaps;
        slots
    }

    /// [`horizontal_tab_slots`](Self::horizontal_tab_slots) with tabs of one width, two and a
    /// half to the `avail`-wide track, all of them laid out and scrolled by [`TabScroll`].
    fn scrolling_tab_slots(&mut self, ui: &Ui, x: f32, cy: f32, avail: f32, held: f32, gaps: Vec<(usize, f32)>) -> TabSlots {
        let n = self.tabs.len();
        let width = avail / SCROLL_TABS_ACROSS;
        let max = (width * (n as f32 + held) - avail).max(0.0);
        let active = self.tabs.shown_tab().map(|i| (i, self.tabs[i].uid));
        let offset = self.chrome.strip.scroll.advance(ui.ctx(), width, avail, max, n, active);
        let across = (n as f32 + held).clamp(1.0, SCROLL_TABS_ACROSS);
        let track = Rect::from_min_size(
            Pos2::new(x, cy - TAB_HEIGHT / 2.0 - TRACK_PAD),
            Vec2::new(width * across + 2.0 * TRACK_PAD, TAB_HEIGHT + 2.0 * TRACK_PAD),
        );
        let mut slots = self.tab_track(ui, track, Vec2::new(width, TAB_HEIGHT), n, false);
        slots.origin.x -= offset;
        slots.gaps = gaps;
        slots.clip = Some(track.shrink(1.0));
        slots
    }

    /// Paints `track` (holding `visible` slots of `size`) and advances the pill toward the
    /// active tab, or the Files label.
    pub(in crate::app) fn tab_track(&mut self, ui: &Ui, track: Rect, size: Vec2, visible: usize, vertical: bool) -> TabSlots {
        let ctx = ui.ctx().clone();
        paint::tab_track(ui.painter(), track, self.cfg.background, self.cfg.background_opacity);
        let shown = visible.min(self.tabs.len());
        let target = match self.tabs.shown() {
            Some(Shown::Home) => Some(-1.0),
            Some(Shown::Tab(i)) => (i < shown).then_some(i as f32),
            None => None,
        };
        // While the active tab closes, the pill's path is the close animation's: be at the
        // new tab already when it hands back.
        let folding = self.chrome.strip.tab_ghosts.iter().any(|g| g.drawn.active);
        let pill = target.map(|t| {
            if folding {
                self.chrome.strip.pill_glide.snap(&ctx, t);
                t
            } else {
                self.chrome.strip.pill_glide.value(&ctx, t)
            }
        });
        let origin = track.min + Vec2::splat(TRACK_PAD);
        TabSlots { origin, size, vertical, shown, pill, gaps: Vec::new(), pill_shape: None, clip: None }
    }

    /// The terminal tabs, drawn into `slots` over the track and pill.
    pub(in crate::app) fn tab_strip(&mut self, ui: &Ui, slots: &TabSlots, theme: &Theme) {
        self.update_tab_attention();
        self.chrome.strip.tab_rects.clear();
        self.chrome.strip.tab_hits.clear();
        for i in 0..slots.shown {
            if self.tab_item(ui, slots, i, theme) {
                break;
            }
        }
        // A pane dragged onto the strip's empty space: a dashed slot for its new tab, just
        // past the last one (or, with no room, around the whole track).
        if self.input.pane_drag.as_ref().is_some_and(|d| d.over == Some(DropTarget::NewTab)) && slots.shown > 0 {
            let next = slots.rect(slots.shown as f32).shrink(1.0);
            let r = match self.chrome.strip.strip_rect {
                Some(strip) if strip.contains_rect(next) => next,
                _ => slots.rect(0.0).union(slots.rect(slots.shown as f32 - 1.0)),
            };
            dashed_slot(ui.painter(), r, theme);
        }
    }

    /// Marks a tab a pane is dragged over: tinted, with a bar filling up until it opens.
    fn paint_tab_drop_hint(&self, ui: &Ui, uid: u64, r: Rect, theme: &Theme) {
        let Some(d) = self.input.pane_drag.as_ref().filter(|d| d.over == Some(DropTarget::Tab(uid))) else { return };
        let painter = ui.painter();
        painter.rect_filled(r.shrink(1.0), 8, HOVER_STRONG);
        if let Some((_, since)) = d.hover.filter(|(u, _)| *u == uid) {
            let now = ui.input(|i| i.time);
            let f = (((now - since) / SPRING_DELAY) as f32).clamp(0.0, 1.0);
            let track = Rect::from_min_max(Pos2::new(r.left() + 10.0, r.bottom() - 4.0), Pos2::new(r.right() - 10.0, r.bottom() - 2.0));
            painter.rect_filled(track, 1, TAB_SEPARATOR);
            painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * f, track.bottom())), 1, theme.text_bright);
        }
    }

    /// One tab: icon (or pane deck), title, hover close button (not on phones); click to show,
    /// drag to reorder.
    /// In the vertical (sidebar) strip a tab is just a large icon, its title a tooltip.
    /// Returns `true` if the tabs were reordered (the rest of the strip is drawn next frame).
    fn tab_item(&mut self, ui: &Ui, slots: &TabSlots, i: usize, theme: &Theme) -> bool {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        let r = slots.rect(i as f32);
        let uid = self.tabs[i].uid;
        let resp = ui.interact(r, Id::new(("tab", uid)), Sense::click_and_drag());
        if self.tab_drag(&ctx, &resp, slots, i) {
            return true;
        }
        self.chrome.strip.tab_hits.push((uid, slots.clip.map_or(r, |c| r.intersect(c))));
        let active = self.tabs.shown_tab() == Some(i);
        let hovered = resp.hovered();
        if !active && hovered {
            painter.rect_filled(r.shrink(1.0), 8, TAB_HOVER);
        }
        self.paint_tab_drop_hint(ui, uid, r, theme);
        // The icon deck turns toward the focused pane; the tab's label is then read once, and
        // borrowed, for its icon and its title.
        let deck = self.tabs[i].deck_cards(&ctx, |id| id);
        let header = self.tab_header_pane(&self.tabs[i]);
        let (title, process) = self.pane_label(header);
        let (mark, title) = icons::title_mark(process, &title);
        let tile = self.pane_tile(&ctx, header, (process, mark));

        self.tab_separator(painter, slots, i, r);
        let parts = TabParts { r, uid, active, hovered, title, deck: &deck, tile };
        // The title borrows `self`, so the steps only draw and say what the tab was asked to
        // do; it is done once they have let go of the label.
        let click = if slots.vertical {
            self.sidebar_tab(ui, &resp, &parts, theme)
        } else {
            let (drawn, click) = self.title_bar_tab(ui, &resp, &parts, theme);
            self.chrome.strip.tab_rects.insert(uid, drawn);
            click
        };
        match click {
            Some(TabClick::Close) => self.pending.push(Action::CloseTab(i)),
            Some(TabClick::Show) => self.show_tab(i),
            None => {}
        }
        false
    }

    /// Tab `i`'s drag: on phones a swipe scrolls the strip unless the press was held a moment;
    /// otherwise it reorders. Returns `true` if the tabs were reordered; a drag starting shows the tab.
    fn tab_drag(&mut self, ctx: &egui::Context, resp: &Response, slots: &TabSlots, i: usize) -> bool {
        // Scrolling tabs swipe the strip when dragged, unless held a moment first.
        let scroll = slots.clip.is_some();
        if scroll && resp.drag_started_by(PointerButton::Primary) {
            let now = ctx.input(|i| i.time);
            let held = ctx.input(|i| i.pointer.press_start_time()).is_some_and(|t| now - t >= HOLD);
            self.chrome.strip.scroll.reordering = held;
            self.chrome.strip.scroll.swiping = !held;
        }
        let reorders = !scroll || self.chrome.strip.scroll.reordering;
        if reorders
            && resp.dragged_by(PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let target = slots.slot_at(pos);
            if target != i {
                self.tabs.move_tab(i, target);
                ctx.request_repaint();
                return true;
            }
        }
        if reorders && resp.drag_started_by(PointerButton::Primary) {
            self.show_tab(i);
        }
        false
    }

    /// The hairline separator after tab `i` (rect `r`), hidden wherever the pill covers it.
    fn tab_separator(&self, painter: &egui::Painter, slots: &TabSlots, i: usize, r: Rect) {
        // Hairline separators between neighbours, hidden wherever the pill covers them.
        let boundary = (i + 1) as f32;
        let covered = slots.pill_covers(boundary, if slots.vertical { r.bottom() } else { r.right() });
        if i + 1 < slots.shown && !covered {
            let seg = if slots.vertical {
                let sy = r.bottom();
                [Pos2::new(r.center().x - 10.0, sy), Pos2::new(r.center().x + 10.0, sy)]
            } else {
                let sx = r.right();
                [Pos2::new(sx, r.center().y - 8.0), Pos2::new(sx, r.center().y + 8.0)]
            };
            painter.line_segment(seg, Stroke::new(1.0_f32, TAB_SEPARATOR));
        }
    }

    /// A sidebar tab: a large icon (or pane deck) with the title underneath. Returns its click.
    fn sidebar_tab(&self, ui: &Ui, resp: &Response, tab: &TabParts<'_>, theme: &Theme) -> Option<TabClick> {
        let painter = ui.painter();
        // A large icon (or pane deck) with the title underneath.
        let (icon, text) = sidebar_tile_parts(tab.r);
        // A tad smaller than the tile's icon square, leaving room for the deck to fan out.
        let icon = Rect::from_center_size(icon.center(), icon.size() * 0.84);
        self.tab_icon(painter, tab.deck, tab.tile, icon, icons::SIDEBAR_STACK_STEP, true);
        if let Some(generation) = self.tab_attention(tab.uid) {
            let pulse = attention_phase(ui.ctx(), Id::new(("tab-attention", tab.uid)), self.cfg.animations, generation);
            paint_attention(painter, icon.left_top() + Vec2::splat(2.0), self.cfg.attention_color(), theme, pulse);
        }
        let color = if tab.active { theme.text_bright } else { theme.text_dim };
        paint::caption(painter, text, tab.title, FontId::proportional(12.0), color);
        let resp = resp.clone().on_hover_text(tab.title);
        TabClick::of(&resp, false)
    }

    /// A title-bar tab: icon (or pane deck), title, attention dot, hover close button. Returns where it was drawn and its click.
    fn title_bar_tab(&self, ui: &Ui, resp: &Response, tab: &TabParts<'_>, theme: &Theme) -> (TabDrawn, Option<TabClick>) {
        let painter = ui.painter();
        let TabParts { r, uid, active, hovered, title, deck, tile } = *tab;
        let icon = Rect::from_center_size(Pos2::new(r.left() + 19.0, r.center().y), Vec2::splat(20.0));
        let text_left = self.tab_icon(painter, deck, tile, icon, icons::STACK_STEP, false);
        let close_r = Rect::from_center_size(Pos2::new(r.right() - 15.0, r.center().y), Vec2::splat(18.0));
        // Phones have no hover (a tap counts as one), so no ×: tabs close from the pane
        // header's × instead, and the title gets the whole tab.
        let closable = !self.chrome.strip.scroll.on;
        let text_right = if closable && hovered { close_r.left() - 2.0 } else { r.right() - 10.0 };
        let title_color = if active { theme.text_bright } else { theme.text_dim };
        paint::faded_text(painter, Pos2::new(text_left, r.center().y), title, FontId::proportional(13.5), title_color, text_right - text_left, 26.0);
        let drawn = TabDrawn { rect: r, close: close_r, icon, text_left, active };

        if let Some(generation) = self.tab_attention(uid) {
            let pulse = attention_phase(ui.ctx(), Id::new(("tab-attention", uid)), self.cfg.animations, generation);
            paint_attention(painter, icon.left_top() + Vec2::splat(1.0), self.cfg.attention_color(), theme, pulse);
        }

        // Close button only on hover, like Safari/Finder tabs.
        let close_clicked = closable
            && (hovered || ui.rect_contains_pointer(close_r))
            && IconButton::new(close_r, Id::new(("tab-close", uid)), theme.text_dim, theme.text_bright)
                .icon_rect(close_r.shrink(3.0))
                .hover(HoverShape::Circle(9.0), HOVER_STRONG)
                .show(ui, painter, icons::icon_close);
        (drawn, TabClick::of(resp, close_clicked))
    }

    /// The app tile pane `id` shows in its tab's icon deck: its process, title mark and
    /// animation phase (see [`Self::pane_tile`]).
    fn deck_card(&self, ctx: &egui::Context, id: PaneId) -> Tile<'_> {
        let (title, process) = self.pane_label(id);
        // Only a terminal's title is borrowed, and only a terminal's carries a mark (the
        // other kinds' processes never do, see `icons::title_mark`).
        let mark = match title {
            Cow::Borrowed(title) => icons::title_mark(process, title).0,
            Cow::Owned(_) => None,
        };
        self.pane_tile(ctx, id, (process, mark))
    }

    /// The tile for pane `id`, whose own label is `label` (process and title mark): a pane
    /// showing a pipeline gets the pipeline's tile, moving while it runs (see [`tab_tile`]).
    fn pane_tile<'a>(&'a self, ctx: &egui::Context, id: PaneId, label: (&'a str, Option<&'a str>)) -> Tile<'a> {
        tab_tile(label, self.pane_pipeline(id), glide::animations(ctx), tile_time(ctx.input(|i| i.time)))
    }

    /// The tab's icon: the focused pane's app tile, or a deck with one card per pane (focused
    /// on top, up to 3 peeking out behind, each `step` further). With `center`, the whole deck
    /// is centered on `icon` rather than fanning out from it. `deck` is each pane and its
    /// card's depth (see [`Tab::deck_cards`]), `tile` the tab's own (see [`Self::pane_tile`]).
    /// A running pipeline's tile keeps the strip repainting while it moves, [`TILE_FPS`] times a second.
    /// Returns where the title text starts.
    ///
    /// [`Tab::deck_cards`]: crate::app::workspace::tab::Tab::deck_cards
    fn tab_icon(&self, painter: &egui::Painter, deck: &[(PaneId, f32)], tile: Tile<'_>, icon: Rect, step: Vec2, center: bool) -> f32 {
        let ctx = painter.ctx();
        let mut text_left = icon.right() + 9.0;
        let moving = if deck.len() > 1 {
            let cards: Vec<(&str, Option<&str>, Option<f32>, f32)> = deck
                .iter()
                .map(|&(id, depth)| {
                    let (process, mark, phase) = self.deck_card(ctx, id);
                    (process, mark, phase, depth)
                })
                .collect();
            let behind = (cards.len() as f32 - 1.0).min(icons::STACK_DEPTH - 1.0);
            let icon = if center { icon.translate(-step * behind / 2.0) } else { icon };
            icons::icon_stack(painter, icon, &cards, step);
            text_left += step.x * behind;
            cards.iter().any(|c| c.2.is_some())
        } else {
            let (process, mark, phase) = tile;
            icons::app_tile(painter, icon, process, mark, phase);
            phase.is_some()
        };
        if moving {
            ctx.request_repaint_after(until_next_tile_frame(ctx.input(|i| i.time)));
        }
        text_left
    }

    /// What asks for the user in tab `i`: each pane that rang the bell or sent a notification
    /// the user hasn't seen, and each pane showing an agent that finished or started needing
    /// you since it was last looked at (agents over ssh rarely ring the local bell), with each
    /// of its agents that is done or needs you, in that state: a new agent, or one needing you
    /// again, is something new asking.
    fn tab_attention_sources(&self, i: usize) -> Vec<Asking> {
        let mut out = Vec::new();
        // Not the sticky pane, which every tab has.
        for id in self.tabs[i].root.iter().filter(|&id| !self.is_sticky(id)) {
            if self.panes.terminal(id).is_some_and(|t| t.attention) {
                out.push(Asking::Bell(id));
            }
            if self.agents.tracker.wants_you(id) {
                out.push(Asking::AgentPane(id));
                // An unseen agent that went back to work still lights the tab but asks for nothing.
                let wanting = self.agents.tracker.unseen_in(id).filter(|a| matches!(a.status, Status::NeedsYou | Status::Done));
                out.extend(wanting.map(|a| Asking::Agent(a.pane, a.status)));
            }
        }
        out
    }

    /// Brings every tab's attention sources up to date, drawn or not (a reorder ends the strip
    /// early), and forgets closed tabs'.
    fn update_tab_attention(&mut self) {
        for i in 0..self.tabs.len() {
            let now = self.tab_attention_sources(i);
            let uid = self.tabs[i].uid;
            self.chrome.strip.tab_attention.entry(uid).or_default().update(now);
        }
        let tabs = &self.tabs;
        self.chrome.strip.tab_attention.retain(|uid, _| tabs.all().any(|t| t.uid == *uid));
    }

    /// Tab `uid`'s attention generation, while something in it asks for the user (its dot shows).
    fn tab_attention(&self, uid: u64) -> Option<u64> {
        self.chrome.strip.tab_attention.get(&uid).filter(|a| a.any()).map(AttentionSources::generation)
    }

    pub(super) fn new_tab_button(&mut self, ui: &Ui, rect: Rect, cy: f32, theme: &Theme) {
        let plus = Rect::from_center_size(Pos2::new(rect.right() - 14.0 - PLUS_SIZE / 2.0, cy), Vec2::splat(PLUS_SIZE));
        if IconButton::new(plus, Id::new("new-tab"), theme.text, theme.text_bright).hover(HoverShape::Rounded(8), HOVER).show(
            ui,
            ui.painter(),
            icons::icon_plus,
        ) {
            self.pending.push(Action::NewTab);
        }
    }
}

/// One pulse of the attention dot, in seconds.
pub(in crate::app) const ATTENTION_PULSE: f64 = 1.6;

/// How many pulses the attention dot and the Agents tab's badge give before they settle to a
/// still dot (the dot stays until the tab is looked at).
pub(in crate::app) const ATTENTION_CYCLES: f64 = 3.0;

/// How often a pulse is redrawn: ~30 fps is plenty for a slow pulse.
const PULSE_FRAME: Duration = Duration::from_millis(33);

/// Where an attention mark is in its pulse (see [`attention_phase`]): when it started, and
/// the attention generation it is pulsing for.
#[derive(Clone, Copy)]
struct Pulse {
    start: Option<f64>,
    generation: u64,
}

/// Where attention mark `id` (a tab's dot, the Agents badge) is in its pulse, 0 to 1, or
/// `None` while it is still: `animate` off, the window not focused, or done pulsing. It
/// pulses [`ATTENTION_CYCLES`] times, counted from the first frame it shows in a focused
/// window, for each `generation` of its [`AttentionSources`]: something new asking for the
/// user starts it over, and nothing else does (not a pass it wasn't drawn in). Asks for the
/// next pulse frame only while it returns `Some`, so a still mark costs no frames.
pub(super) fn attention_phase(ctx: &egui::Context, id: Id, animate: bool, generation: u64) -> Option<f32> {
    let now = ctx.input(|i| i.time);
    let focused = ctx.input(|i| i.focused);
    let mut pulse = match ctx.data_mut(|d| d.get_temp::<Pulse>(id)) {
        Some(p) if p.generation == generation => p,
        _ => Pulse { start: None, generation },
    };
    if animate && focused && pulse.start.is_none() {
        pulse.start = Some(now);
    }
    ctx.data_mut(|d| d.insert_temp(id, pulse));
    if !animate || !focused {
        return None;
    }
    let t = now - pulse.start?;
    if t >= ATTENTION_CYCLES * ATTENTION_PULSE {
        return None;
    }
    ctx.request_repaint_after(PULSE_FRAME);
    Some(glide::cycle_phase(t, ATTENTION_PULSE))
}

/// The dot on a tab whose program is waiting for the user, on its icon's top-left corner and
/// ringed so it stands out on the icon and the active pill. While `pulse` is `Some` (see
/// [`attention_phase`]), it gently swells and sends out a fading ring each [`ATTENTION_PULSE`];
/// after that it is a still dot.
fn paint_attention(painter: &egui::Painter, center: Pos2, color: Color32, theme: &Theme, pulse: Option<f32>) {
    let mut radius = 4.0;
    if let Some(phase) = pulse {
        painter.circle_filled(center, radius + 5.0 * phase, color.gamma_multiply(0.4 * (1.0 - phase)));
        radius += 0.6 * (phase * std::f32::consts::TAU).sin();
    }
    painter.circle(center, radius, color, Stroke::new(1.5_f32, theme.window));
}

/// Where a pane dropped on the tab strip's empty space would open: a faint, dashed slot.
fn dashed_slot(painter: &egui::Painter, r: Rect, theme: &Theme) {
    // Rounded like the tabs (and their hover tint).
    painter.rect_filled(r, 8, TAB_HOVER);
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut outline, r.shrink(0.5), egui::epaint::CornerRadiusF32::same(8.0));
    if let Some(&first) = outline.first() {
        outline.push(first);
    }
    let stroke = Stroke::new(1.0_f32, theme.text_dim);
    painter.extend(Shape::dashed_line(&outline, stroke, 4.0, 3.0));
}

/// An app tile to draw: process, title mark, and animation phase (see [`icons::app_tile`]).
type Tile<'a> = (&'a str, Option<&'a str>, Option<f32>);

/// How many times a second a moving tab tile is redrawn.
const TILE_FPS: f64 = 10.0;

/// `time` held to the start of its tile frame: a moving tile changes only [`TILE_FPS`] times a second.
fn tile_time(time: f64) -> f64 {
    (time * TILE_FPS).floor() / TILE_FPS
}

/// How long from `time` until the next tile frame.
fn until_next_tile_frame(time: f64) -> Duration {
    Duration::from_secs_f64((tile_time(time) + 1.0 / TILE_FPS - time).max(0.001))
}

/// What a click on a tab asks for.
enum TabClick {
    Close,
    Show,
}

impl TabClick {
    /// A middle click (or `close`, the × clicked) closes the tab; a primary click shows it.
    fn of(resp: &Response, close: bool) -> Option<Self> {
        if close || resp.clicked_by(PointerButton::Middle) {
            Some(TabClick::Close)
        } else if resp.clicked_by(PointerButton::Primary) {
            Some(TabClick::Show)
        } else {
            None
        }
    }
}

/// What one tab draws this frame, for the step that paints it: its rect, uid, whether it is
/// the shown tab or hovered, its title, icon deck and tile.
#[derive(Clone, Copy)]
struct TabParts<'a> {
    r: Rect,
    uid: u64,
    active: bool,
    hovered: bool,
    title: &'a str,
    deck: &'a [(PaneId, f32)],
    tile: Tile<'a>,
}

/// The tile for a pane labelled `label` (its process and title mark) that shows a pipeline in
/// state `pipeline`, if it shows one: the pipeline's tile then (a pane attached to one runs
/// `ssh`), moving (at [`TILE_FPS`]; pass [`tile_time`]) while the pipeline runs and `animate` is on, at `time` seconds. Otherwise
/// its own, still.
fn tab_tile<'a>(label: (&'a str, Option<&'a str>), pipeline: Option<Status>, animate: bool, time: f64) -> Tile<'a> {
    match pipeline {
        Some(status) => (icons::PIPELINE_PROCESS, None, tile_phase(AgentKind::Pipeline, status, animate, time)),
        None => (label.0, label.1, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_showing_a_pipeline_gets_its_tile_moving_while_it_runs() {
        // The pane runs ssh (attached to the pipeline's session); its tab shows the pipeline.
        let label = ("ssh", Some("✳"));
        let running = Status::Working;
        let (process, mark, phase) = tab_tile(label, Some(running), true, 0.4);
        assert_eq!((process, mark), (icons::PIPELINE_PROCESS, None));
        assert_eq!(phase, Some(icons::pipeline_phase(0.4)));
        // Still when animations are off, or once it stops running.
        assert_eq!(tab_tile(label, Some(running), false, 0.4), (icons::PIPELINE_PROCESS, None, None));
        assert_eq!(tab_tile(label, Some(Status::Idle), true, 0.4), (icons::PIPELINE_PROCESS, None, None));
        // Any other pane keeps its own tile, still.
        assert_eq!(tab_tile(label, None, true, 0.4), ("ssh", Some("✳"), None));
    }

    /// One pass at `time` in a window that is `focused`: what `attention_phase` says for
    /// `animate`, and how long the pass asks to wait for the next one.
    fn pass(ctx: &egui::Context, time: f64, focused: bool, call: Option<bool>) -> (Option<f32>, Duration) {
        pass_at(ctx, time, focused, call.map(|animate| (animate, 1)))
    }

    /// As [`pass`], with the mark's attention `generation` too.
    fn pass_at(ctx: &egui::Context, time: f64, focused: bool, call: Option<(bool, u64)>) -> (Option<f32>, Duration) {
        let mut phase = None;
        let input = egui::RawInput { time: Some(time), focused, ..Default::default() };
        let out = ctx.run(input, |ctx| {
            if let Some((animate, generation)) = call {
                phase = attention_phase(ctx, Id::new("mark"), animate, generation);
            }
        });
        (phase, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
    }

    /// A context past its first passes (a fresh one asks to repaint at once, for its own sake).
    fn warm() -> egui::Context {
        let ctx = egui::Context::default();
        for k in 0..3 {
            pass(&ctx, f64::from(k) * 0.01 - 1.0, true, None);
        }
        ctx
    }

    #[test]
    fn an_unfocused_window_does_not_pulse() {
        let ctx = warm();
        for k in 0..10 {
            assert_eq!(pass(&ctx, f64::from(k) * 0.05, false, Some(true)), (None, Duration::MAX));
        }
    }

    #[test]
    fn a_pulse_settles_after_its_cycles() {
        let ctx = warm();
        let end = ATTENTION_CYCLES * ATTENTION_PULSE;
        for k in 0..((end + 1.0) / 0.05) as u32 {
            let t = f64::from(k) * 0.05;
            let (phase, delay) = pass(&ctx, t, true, Some(true));
            if t < end - 1e-9 {
                assert!(phase.is_some() && delay <= PULSE_FRAME, "t {t}: {phase:?} {delay:?}");
            } else if t > end + 1e-9 {
                assert_eq!((phase, delay), (None, Duration::MAX), "t {t}");
            }
        }
    }

    #[test]
    fn a_mark_not_drawn_for_a_while_stays_settled() {
        // The strip stops early after a reorder, so a tab's dot can miss passes: that alone
        // doesn't pulse it again.
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        assert_eq!(pass(&ctx, t, true, None).0, None);
        assert_eq!(pass(&ctx, t + 0.05, true, None).0, None);
        assert_eq!(pass_at(&ctx, t + 0.1, true, Some((true, 1))), (None, Duration::MAX));
    }

    /// Passes 0.05 s apart from `t`, at `generation`, until the pulse has settled; the time after.
    fn settle_at(ctx: &egui::Context, mut t: f64, generation: u64) -> f64 {
        let end = t + ATTENTION_CYCLES * ATTENTION_PULSE + 0.5;
        while t < end {
            pass_at(ctx, t, true, Some((true, generation)));
            t += 0.05;
        }
        assert_eq!(pass_at(ctx, t, true, Some((true, generation))), (None, Duration::MAX), "settled");
        t + 0.05
    }

    #[test]
    fn a_new_generation_pulses_again() {
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        let (phase, delay) = pass_at(&ctx, t, true, Some((true, 2)));
        assert!(phase.is_some_and(|p| p < 0.01) && delay <= PULSE_FRAME, "{phase:?} {delay:?}");
        settle_at(&ctx, t + 0.05, 2);
    }

    #[test]
    fn a_new_generation_unfocused_stays_quiet_until_focused() {
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        for k in 0..5 {
            assert_eq!(pass_at(&ctx, t + f64::from(k) * 0.05, false, Some((true, 2))), (None, Duration::MAX));
        }
        assert!(pass_at(&ctx, t + 0.25, true, Some((true, 2))).0.is_some(), "pulses once focused");
    }

    #[test]
    fn sources_move_on_only_when_something_new_asks() {
        let mut a = AttentionSources::<u32>::default();
        assert_eq!(a.update(Vec::new()), 0);
        assert!(!a.any());
        let first = a.update(vec![1]);
        assert!(first > 0 && a.any());
        assert_eq!(a.update(vec![1]), first, "the same one still asking");
        let more = a.update(vec![1, 2]);
        assert!(more > first, "a second asks");
        assert_eq!(a.update(vec![2]), more, "one looked at");
        let swapped = a.update(vec![3]);
        assert!(swapped > more, "one clears as another asks: the count stays 1, but it is new");
        assert_eq!(a.update(Vec::new()), swapped);
        assert!(!a.any());
        assert!(a.update(vec![3]) > swapped, "asking again after it was looked at is new");
    }

    #[test]
    fn animations_off_never_pulse() {
        let ctx = warm();
        for k in 0..10 {
            assert_eq!(pass(&ctx, f64::from(k) * 0.05, true, Some(false)), (None, Duration::MAX));
        }
    }

    #[test]
    fn tile_frames_hold_ten_a_second() {
        assert!((tile_time(1.23) - 1.2).abs() < 1e-9);
        assert!((tile_time(1.2) - 1.2).abs() < 1e-9);
        let wait = until_next_tile_frame(1.23).as_secs_f64();
        assert!((wait - 0.07).abs() < 0.001, "{wait}");
        let phase = |t: f64| tab_tile(("ssh", None), Some(Status::Working), true, tile_time(t)).2;
        assert!(phase(1.21).is_some());
        assert_eq!(phase(1.21), phase(1.29));
        assert_ne!(phase(1.21), phase(1.31));
    }

    fn slots(gaps: Vec<(usize, f32)>) -> TabSlots {
        TabSlots { origin: Pos2::ZERO, size: Vec2::new(100.0, 30.0), vertical: false, shown: 3, pill: None, gaps, pill_shape: None, clip: None }
    }

    #[test]
    fn closing_gap_pushes_later_tabs_along() {
        let s = slots(vec![(1, 0.5)]);
        assert_eq!(s.rect(0.0).left(), 0.0);
        assert_eq!(s.rect(1.0).left(), 150.0);
        assert_eq!(s.rect(2.0).left(), 250.0);
        // The pill eases across the gap instead of jumping it.
        assert_eq!(s.rect(0.5).left(), 75.0);
    }

    #[test]
    fn slot_at_skips_the_gap() {
        let s = slots(vec![(1, 0.5)]);
        let at = |x| s.slot_at(Pos2::new(x, 10.0));
        assert_eq!((at(-5.0), at(50.0), at(120.0), at(160.0), at(260.0), at(900.0)), (0, 0, 1, 1, 2, 2));
        assert_eq!(slots(Vec::new()).slot_at(Pos2::new(150.0, 0.0)), 1);
    }
}
