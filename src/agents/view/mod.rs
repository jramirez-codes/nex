//! Drawing the Agents pane, in the style of a macOS / iOS dashboard: grouped sections of
//! rounded agent cards (two or three to a row when there's room). Each card has the agent's
//! app tile, its task over the folder it works in, and a status pill whose dot breathes while the agent
//! works. A pipeline's card says how its run stands instead (`Feature · 2 building · 1 merged`)
//! over the last thing that happened, from the title its runner sets. Mouse handling lives
//! here too.
//!
//! A team (see `group`) is one card. Closed, it's a cell of the grid like any other card,
//! with a row of capsules under its header for its helpers (a pipeline's joined into steps,
//! a pipeline it asked for opened into its stages); open, it spans the row and they're an
//! inset list inside the card, like a grouped table. Opening is the card growing: its rows are
//! uncovered as it does, and the capsules fade as the list comes in. A helper goes by a tag
//! ([`member_tag`](text::member_tag): `Build-01`): its word on its capsule, the whole tag in a small capsule
//! leading its row, before the task its terminal's title says it's on. A pipeline's stages
//! and an agent's sub-agents hang off it by a tree connector each (`icons::icon_branch`), a
//! step further in, as does a pipeline a stage ran; a pipeline an agent ran sits at the
//! agent's level with no connector of its own, and plain helpers have none
//! ([`Group::branches`](crate::agents::group::Group::branches)), so a narrow list keeps its
//! width for the rows.
//!
//! A card whose agent is on screen says so (`viewing`): a "Viewing" pill left of its status
//! and a soft accent ring, fuller (with a glow) for the agent in the focused pane than for
//! one sharing its tab. The mark eases in and out (see `motion`'s `SeenFade`), on every card
//! and helper row alike.
//!
//! A pipeline's tile carries a progress ring (how many of its stages have finished) and an
//! iOS-style badge on its top-left corner, where a tab's attention dot sits (an amber `!`
//! while it needs you, a green tick while it's done and unseen); a stage that finishes draws
//! its tick in. The timing is `motion`'s `TileMotion`
//! and `TeamMotion::tick`; the shapes are `icons`' `tile_ring`, `badge_alert` and `badge_done`.
//!
//! A frame copies no agent: the teams are worked out when the tracker's list changes (its
//! generation) and kept, shared, until it changes again.
//!
//! Helpers are in the order `group` gives them (by status), and are drawn where `motion`
//! has them: when one changes state, its row glides to its new slot over the others (which
//! slide under it to make room) and its capsule slides along the strip. Clicks go where a
//! row is drawn; the keys go by the slots the rows are headed for.
//! A closed card's capsules open it, but a sub-agent's, which opens its tab (the one
//! following its transcript) like its row. A sub-agent's row is tagged by its type, over its
//! folder.
//!
//! Pressing and holding a card or a helper row (or right-clicking it) scrolls what's cut off
//! of its lines into view until it's let go (`reveal`), without opening its agent.
//!
//! The work divides by role: `text` (what cards, rows and capsules say), `card` (what a card
//! shows that only changes with the list, worked out once per change of it), `layout` (where
//! everything goes), `paint` (the leaf painters), `viewing` (the "Viewing" mark), `reveal`
//! (a press and hold scrolling cut-off lines), `team` (a team's card, its helper list and its
//! capsules), and here the state kept between frames ([`ViewState`]), what a frame shares
//! (`Frame`), and the orchestration: `paint`, scrolling and the cards. Tests are in `tests`.
//!
//! A frame does as little as it can: the cards (`card::Cards`) are made again only when the
//! list's generation changes, the layout and what the keys move through only when the
//! cards, the width or the open teams do (`LaidOut`); what's left per frame is what moves
//! or ticks (the motion, the time in a state, what's on screen, the pointer).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, FontId, Id, Painter, Rect, Sense, Ui, Vec2};

use crate::agents::AgentsPane;
use crate::agents::model::{Agent, Agents, Status, Viewing};
use crate::agents::motion::Motion;
use crate::agents::view::card::{Card, Cards, Header};
use crate::agents::view::layout::{Layout, layout, row_rect, shown_members};
use crate::agents::view::paint::{Look, agent_header, border_for, card_body, empty_state, host_notes, section_header, tile_look};
use crate::agents::view::reveal::{Held, Reveal};
use crate::agents::view::text::header_text;
use crate::pane::PaneId;
use crate::ui::glide::animations;
use crate::ui::notice::{Notice, Notices};
use crate::ui::theme::Theme;
use crate::ui::touch_pan::TouchPan;
use crate::ui::widgets::{ScrollSpan, overlay_scrollbar};

