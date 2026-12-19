//! Drawing the Agents pane: a card of Liquid Glass per team (a flat card where glass can't
//! draw) under small grey section headers. Pipelines come first (every pipeline run,
//! whoever started it; a run never moves between sections), then the standalone agents in
//! Needs you, Working, Idle and Done; an empty section is left out.
//!
//! Every row has one shape: an avatar (the agent kind's icon, round; a pipeline's tile a
//! rounded square) with the status as a small badge on its corner; its name with its age
//! right-aligned; its task (orange when it needs you); its kind, folder or worktree, and tab.
//! A pipeline's row says where it came from (`from <agent>`) and has a segmented step bar;
//! an agent's has a link under it per pipeline it started, which moves the selection to that
//! pipeline's row and flashes it. A team's members hang off its top row by tree connectors
//! (`layout::branch_slots`), in compact rows inside its card; Space or the chevron opens and
//! closes a team. An agent on screen (`Viewing`) has a "Viewing" pill on its card (`Pinned`
//! in a pinned pane) and an accent ring round it; a member on screen, an eye and a ring round
//! its row. Narrow (a phone), the type is bigger and the levels tighter.
//!
//! The work divides by role: `rows` (what each row shows, worked out once per change of
//! the list), `text` (the words), `layout` (where everything goes), `paint` (the leaf
//! painters), `viewing` (what's on screen), `reveal` (a press and hold scrolling cut-off
//! lines), and here the state kept between frames ([`ViewState`]), what a frame shares
//! (`Frame`), and the orchestration: `paint`, scrolling, clicks and motion. Tests are in
//! `tests`, a file for each of these.
//!
//! A frame does as little as it can: the rows are made again only when the list's generation
//! changes, the layout (and what the keys move through) only when the rows, the width or the
//! open teams do ([`LaidOut`]); what's left per frame is what moves or ticks (the motion in
//! `motion`, the time in a state, what's on screen, the pointer). Rows and headers are drawn
//! where the motion has them: they glide to a new place when the list changes, a new one
//! fades in, a team's members slide out from under its top row as it opens and back under it
//! as it closes, and one that goes is drawn from the rows and layout that last had it while
//! it fades out. Clicks go where a row is drawn; the keys go by where the layout puts them.
//! A click on a row jumps to its agent, on a team's chevron opens or closes it, on a link
//! follows it (selecting and flashing the pipeline's row); pressing and holding a row, or
//! right-clicking it, scrolls its cut-off lines into view without opening anything.

mod layout;
mod paint;
mod reveal;
mod rows;
#[cfg(test)]
mod tests;
mod text;
mod viewing;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, FontId, Painter, Pos2, Rect, Sense, Ui, Vec2};

use crate::agents::model::{Agent, AgentKey, Agents, Viewing};
use crate::agents::motion::{self, Glide, Openness, Slot};
use crate::agents::view::layout::{Layout, Placed, layout};
use crate::agents::view::paint::{CardLook, RowLook, branch_lines, empty_state, host_notes, section_header};
use crate::agents::view::reveal::{Held, Reveal};
use crate::agents::view::rows::{Row, Rows, Section};
use crate::agents::{AgentsPane, Target};
use crate::ui::glide::{Tween, animations, ease_in_out};
use crate::ui::notice::{Notice, Notices};
use crate::ui::theme::Theme;
use crate::ui::widgets::PaneFrame;

/// The host notices' inset from the body's edges.
const SIDE: f32 = 18.0;