mod card;
mod layout;
mod paint;
mod reveal;
mod team;
#[cfg(test)]
mod tests;
mod text;
mod viewing;

const SIDE: f32 = 18.0;
const CARD_H: f32 = 74.0;
const CARD_RADIUS: u8 = 14;
const GAP: f32 = 10.0;
const SECTION_H: f32 = 34.0;
const MIN_CARD_W: f32 = 300.0;
const MAX_COLUMNS: usize = 3;
const TILE: f32 = 40.0;
/// How strongly an agent asleep on its ssh host (see [`Agent::asleep`]) is drawn: dimmed.
const ASLEEP_OPACITY: f32 = 0.5;
/// A card's title and the quiet line under it, centred together on the tile.
const TITLE_Y: f32 = 28.0;
const DETAIL_Y: f32 = 47.0;
/// A closed team's row of capsules, under its header.
const STRIP_H: f32 = 40.0;
const CAPSULE_H: f32 = 24.0;
/// The `+N` capsule for the helpers that don't fit.
const MORE_W: f32 = 44.0;
/// The capsule a helper's tag sits in, leading its row.
const TAG_H: f32 = 18.0;
/// An open team's list: its rows, the margin around it, and the "Show all" row.
const ROW_H: f32 = 46.0;
/// How much further in a helper's own helpers sit in an open team's list.
const INDENT_STEP: f32 = 22.0;
const LIST_INSET: f32 = 12.0;
const MORE_H: f32 = 34.0;
/// An open team's list at least this wide indents five levels of helpers, a narrower one
/// (a phone's) three ([`layout::indent_cap`]).
const WIDE_LIST: f32 = 520.0;
/// Helpers listed before "Show all".
const ROWS_SHOWN: usize = 6;

/// What the view keeps between frames.
pub(super) struct ViewState {
    /// Scroll so the highlighted card is in view on the next frame (after a key moved it).
    pub reveal_selection: bool,
    /// A card (or helper row) jumped to its agent since a key last moved the highlight: the
    /// highlight isn't drawn, so coming back from that agent's tab no card is ringed for
    /// it. It's still where Enter goes.
    pub(super) jumped: bool,
    scroll_active: f64,
    /// Scrolling the cards with a finger.
    pan: TouchPan,
    /// Where each card and section header is on its way to.
    motion: Motion,
    /// The terminal tab shown when it was last drawn (`None` inside: the Agents / Files
    /// tab); `None` before the first frame.
    shown_tab: Option<Option<usize>>,
    /// Each card as last laid out, kept while it fades away.
    cards: HashMap<PaneId, Arc<Card>>,
    /// The agents as cards, made again only when the list's generation changes.
    grouped: Option<Cards>,
    /// Where the cards go: kept until the cards, the width or the open teams change.
    laid: Option<Arc<LaidOut>>,
    /// What was on screen last frame: a helper newly in view opens its team.
    viewing: Viewing,
    /// The order the cards are drawn in this frame (kept to reuse its room).
    draw_order: Vec<(PaneId, f32)>,
    /// A card or helper row pressed and held, its cut-off lines scrolling.
    reveal: Option<Reveal>,
    /// The host notices above the cards, kept while they fade out.
    notices: Notices,
}

impl ViewState {
    pub(super) fn new() -> ViewState {
        ViewState {
            reveal_selection: false,
            jumped: false,
            scroll_active: -10.0,
            pan: TouchPan::default(),
            motion: Motion::new(),
            shown_tab: None,
            cards: HashMap::new(),
            grouped: None,
            laid: None,
            viewing: Viewing::default(),
            draw_order: Vec::new(),
            reveal: None,
            notices: Notices::default(),
        }
    }

    /// `agents` as cards: the ones made last time, unless the list changed since. Says
    /// whether they were made again.
    fn grouped(&mut self, agents: &Agents) -> (Arc<[Arc<Card>]>, bool) {
        if let Some(cards) = self.grouped.as_ref().filter(|c| c.generation == agents.generation()) {
            return (Arc::clone(&cards.cards), false);
        }
        let cards = Cards::new(agents);
        let shared = Arc::clone(&cards.cards);
        self.grouped = Some(cards);
        (shared, true)
    }