/// What the view keeps between frames.
pub(super) struct ViewState {
    /// Scroll so the highlighted row is in view on the next frame (after a key moved it).
    pub reveal_selection: bool,
    /// A row jumped to its agent since a key last moved the highlight: the highlight isn't
    /// drawn, so coming back from that agent's tab no row is highlighted for it. It's still
    /// where Enter goes.
    pub(super) jumped: bool,
    /// A link was followed to this pipeline's row: the next frame flashes it.
    pub(super) follow: Option<AgentKey>,
    /// The row flashing, and when it started.
    flash: Option<(AgentKey, f64)>,
    /// The rows, made again only when the list's generation changes.
    rows: Option<Arc<Rows>>,
    /// Where they go: kept until the rows, the width or the open teams change.
    laid: Option<Arc<LaidOut>>,
    /// Where each row, header and team's connectors is on its way to.
    motion: Motion,
    /// What was on screen last frame: a member newly in view opens its team.
    viewing: Viewing,
    /// The order the rows are drawn in this frame (kept to reuse its room).
    order: Vec<(bool, f32, AgentKey)>,
    /// A row pressed and held, its cut-off lines scrolling.
    reveal: Option<Reveal>,
    /// The host notices above the list, kept while they fade out.
    notices: Notices,
    /// The selection's glass: where it is in the list (unscrolled) and how round, gliding
    /// to the next card or row when the selection moves. `None` while nothing is selected.
    glass: Option<(Tween<Rect>, Tween<f32>)>,
    /// The row pressed last frame (the pointer or a finger held down on it): the glass is
    /// on it while it's held.
    pressed: Option<AgentKey>,
}

impl ViewState {
    pub(super) fn new() -> ViewState {
        ViewState {
            reveal_selection: false,
            jumped: false,
            follow: None,
            flash: None,
            rows: None,
            laid: None,
            motion: Motion::default(),
            viewing: Viewing::default(),
            order: Vec::new(),
            reveal: None,
            notices: Notices::default(),
            glass: None,
            pressed: None,
        }
    }

    /// `agents` as rows: the ones made last time, unless the list changed since. Says
    /// whether they were made again.
    fn rows(&mut self, agents: &Agents) -> (Arc<Rows>, bool) {
        if let Some(rows) = self.rows.as_ref().filter(|r| r.generation == agents.generation()) {
            return (Arc::clone(rows), false);
        }
        let rows = Arc::new(Rows::new(agents));
        self.rows = Some(Arc::clone(&rows));
        (rows, true)
    }

    /// Where `rows` go `width` wide with `open` open: last frame's layout while none of them
    /// changed, else a new one. Says whether it's new, and whether only the width changed.
    fn laid_out(&mut self, p: &Painter, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>) -> (Arc<LaidOut>, bool, bool) {
        if let Some(laid) = self.laid.as_ref().filter(|l| l.fits(rows, width, open)) {
            return (Arc::clone(laid), false, false);
        }
        let resized = self.laid.as_ref().is_some_and(|l| l.width != width);
        let laid = Arc::new(LaidOut::new(p, rows, width, open));
        self.laid = Some(Arc::clone(&laid));
        (laid, true, resized)
    }
}

/// A layout of the rows, and what it was made from (see [`ViewState::laid_out`]).
struct LaidOut {
    rows: Arc<Rows>,
    width: f32,
    open: HashSet<AgentKey>,
    layout: Arc<Layout>,
    /// Each open team's connectors ([`Layout::slots`] split by team), by its top row's key.
    connectors: Vec<(AgentKey, Connectors)>,
}

impl LaidOut {
    /// `p` measures the links, for how many of each row's fit.
    fn new(p: &Painter, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>) -> LaidOut {
        let mut layout = layout(rows, width, open);
        let pad = layout.metrics.pad;
        for placed in &mut layout.rows {
            let row = &rows.rows[placed.row];
            if !row.links.is_empty() {
                placed.links = paint::links_fit(p, row, placed.text_x, placed.rect.right() - pad);
            }
        }
        // Each connector is within the rows of its team: the one at its middle.
        let mut by_team: HashMap<usize, Vec<(Rect, bool)>> = HashMap::new();
        for &(r, last) in &layout.slots {
            let y = r.center().y;
            let at = layout.rows.partition_point(|p| p.rect.bottom() <= y).min(layout.rows.len().saturating_sub(1));
            if let Some(p) = layout.rows.get(at) {
                by_team.entry(rows.rows[p.row].team).or_default().push((r, last));
            }
        }
        let connectors = by_team
            .into_iter()
            .filter_map(|(team, slots)| {
                let key = rows.teams[team].key;
                let top = layout.rows.iter().find(|p| rows.rows[p.row].key() == key)?.rect.top();
                Some((key, Connectors { top, slots }))
            })
            .collect();
        LaidOut { rows: Arc::clone(rows), width, open: open.clone(), layout: Arc::new(layout), connectors }
    }