    /// Where `cards` go `width` wide with `expanded` open: last frame's layout while none of
    /// them changed, else a new one. Says whether it's new.
    fn laid_out(&mut self, cards: &Arc<[Arc<Card>]>, width: f32, expanded: &HashMap<PaneId, bool>) -> (Arc<LaidOut>, bool) {
        if let Some(laid) = self.laid.as_ref().filter(|l| l.fits(cards, width, expanded)) {
            return (Arc::clone(laid), false);
        }
        let laid = Arc::new(LaidOut::new(cards, width, expanded));
        self.laid = Some(Arc::clone(&laid));
        (laid, true)
    }
}

/// A layout of the cards, and what it was made from (see [`ViewState::laid_out`]).
struct LaidOut {
    cards: Arc<[Arc<Card>]>,
    width: f32,
    expanded: HashMap<PaneId, bool>,
    layout: Layout<Card>,
    /// Each laid card's lead, where it goes: what `Motion` heads for.
    leads: Vec<(Arc<Agent>, Rect)>,
}

impl LaidOut {
    fn new(cards: &Arc<[Arc<Card>]>, width: f32, expanded: &HashMap<PaneId, bool>) -> LaidOut {
        let layout = layout(cards, width, expanded);
        let leads = layout.cards.iter().map(|(c, r)| (Arc::clone(&c.group.lead), *r)).collect();
        LaidOut { cards: Arc::clone(cards), width, expanded: expanded.clone(), layout, leads }
    }

    /// Whether it is the layout of `cards`, `width` wide with `expanded` open.
    fn fits(&self, cards: &Arc<[Arc<Card>]>, width: f32, expanded: &HashMap<PaneId, bool>) -> bool {
        Arc::ptr_eq(&self.cards, cards) && self.width == width && self.expanded == *expanded
    }
}

/// What [`AgentsPane::paint`] draws, besides where.
pub struct PaintArgs<'a> {
    /// The pane's id, for its widgets' ids.
    pub pane: u64,
    pub focused: bool,
    pub c: &'a Theme,
    /// All the agents, sorted.
    pub agents: &'a Agents,
    /// One notice per ssh host that can't be watched, shown above the cards.
    pub notes: &'a [Notice],
    /// The terminal tab on screen (`None` for the Agents / Files tab): switching to one
    /// bubbles the cards of the agents on it.
    pub shown_tab: Option<usize>,
    /// Which agents are on screen, whose cards say so.
    pub viewing: &'a Viewing,
}

/// Everything a frame's drawing shares.
struct Frame<'a> {
    ui: &'a Ui,
    c: &'a Theme,
    focused: bool,
    pane: u64,
    /// Which agents are on screen, for their cards' "Viewing" mark.
    viewing: &'a Viewing,
    /// Where interaction is allowed (the pane's visible content).
    clip: Rect,
    now: Instant,
    /// Seconds, for the breathing dots.
    time: f64,
    animate: bool,
}

impl Frame<'_> {
    fn id(&self, what: impl std::hash::Hash) -> Id {
        Id::new(("agents", self.pane, what))
    }

    /// A click target, cut to the visible area so off-screen cards never take clicks.
    fn interact(&self, r: Rect, what: impl std::hash::Hash) -> Option<egui::Response> {
        let r = r.intersect(self.clip);
        r.is_positive().then(|| self.ui.interact(r, self.id(what), Sense::click()))
    }
}

fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// The tint of a status: green while working, amber when it needs you, blue when it's done
/// and you haven't looked yet, quiet grey at rest.
fn status_color(s: Status, c: &Theme) -> Color32 {
    match s {
        Status::Working => c.green,
        Status::NeedsYou => c.yellow,
        Status::Done => c.blue,
        Status::Idle => c.text_dim,
    }
}