    /// Whether it is the layout of `rows`, `width` wide with `open` open.
    fn fits(&self, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>) -> bool {
        Arc::ptr_eq(&self.rows, rows) && self.width == width && self.open == *open
    }
}

/// What it takes to draw a row (also while it fades out after the list lost it): the rows
/// and layout that last had it, and its place in the layout.
struct Drawn {
    rows: Arc<Rows>,
    layout: Arc<Layout>,
    /// Its index in [`Layout::rows`].
    at: usize,
}

impl Drawn {
    fn placed(&self) -> &Placed {
        &self.layout.rows[self.at]
    }

    fn row(&self) -> &Row {
        &self.rows.rows[self.placed().row]
    }
}

/// A team's connectors, with the top of the team's top row they were laid out for.
struct Connectors {
    top: f32,
    slots: Vec<(Rect, bool)>,
}

/// Where everything that moves is.
#[derive(Default)]
struct Motion {
    rows: Glide<AgentKey, Drawn>,
    /// Each section's header (its rect as laid out, for its x and size); in the narrow list
    /// the height is the whole section's, for its group.
    headers: Glide<Section, Rect>,
    connectors: Glide<AgentKey, Connectors>,
    /// How open each team is, for its chevron.
    teams: Openness<AgentKey>,
}

impl Motion {
    /// Head for `laid`; `animate` false puts everything in place at once.
    fn update(&mut self, now: f64, animate: bool, laid: &LaidOut) {
        let (rows, layout) = (&laid.rows, &laid.layout);
        let top_of = |p: &Placed| rows.teams[rows.rows[p.row].team].key;
        let slots = layout
            .rows
            .iter()
            .enumerate()
            .map(|(at, p)| {
                let row = &rows.rows[p.row];
                let anchor = row.parent.map(|_| top_of(p));
                Slot {
                    key: row.key(),
                    y: p.rect.top(),
                    h: p.rect.height(),
                    anchor,
                    data: Drawn { rows: Arc::clone(rows), layout: Arc::clone(layout), at },
                }
            })
            .collect();
        let closed: HashSet<AgentKey> = rows.teams.iter().filter(|t| t.is_team() && !laid.open.contains(&t.key)).map(|t| t.key).collect();
        self.rows.update(now, animate, slots, &closed);

        let headers = layout.headers.iter().map(|(section, r)| Slot { key: *section, y: r.top(), h: r.height(), anchor: None, data: *r }).collect();
        self.headers.update(now, animate, headers, &HashSet::new());

        let connectors = laid
            .connectors
            .iter()
            .map(|(key, c)| Slot { key: *key, y: c.top, h: 0.0, anchor: None, data: Connectors { top: c.top, slots: c.slots.clone() } })
            .collect();
        self.connectors.update(now, animate, connectors, &HashSet::new());

        let teams: HashSet<AgentKey> = rows.teams.iter().filter(|t| t.is_team()).map(|t| t.key).collect();
        for key in &teams {
            self.teams.set(now, *key, laid.open.contains(key), animate);
        }
        self.teams.keep(&teams);
    }

    fn busy(&self, now: f64) -> bool {
        self.rows.busy(now) || self.headers.busy(now) || self.connectors.busy(now) || self.teams.busy(now)
    }

    fn forget_gone(&mut self, now: f64) {
        self.rows.forget_gone(now);
        self.headers.forget_gone(now);
        self.connectors.forget_gone(now);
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
    /// One notice per ssh host that can't be watched, shown above the list.
    pub notes: &'a [Notice],
    /// Which agents are on screen: their `Tab N` is in the accent color.
    pub viewing: &'a Viewing,
}

/// Everything a frame's drawing shares.
struct Frame<'a> {
    /// What every pane's frame has; `clip` is the pane's visible content.
    base: PaneFrame<'a>,
    /// Which agents are on screen, for their rows' `Tab N`.
    viewing: &'a Viewing,
    now: Instant,
    /// Seconds, for the breathing badges.
    time: f64,
    animate: bool,
}

impl<'a> std::ops::Deref for Frame<'a> {
    type Target = PaneFrame<'a>;

    fn deref(&self) -> &PaneFrame<'a> {
        &self.base
    }
}

fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

impl AgentsPane {
    /// Draw the pane into `rect` (below the pane header, edge to edge of the card), showing
    /// what `args` says (see [`PaintArgs`]).
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: PaintArgs) {
        let PaintArgs { pane, focused, c, agents, notes, viewing } = args;
        let ctx = ui.ctx().clone();
        let f = Frame {
            base: PaneFrame { ui, theme: c, pane, clip: rect.intersect(painter.clip_rect()), focused },
            viewing,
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

        let (rows, remade) = self.view.rows(agents);
        if remade {
            self.remade(&rows);
        }
        // A member coming into view opens its team, so its row is there to be marked.
        if self.view.viewing != *viewing {
            let was = std::mem::replace(&mut self.view.viewing, viewing.clone());
            self.expanded.extend(viewing::teams_to_open(viewing, &was, &rows));
        }
        let (laid, relaid, resized) = self.view.laid_out(painter, &rows, body.width(), &self.expanded);
        if relaid {
            self.note_layout(&laid);
            // A resize puts everything in place at once: rows gliding behind a window's edge
            // would only lag.
            self.view.motion.update(f.time, f.animate && !resized, &laid);
        }
        self.fix_selection();
        if let Some(pipeline) = self.view.follow.take() {
            self.view.flash = f.animate.then_some((pipeline, f.time));
        }
        if self.view.flash.is_some_and(|(_, since)| f.time - since >= motion::FLASH) {
            self.view.flash = None;
        }
        // Empty once the last row has faded away.
        if self.view.motion.rows.is_empty() {
            empty_state(&f, painter, body);
            return;
        }

        self.scroll_to(&f, body, &laid);
        let busy = self.paint_list(&f, painter, body, &laid);
        self.scroll.scrollbar(ui, painter, body, f.id("scrollbar"), laid.layout.content_h);
        if busy {
            ctx.request_repaint();
        }
        // Ages tick by the second; working badges breathe smoothly.
        let next = if rows.breathes && f.animate { Duration::from_millis(33) } else { Duration::from_secs(1) };
        ctx.request_repaint_after(next);
    }

    /// The header's counts after the pane's title, each in its color: `2 need you`,
    /// `7 working`, `1 in review` (non-zero ones only), as of the last frame drawn.
    pub fn header_counts(&self) -> Vec<(Color32, &str)> {
        self.view.rows.as_ref().map_or_else(Vec::new, |r| r.counts.iter().map(|(b, t)| (paint::badge_color(*b), t.as_str())).collect())
    }

    /// The rows were made again (the list changed): each team member's team is noted for the
    /// keys, and teams that broke up, or whose top row is gone, close.
    fn remade(&mut self, rows: &Rows) {
        self.team_of.clear();
        for team in rows.teams.iter().filter(|t| t.is_team()) {
            for row in &rows.rows[team.rows.clone()] {
                self.team_of.insert(row.key(), team.key);
            }
        }
        // A team's top row is its own team: what's open is what's still a team.
        self.expanded.retain(|key| self.team_of.get(key) == Some(key));
    }

    /// The layout changed: what the keys move through, each shown row then its links.
    fn note_layout(&mut self, laid: &LaidOut) {
        self.targets.clear();
        for p in &laid.layout.rows {
            let row = &laid.rows.rows[p.row];
            self.targets.push((Target::Row(row.key()), p.rect));
            // Only the links drawn: one cut off for room is no stop.
            for link in row.links.iter().take(p.links) {
                self.targets.push((Target::Link { row: row.key(), pipeline: link.pipeline }, p.rect));
            }
        }
    }

    /// A selection that's gone moves to its team's top row (its team closed), else to the
    /// first row.
    fn fix_selection(&mut self) {
        let has = |targets: &[(Target, Rect)], t: Target| targets.iter().any(|(x, _)| *x == t);
        if self.selected.is_none_or(|p| !has(&self.targets, Target::Row(p))) {
            let top = self.selected.and_then(|p| self.team_of.get(&p).copied()).filter(|k| has(&self.targets, Target::Row(*k)));
            let first = self.targets.iter().find_map(|(t, _)| if let Target::Row(k) = t { Some(*k) } else { None });
            self.selected = top.or(first);
            self.link = None;
        }
        if let (Some(row), Some(pipeline)) = (self.selected, self.link)
            && !has(&self.targets, Target::Link { row, pipeline })
        {
            self.link = None;
        }
    }

    /// Scroll with the wheel or a finger over `body`, keeping a stop moved to with the
    /// keyboard in view.
    fn scroll_to(&mut self, f: &Frame, body: Rect, laid: &LaidOut) {
        // A finger holding a row to read it doesn't scroll the list as it lets go.
        if self.view.reveal.is_some_and(|r| r.touch) {
            self.scroll.pan.ignore();
        }
        let reveal = if std::mem::take(&mut self.view.reveal_selection) {
            self.stop().and_then(|i| self.targets.get(i)).map(|(_, r)| {
                // A section's header comes along with its first row (the first section's, the
                // list's very top).
                let header = laid.layout.headers.iter().position(|(_, h)| (h.bottom() - r.top()).abs() < 0.5);
                let top = match header {
                    Some(0) => 0.0,
                    Some(i) => laid.layout.headers[i].1.top(),
                    None => r.top(),
                };
                top..r.bottom() + 8.0
            })
        } else {
            None
        };
        self.scroll.update(f.ui, body, laid.layout.content_h, reveal);
    }

    /// The groups, headers, connectors and rows where the motion has them now, scrolled, with
    /// the clicks on the rows. Returns whether anything is still moving.
    fn paint_list(&mut self, f: &Frame, painter: &Painter, body: Rect, laid: &LaidOut) -> bool {
        let ui = f.ui;
        let now = f.time;
        let origin = body.min.to_vec2() - Vec2::new(0.0, self.scroll.pos);
        let bp = painter.with_clip_rect(body.intersect(f.clip));
        let m = laid.layout.metrics;
        // A hold under way when this frame began: its release is no tap.
        let holding = self.view.reveal.is_some();
        let (down, pressed) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_pressed()));
        if let Some(r) = &mut self.view.reveal {
            r.drawn = false;
            if r.ended(down, pressed) {
                self.view.reveal = None;
            }
        }
        let mut motion = std::mem::take(&mut self.view.motion);

        for (section, item) in motion.headers.iter() {
            let r = item.data;
            let mut p = bp.clone();
            p.multiply_opacity(item.opacity(now));
            section_header(&p, Rect::from_min_size(Pos2::new(r.left(), item.y(now)), r.size()).translate(origin), section.title(), &m, f.theme);
        }
        // Each team's card, round its rows where the motion has them (so it grows as the team
        // opens and shrinks as it closes), all of them before anything on them: glass after
        // glass shares what it captures behind it.
        let mut cards: Vec<(AgentKey, Rect, f32, Option<Arc<Agent>>)> = Vec::new();
        for (key, item) in motion.rows.iter() {
            let (placed, row) = (item.data.placed(), item.data.row());
            let team = item.data.rows.teams[row.team].key;
            let rect = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
            let top = (*key == team).then(|| Arc::clone(&row.agent));
            let opacity = if top.is_some() { item.opacity(now) } else { 0.0 };
            match cards.iter_mut().find(|c| c.0 == team) {
                Some(card) => {
                    card.1 = card.1.union(rect);
                    card.2 = card.2.max(opacity);
                    card.3 = card.3.take().or(top);
                }
                None => cards.push((team, rect, opacity, top)),
            }
        }
        let card_hover = |key: AgentKey, r: Rect| {
            let on = ui.rect_contains_pointer(r.intersect(f.clip));
            ui.ctx().animate_bool_with_time(f.id(("card-hover", key)), on, if f.animate { 0.12 } else { 0.0 })
        };
        for (key, r, opacity, top) in &cards {
            let (key, r, opacity) = (*key, *r, *opacity);
            let Some(top) = top.as_deref().filter(|_| r.intersects(body) && opacity > 0.0) else { continue };
            let (seen, primary, _) = Self::seen(f, key, top, None);
            let look = CardLook {
                selected: self.glass_key() == Some(key),
                hover: card_hover(key, r),
                flash: self.view.flash.filter(|(k, _)| *k == key).map_or(0.0, |(_, since)| motion::flash(since, now)),
                seen,
                primary,
            };
            let mut p = bp.clone();
            p.multiply_opacity(opacity);
            paint::card(&p, r, &look);
        }
        // The selection's glass, over the cards and under what's on them, gliding to it.
        let target = self.glass_target(&motion, &cards, origin, now);
        if let Some(r) = self.glide_glass(target.map(|(r, radius)| (r.translate(-origin), radius)), now, f.animate) {
            paint::selection_glass(&bp, r.0.translate(origin), r.1);
        }
        // Each team's connectors move with its top row and fade with its members.
        for (_, item) in motion.connectors.iter() {
            let mut p = bp.clone();
            p.multiply_opacity(item.opacity(now));
            branch_lines(&p, &item.data.slots, origin + Vec2::new(0.0, item.y(now) - item.data.top));
        }

        // Members first, so a team's top row is over them as they slide under it.
        let mut pressed = None;
        let mut order = std::mem::take(&mut self.view.order);
        order.clear();
        order.extend(motion.rows.iter().map(|(key, item)| (item.data.row().parent.is_none(), item.y(now), *key)));
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        for &(_, _, key) in &order {
            let Some(item) = motion.rows.get(&key) else { continue };
            let (placed, row) = (item.data.placed(), item.data.row());
            let shift = origin + Vec2::new(0.0, item.y(now) - placed.rect.top());
            let rect = placed.rect.translate(shift);
            if !rect.intersects(body) {
                continue;
            }
            let placed = Placed {
                row: placed.row,
                rect,
                level: placed.level,
                avatar: placed.avatar.translate(shift),
                text_x: placed.text_x + shift.x,
                links: placed.links,
            };
            let leaving = item.leaving;
            let mut hovered = false;
            let mut held = None;
            let mut hit = None;
            if !leaving {
                hit = f.interact(rect, ("row", key));
                hovered = hit.as_ref().is_some_and(|h| h.hovered()) || ui.rect_contains_pointer(rect.intersect(f.clip));
                held = self.hold(hit.as_ref(), hovered, Held::Row(key), now);
                if hit.as_ref().is_some_and(|h| h.is_pointer_button_down_on()) {
                    pressed = Some(key);
                }
                if !holding && hit.as_ref().is_some_and(|h| h.clicked()) {
                    self.jump(key);
                    ui.ctx().request_repaint();
                }
            }
            let highlighted = !leaving && self.highlighted() == Some(key);
            let parent = row.parent.map(|i| &*item.data.rows.rows[i].agent);
            let (seen, primary, pinned) = Self::seen(f, key, &row.agent, parent);
            let look = RowLook {
                selected: self.glass_key() == Some(key),
                focused: f.focused,
                hover: ui.ctx().animate_bool_with_time(f.id(("hover", key)), hovered, if f.animate { 0.12 } else { 0.0 }),
                flash: self.view.flash.filter(|(k, _)| *k == key).map_or(0.0, |(_, since)| motion::flash(since, now)),
                seen,
                primary,
                pinned,
                open: (row.parent.is_none() && item.data.rows.teams[row.team].is_team()).then(|| motion.teams.get(now, &key)),
                held,
                link: if highlighted { self.link } else { None },
            };
            let mut rp = bp.clone();
            rp.multiply_opacity(item.opacity(now));
            let hits = paint::row(f, &rp, &placed, row, &item.data.layout.metrics, &look);
            self.shifted(Held::Row(key), hits.shifted);
            if leaving {
                continue;
            }
            // Over the row's own click (the later one takes it).
            if let Some(c) = hits.chevron
                && let Some(h) = f.interact(c, ("chevron", key))
            {
                if h.clicked() {
                    self.selected = Some(key);
                    self.toggle_team(key);
                    ui.ctx().request_repaint();
                }
                h.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            for (pipeline, r) in &hits.links {
                if let Some(h) = f.interact(*r, ("link", key, *pipeline)) {
                    if h.clicked() {
                        self.follow(*pipeline);
                        ui.ctx().request_repaint();
                    }
                    h.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            }
            if let Some((r, path)) = hits.worktree {
                let r = r.intersect(f.clip);
                if r.is_positive() {
                    ui.interact(r, f.id(("worktree", key)), Sense::hover()).on_hover_text(path);
                }
            }
            if let Some(h) = hit {
                h.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        }
        self.view.order = order;
        self.view.pressed = pressed;
        // A hold whose row isn't drawn (or a right click's the pointer left) is over.
        if self.view.reveal.is_some_and(|r| !r.drawn) {
            self.view.reveal = None;
        }
        motion.forget_gone(now);
        let gliding = self.view.glass.as_ref().is_some_and(|(r, _)| r.moving(now));
        let busy = motion.busy(now) || gliding || self.view.reveal.is_some() || self.view.flash.is_some();
        self.view.motion = motion;
        busy
    }

    /// Where the selection's glass goes this frame (on screen) and how round: on the row held
    /// down, else the selected one; over its whole card if it's a team's top row, else
    /// round the member's row. `None` with nothing selected, or while a link is.
    fn glass_target(&self, motion: &Motion, cards: &[(AgentKey, Rect, f32, Option<Arc<Agent>>)], origin: Vec2, now: f64) -> Option<(Rect, f32)> {
        let key = self.glass_key()?;
        if let Some((_, r, ..)) = cards.iter().find(|c| c.0 == key) {
            return Some((*r, paint::CARD_RADIUS as f32));
        }
        let item = motion.rows.get(&key)?;
        let placed = item.data.placed();
        let r = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
        Some((paint::member_rect(r), paint::MEMBER_RADIUS as f32))
    }

    /// The row the selection's glass is on: the one held down, else the selected one (while
    /// no link is).
    fn glass_key(&self) -> Option<AgentKey> {
        self.view.pressed.or_else(|| self.highlighted().filter(|_| self.link.is_none()))
    }

    /// The selection's glass heading for `target` (in the list, unscrolled): it glides there
    /// from the last card it was on, or appears there when nothing was selected. Returns where
    /// it is now, and how round.
    fn glide_glass(&mut self, target: Option<(Rect, f32)>, now: f64, animate: bool) -> Option<(Rect, f32)> {
        let Some((r, radius)) = target else {
            self.view.glass = None;
            return None;
        };
        let (at, round) =
            self.view.glass.get_or_insert_with(|| (Tween::new(r, motion::MOVE, ease_in_out), Tween::new(radius, motion::MOVE, ease_in_out)));
        at.set(now, r, animate);
        round.set(now, radius, animate);
        Some((at.get(now), round.get(now)))
    }

    /// Where the selection's glass is heading, in the list (unscrolled), for tests.
    #[cfg(test)]
    pub(super) fn glass_heading(&self) -> Option<Rect> {
        self.view.glass.as_ref().map(|(r, _)| r.target())
    }

    /// How the row of `key` (showing `agent`) is on screen, eased: how far in its Viewing
    /// mark is (0 to 1), how far toward the focused pane's look, and whether the pane showing
    /// it is pinned. A member's `parent` (the agent that started it) is marked instead when
    /// one pane shows both. A team's card is marked as its top row is.
    fn seen(f: &Frame, key: AgentKey, agent: &Agent, parent: Option<&Agent>) -> (f32, f32, bool) {
        let seen = viewing::seen_under(f.viewing, agent, parent);
        let time = if f.animate { 0.2 } else { 0.0 };
        let ctx = f.ui.ctx();
        let shown = ctx.animate_bool_with_time(f.id(("seen", key)), seen.is_some(), time);
        let primary = ctx.animate_bool_with_time(f.id(("seen-primary", key)), seen == Some(crate::agents::model::Seen::Primary), time);
        (shown, primary, f.viewing.pinned(agent))
    }

    /// A press and hold (or right click) on `hit`, what's `held`, starts its reveal. Returns
    /// how long it has been held at `now`, while it is. `hovered`: the pointer is on it.
    fn hold(&mut self, hit: Option<&egui::Response>, hovered: bool, held: Held, now: f64) -> Option<f64> {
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
        r.drawn |= r.touch || hovered;
        Some(now - r.since)
    }

    /// How far along the lines of what's `held` were drawn (see [`Reveal::shifted`]).
    fn shifted(&mut self, held: Held, shifted: f32) {
        if let Some(r) = self.view.reveal.as_mut().filter(|r| r.held == held) {
            r.shifted = shifted;
        }
    }
}