impl AgentsPane {
    /// Draw the pane into `rect` (below the pane header, edge to edge of the card), showing
    /// what `args` says (see [`PaintArgs`]).
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: PaintArgs) {
        let PaintArgs { pane, focused, c, agents, notes, shown_tab, viewing } = args;
        let ctx = ui.ctx().clone();
        let f = Frame {
            ui,
            c,
            focused,
            pane,
            viewing,
            clip: rect.intersect(painter.clip_rect()),
            now: Instant::now(),
            time: ctx.input(|i| i.time),
            animate: animations(&ctx),
        };
        let painter = &painter.with_clip_rect(f.clip);

        let mut body = Rect::from_min_max(rect.min + Vec2::new(0.0, 6.0), rect.max);
        let notices = self.view.notices.update(f.time, notes, f.animate);
        if !notices.is_empty() {
            body.min.y += host_notes(&f, painter, body, &notices);
        }
        if !body.is_positive() {
            return;
        }

        let width = body.width() - 2.0 * SIDE;
        let (cards, regrouped) = self.view.grouped(agents);
        if regrouped {
            self.regrouped(&cards);
        }
        // A helper coming into view opens its team, so its row is there to be marked.
        if self.view.viewing != *viewing {
            let was = std::mem::replace(&mut self.view.viewing, viewing.clone());
            for (lead, all) in viewing::teams_to_open(viewing, &was, &cards, ROWS_SHOWN) {
                let shown_all = self.expanded.entry(lead).or_insert(false);
                *shown_all |= all;
            }
        }
        let (laid, relaid) = self.view.laid_out(&cards, width, &self.expanded);
        if relaid {
            self.note_layout(&laid.layout);
        }
        if self.selected.is_none_or(|p| !self.targets.iter().any(|(t, _)| *t == p)) {
            self.selected = self.selected.and_then(|p| self.team_of.get(&p).copied()).or_else(|| self.targets.first().map(|(t, _)| *t));
        }
        let content_h = laid.layout.content_h;
        let mut motion = std::mem::take(&mut self.view.motion);
        motion.update(f.time, f.animate, &laid.layout.sections, &laid.leads, width);
        // The cards kept are the ones `motion` still draws: the laid ones, and those fading.
        if self.view.cards.len() > motion.cards.len() {
            self.view.cards.retain(|k, _| motion.cards.contains_key(k));
        }
        let switched = self.view.shown_tab.replace(shown_tab).is_some_and(|was| was != shown_tab);
        if switched
            && f.animate
            && let Some(tab) = shown_tab
        {
            motion.pulse_tab(f.time, tab);
        }
        // Empty once the last card has faded away.
        if motion.cards.is_empty() {
            self.view.motion = motion;
            empty_state(&f, painter, body);
            return;
        }

        self.scroll_to(&f, body, content_h);
        let (busy, breathing) = self.paint_cards(&f, painter, body, &mut motion, shown_tab);
        motion.forget_gone(f.time);
        self.view.motion = motion;
        if busy {
            ui.ctx().request_repaint();
        }

        let span = ScrollSpan { offset: self.scroll, content: content_h, view: body.height() };
        if let Some(offset) = overlay_scrollbar(ui, painter, body, f.id("scrollbar"), span, &mut self.view.scroll_active) {
            self.scroll = offset;
        }

        // Elapsed times tick by the second; the working dots breathe smoothly.
        let next = if breathing && f.animate { Duration::from_millis(50) } else { Duration::from_secs(1) };
        ctx.request_repaint_after(next);
    }

    /// The cards were made again (the list changed): teams that broke up, or whose lead is
    /// gone, close, and each member's team is noted for the keys.
    fn regrouped(&mut self, cards: &[Arc<Card>]) {
        self.team_of.clear();
        for c in cards.iter().filter(|c| c.group.is_team()) {
            self.team_of.insert(c.key(), c.key());
            for m in &c.group.members {
                self.team_of.insert(m.agent.pane, c.key());
            }
        }
        // A team's lead is its own team: what's open is what's still a team.
        self.expanded.retain(|lead, _| self.team_of.get(lead) == Some(lead));
    }

    /// The layout changed: what the keys move through (every card, and an open team's
    /// helper rows after it), and the cards to draw.
    fn note_layout(&mut self, laid: &Layout<Card>) {
        self.targets.clear();
        for (c, r) in &laid.cards {
            self.targets.push((c.key(), Rect::from_min_size(r.min, Vec2::new(r.width(), CARD_H))));
            if let Some(&all) = self.expanded.get(&c.key()) {
                for (i, m) in shown_members(&c.group, all).iter().enumerate() {
                    self.targets.push((m.agent.pane, row_rect(*r, i)));
                }
            }
            self.view.cards.insert(c.key(), Arc::clone(c));
        }
    }

    /// Scroll with the wheel or a finger over `body`, then keep a card moved to with the
    /// keyboard in view.
    fn scroll_to(&mut self, f: &Frame, body: Rect, content_h: f32) {
        let ui = f.ui;
        let view_h = body.height();
        if ui.rect_contains_pointer(body) && !ui.input(|i| i.modifiers.command) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.scroll -= d;
                self.view.scroll_active = f.time;
            }
        }
        // A finger holding a card to read it doesn't scroll the list as it lets go.
        if self.view.reveal.is_some_and(|r| r.touch) {
            self.view.pan.ignore();
        }
        let d = self.view.pan.delta(ui, body);
        if d != 0.0 {
            self.scroll += d;
            self.view.scroll_active = f.time;
        }
        if std::mem::take(&mut self.view.reveal_selection)
            && let Some(&(id, r)) = self.targets.iter().find(|(t, _)| Some(*t) == self.selected)
        {
            // A card's section header comes along when it's the first one.
            let top = if self.team_of.get(&id).is_none_or(|lead| *lead == id) { r.top() - SECTION_H } else { r.top() };
            if top < self.scroll {
                self.scroll = top.max(0.0);
            } else if r.bottom() + GAP > self.scroll + view_h {
                self.scroll = r.bottom() + GAP - view_h;
            }
        }
        let clamped = self.scroll.clamp(0.0, (content_h - view_h).max(0.0));
        if clamped != self.scroll {
            self.view.pan.stop();
        }
        self.scroll = clamped;
    }

    /// The section headers and cards where `motion` has them now, scrolled, with clicks on
    /// the cards. Returns whether anything is still moving, and whether an agent is working
    /// (its dots breathe).
    fn paint_cards(&mut self, f: &Frame, painter: &Painter, body: Rect, motion: &mut Motion, shown_tab: Option<usize>) -> (bool, bool) {
        let ui = f.ui;
        let now = f.time;
        let origin = body.min.to_vec2() - Vec2::new(0.0, self.scroll);
        let bp = painter.with_clip_rect(body.intersect(f.clip));
        // A hold under way when this frame began: its release is no tap.
        let holding = self.view.reveal.is_some();
        let (down, pressed) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_pressed()));
        if let Some(r) = &mut self.view.reveal {
            r.drawn = false;
            if r.ended(down, pressed) {
                self.view.reveal = None;
            }
        }
        let mut busy = false;
        for (status, sec) in &motion.sections {
            busy |= sec.busy(now);
            let mut p = bp.clone();
            p.multiply_opacity(sec.opacity.get(now));
            section_header(&p, sec.rect.get(now).translate(origin), *status, sec.count, f.c);
        }
        // Lifted cards are drawn last, over the ones they pass.
        let mut ids = std::mem::take(&mut self.view.draw_order);
        ids.clear();
        ids.extend(motion.cards.iter().map(|(id, card)| (*id, card.lift(now, shown_tab))));
        ids.sort_by_key(|&(id, lift)| (lift > 0.0, id));
        let mut breathing = false;
        for &(id, lift) in &ids {
            let Some(card) = motion.cards.get_mut(&id) else { continue };
            busy |= card.busy(now);
            let opacity = card.opacity.get(now);
            let full = card.rect.get(now).translate(origin);
            // Appearing and leaving cards grow from / shrink to a little smaller.
            let r = Rect::from_center_size(full.center(), full.size() * (0.96 + 0.04 * opacity));
            if !r.intersects(body) {
                continue;
            }
            // An agent on the shown tab lifts off the grid when you switch to it or it
            // changes sections. Clicks go where it's drawn, lifted.
            let r = Rect::from_center_size(r.center(), r.size() * (1.0 + 0.025 * lift));
            let Some(drawn) = self.view.cards.get(&id).cloned() else { continue };
            let team = drawn.group.is_team().then_some(&*drawn);
            // The width the card is laid out at (not the one it's drawn at while it lifts).
            let laid_w = card.rect.target().width();
            // The part of the card that's the agent itself: a team's header.
            let head = if team.is_some() { Rect::from_min_size(r.min, Vec2::new(r.width(), CARD_H.min(r.height()))) } else { r };
            let mut hovered = false;
            let mut held = None;
            if !card.leaving {
                let hit = f.interact(head, ("card", id));
                hovered = hit.as_ref().is_some_and(|h| h.hovered());
                held = self.hold(hit.as_ref(), Held::Card(id), now);
                if !holding && hit.as_ref().is_some_and(|h| h.clicked()) {
                    self.jump(id);
                }
                if let Some(h) = hit {
                    h.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            }
            let hover = ui.ctx().animate_bool_with_time(f.id(("hover", id)), hovered, 0.12);
            let selected = !card.leaving && self.highlighted() == Some(id);
            // On screen: the agent itself, or for a team its lead or one of its helpers.
            let seen = if card.leaving {
                None
            } else {
                match team {
                    Some(t) => viewing::team_seen(f.viewing, &t.group),
                    None => f.viewing.of(&card.agent),
                }
            };
            // The selected card in the focused pane keeps the keyboard's ring over the viewed one.
            let ring = if selected && f.focused { None } else { seen };
            let (border, border_width) = border_for(card.agent.status, selected, f.focused, hovered, f.c);
            card.set_colors(now, border, border_width, status_color(card.agent.status, f.c), seen, ring, f.animate);
            let (border, border_width) =
                viewing::ring_over((card.border.get(now), card.border_width.get(now)), card.ring.shown(now), card.ring.primary(now));
            let (shown, primary) = (card.seen.shown(now), card.seen.primary(now));
            // A pipeline's tile: a ring for how far its stages are, a badge for how it stands.
            let tile = team.and_then(|t| t.pipeline).map(|(progress, _, working)| {
                card.tile.update(now, progress, drawn.group.lead.status, seen.is_some(), f.animate);
                busy |= card.tile.busy(now);
                breathing |= card.tile.breathing();
                tile_look(f, &card.tile, working)
            });
            let look = Look {
                hover,
                lift,
                border,
                border_width,
                tint: card.tint.get(now),
                glow: viewing::glow_strength(shown, primary),
                seen: (shown, primary),
                tile,
                held,
            };
            let mut p = bp.clone();
            p.multiply_opacity(opacity * if card.agent.asleep() { ASLEEP_OPACITY } else { 1.0 });
            match team {
                Some(t) => {
                    breathing |= t.breathes;
                    let leaving = card.leaving;
                    // Its rows and capsules slide, unless the card itself was resized.
                    let inside = motion.teams.entry(id).or_default();
                    let slide = f.animate && !inside.resized(laid_w);
                    self.team_card(f, &p, r, t, look, leaving, inside, slide, holding);
                    busy |= inside.busy(now);
                }
                None => {
                    motion.teams.remove(&id);
                    breathing |= card.agent.status == Status::Working;
                    card_body(&p, r, &look);
                    // Its words were worked out with the card, for the lead it was laid out
                    // with: `motion`'s agent is that one.
                    let header = if Arc::ptr_eq(&drawn.group.lead, &card.agent) { None } else { Some(Header::from(header_text(&card.agent, None))) };
                    let (_, shifted) = agent_header(f, &p, r, &card.agent, &look, header.as_ref().unwrap_or(&drawn.header), None);
                    self.shifted(Held::Card(id), shifted);
                }
            }
        }
        self.view.draw_order = ids;
        // A hold whose card or row isn't drawn (or a right click's the pointer left) is over.
        if self.view.reveal.is_some_and(|r| !r.drawn) {
            self.view.reveal = None;
        }
        busy |= self.view.reveal.is_some();
        (busy, breathing)
    }

    /// A press and hold (or right click) on `hit`, what's `held`, starts its reveal. Returns
    /// how long it has been held at `now`, while it is.
    fn hold(&mut self, hit: Option<&egui::Response>, held: Held, now: f64) -> Option<f64> {
        if let Some(h) = hit {
            // A finger's hold starts once: `held_still` lasts many frames, and egui's own long
            // press (which it also counts as a right click) comes later. A right click starts
            // over.
            if crate::ui::hold::held_still(h) || h.long_touched() {
                if self.view.reveal.is_none_or(|r| r.held != held || !r.touch) {
                    self.view.reveal = Some(Reveal::new(held, now, true));
                }
            } else if h.secondary_clicked() {
                self.view.reveal = Some(Reveal::new(held, now, false));
            }
        }
        let r = self.view.reveal.as_mut().filter(|r| r.held == held)?;
        // A finger holds it wherever it goes; a right click's lasts while the pointer's on it.
        r.drawn |= r.touch || hit.is_some_and(|h| h.hovered());
        Some(now - r.since)
    }

    /// How far along the lines of what's `held` were drawn (see [`Reveal::shifted`]).
    fn shifted(&mut self, held: Held, shifted: f32) {
        if let Some(r) = self.view.reveal.as_mut().filter(|r| r.held == held) {
            r.shifted = shifted;
        }
    }
}
