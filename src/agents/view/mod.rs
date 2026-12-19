//! Drawing the Agents pane: a card per team under small grey section headers, the
//! highlighted one under a piece of accent-tinted Liquid Glass that glides from card to card. Pipelines
//! come first (each run from a shell, and each agent that started runs, with its runs nested
//! under it; a run never moves between sections), then the other agents in Needs you,
//! Working, Done and Idle; an empty section is left out.
//!
//! Every row has one shape: an avatar (the agent kind's icon, round; a pipeline's tile a
//! rounded square) with the status as a small badge on its corner; its name with its age
//! right-aligned; its task (orange when it needs you); its kind, folder or worktree, and tab.
//! A pipeline's row has a segmented step bar. A team's members hang off its top row by tree connectors
//! (`layout::branch_slots`), in compact rows inside its card; Space or the chevron opens and
//! closes a team. Tinted Liquid Glass is the only highlight: one piece glides to the card
//! held down, else the selected one, else the one whose agent is in the focused pane; any
//! other agent on screen (`Viewing`) has fainter glass of its own. An agent on screen also
//! has a "Viewing" pill on its card (`Pinned` in a pinned pane), a member an eye. Narrow (a phone), the type is bigger and the levels tighter.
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
//! A click on a row jumps to its agent, on a team's chevron opens or closes it; pressing and
//! holding a row, or
//! right-clicking it, scrolls its cut-off lines into view without opening anything.
//!
//! The host notices float over the top of the list: it scrolls underneath them (seen through
//! their glass), its content starts below them (the `inset`) so the first card is clear of
//! them at rest, and a notice is dismissed with its close (×) or a sideways swipe, the list
//! gliding up as it fades.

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
use crate::agents::view::layout::{Layout, Placed};
use crate::agents::view::paint::{CardLook, NotesLaid, RowLook, branch_lines, empty_state, notes_layout, paint_notes, section_header};
use crate::agents::view::reveal::{Held, Reveal};
use crate::agents::view::rows::{Row, Rows, Section};
use crate::agents::{AgentsPane, Target};
use crate::ui::glide::{Lerp, animations, ease_in_out};
use crate::ui::notice::{self, Notice, Notices};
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
    /// The row last jumped to: the selection's glass is held on it until the jump is over
    /// (see `end_jump`), so it glides there even while the tab opened for it shows no agent
    /// yet (an asleep agent's, attaching to its session).
    pub(super) jumping: Option<Jump>,
    /// The egui pass the list was last drawn in.
    painted: Option<u64>,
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
    /// A drag that started on a notice, while the pointer is down.
    swipe: Option<Swipe>,
    /// Notices swiped away, by key: how far they went and what they said, kept while they
    /// fade out (and dropped if one comes back saying something else).
    flung: HashMap<String, (f32, Notice)>,
    /// How far below the body's top the list's content starts this frame (the notices'
    /// height).
    pub(super) inset: f32,
    /// The notices drawn this frame: key, card (where it is, swiped) and close target.
    pub(super) drawn_notes: Vec<(String, Rect, Rect)>,
    /// The selection's glass, gliding to the next card or row when the selection moves.
    /// `None` while nothing is selected.
    glass: Option<Glass>,
    /// The row pressed last frame (the pointer or a finger held down on it): the glass is
    /// on it while it's held.
    pressed: Option<AgentKey>,
    /// The row whose agent is on screen in the focused pane, as of this frame: the gliding
    /// glass is on it when nothing is held or selected.
    focus: Option<AgentKey>,
    /// Each piece of glass drawn this frame: its row, where (on screen), and how strong.
    pub(super) drawn_glass: Vec<(AgentKey, Rect, f32)>,
}

impl ViewState {
    /// A row jumped to its agent `to`: the highlight isn't drawn, the glass goes to it.
    pub(super) fn jumped_to(&mut self, to: AgentKey) {
        self.jumped = true;
        self.jumping = Some(Jump { to, from: self.focus, left: false, away: false });
    }

    pub(super) fn new() -> ViewState {
        ViewState {
            reveal_selection: false,
            jumped: false,
            jumping: None,
            painted: None,
            rows: None,
            laid: None,
            motion: Motion::default(),
            viewing: Viewing::default(),
            order: Vec::new(),
            reveal: None,
            notices: Notices::default(),
            swipe: None,
            flung: HashMap::new(),
            inset: 0.0,
            drawn_notes: Vec::new(),
            glass: None,
            pressed: None,
            focus: None,
            drawn_glass: Vec::new(),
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
    fn laid_out(&mut self, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> (Arc<LaidOut>, bool, bool) {
        if let Some(laid) = self.laid.as_ref().filter(|l| l.fits(rows, width, open, long)) {
            return (Arc::clone(laid), false, false);
        }
        let resized = self.laid.as_ref().is_some_and(|l| l.width != width);
        let laid = Arc::new(LaidOut::new(rows, width, open, long));
        self.laid = Some(Arc::clone(&laid));
        (laid, true, resized)
    }
}

/// A row jumped to its agent, while the selection's glass is held on it (see
/// [`ViewState::jumping`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct Jump {
    /// The row jumped to.
    pub(super) to: AgentKey,
    /// The focused pane's row when it jumped.
    from: Option<AgentKey>,
    /// The focus has been somewhere other than `from` since.
    left: bool,
    /// The Agents pane has been drawn without the focus since.
    away: bool,
}

/// The selection's glass between frames. It's drawn on its card's rect as the card is
/// drawn that frame (so it opens and closes with the card, on the same motion), blended from
/// where it was when the selection moved there, over [`motion::MOVE`]: the glide is only
/// between cards.
struct Glass {
    /// The row it's on.
    key: AgentKey,
    /// Where it was (in the list, unscrolled) and how round, when it set off for `key`.
    from: (Rect, f32),
    /// When it set off; minus infinity when it's simply there.
    start: f64,
    /// Where it was drawn last, and where it was heading.
    drawn: (Rect, f32),
    target: Rect,
}

impl Glass {
    /// How far it is from `from` to its card, 0 to 1, eased.
    fn t(&self, now: f64) -> f32 {
        ease_in_out(((now - self.start) / motion::GLASS_GLIDE).clamp(0.0, 1.0) as f32)
    }
}

/// A layout of the rows, and what it was made from (see [`ViewState::laid_out`]).
struct LaidOut {
    rows: Arc<Rows>,
    width: f32,
    open: HashSet<AgentKey>,
    /// The top rows whose title runs on into line 2 ([`paint::long_titles`]).
    long: HashSet<AgentKey>,
    layout: Arc<Layout>,
    /// Each open team's connectors ([`Layout::slots`] split by team), by its top row's key.
    connectors: Vec<(AgentKey, Connectors)>,
}

impl LaidOut {
    fn new(rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> LaidOut {
        let layout = layout::layout_titled(rows, width, open, long);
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
        LaidOut { rows: Arc::clone(rows), width, open: open.clone(), long: long.clone(), layout: Arc::new(layout), connectors }
    }

    /// Whether it is the layout of `rows`, `width` wide with `open` open.
    fn fits(&self, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> bool {
        Arc::ptr_eq(&self.rows, rows) && self.width == width && self.open == *open && self.long == *long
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

/// How far a drag on a notice goes before its direction decides whether it's a swipe
/// (sideways) or the list's scroll (up or down), as [`crate::ui::touch_pan::TouchPan`] does.
const SWIPE_SLOP: f32 = 8.0;

/// A drag that started on a notice.
struct Swipe {
    /// The notice's key.
    key: String,
    /// How far sideways the pointer has gone since the press (points).
    dx: f32,
    /// Once past [`SWIPE_SLOP`]: sideways (a swipe) or not (left to the list).
    sideways: Option<bool>,
}

impl Swipe {
    /// The swipe moving the notice `key` sideways, if this is one.
    fn of(&self, key: &str) -> Option<f32> {
        (self.key == key && self.sideways == Some(true)).then_some(self.dx)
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
#[derive(Clone, Copy)]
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
        // The list starts right under the pane's bar: the first section header's own room
        // above its title is the gap, as between sections.
        let body = rect;
        // The notices float over the list: the content starts below them.
        let notices = self.view.notices.update(f.time, notes, f.animate);
        let notes = notes_layout(&f, painter, body, &notices);
        let inset = notes.inset;
        self.view.inset = inset;
        self.view.drawn_notes.clear();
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
        let long = paint::long_titles(painter, &rows, body.width(), viewing);
        let (laid, relaid, resized) = self.view.laid_out(&rows, body.width(), &self.expanded, &long);
        if relaid {
            self.note_layout(&laid);
            // A resize puts everything in place at once: rows gliding behind a window's edge
            // would only lag.
            self.view.motion.update(f.time, f.animate && !resized, &laid);
        }
        self.fix_selection();
        // Empty once the last row has faded away.
        if self.view.motion.rows.is_empty() {
            empty_state(&f, painter, Rect::from_min_max(body.min + Vec2::new(0.0, inset), body.max));
            self.float_notes(&f, painter, &notes);
            return;
        }

        self.scroll_to(&f, body, &laid, inset);
        let busy = self.paint_list(&f, painter, body, &laid, inset);
        self.scroll.scrollbar(ui, painter, body, f.id("scrollbar"), laid.layout.content_h + inset);
        self.float_notes(&f, painter, &notes);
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

    /// The layout changed: what the keys move through, each shown row.
    fn note_layout(&mut self, laid: &LaidOut) {
        self.targets.clear();
        for p in &laid.layout.rows {
            self.targets.push((Target::Row(laid.rows.rows[p.row].key()), p.rect));
        }
    }

    /// A selection that's gone moves to its team's top row (its team closed), else to the
    /// first row.
    fn fix_selection(&mut self) {
        let has = |targets: &[(Target, Rect)], t: Target| targets.iter().any(|(x, _)| *x == t);
        if self.selected.is_none_or(|p| !has(&self.targets, Target::Row(p))) {
            let top = self.selected.and_then(|p| self.team_of.get(&p).copied()).filter(|k| has(&self.targets, Target::Row(*k)));
            let first = self.targets.first().map(|(Target::Row(k), _)| *k);
            self.selected = top.or(first);
        }
    }

    /// Scroll with the wheel or a finger over `body`, keeping a stop moved to with the
    /// keyboard in view.
    fn scroll_to(&mut self, f: &Frame, body: Rect, laid: &LaidOut, inset: f32) {
        // A finger holding a row to read it doesn't scroll the list as it lets go, nor one
        // swiping a notice away.
        if self.view.reveal.is_some_and(|r| r.touch) || self.view.swipe.as_ref().is_some_and(|s| s.sideways == Some(true)) {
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
                top..r.bottom() + 8.0 + inset
            })
        } else {
            None
        };
        self.scroll.update(f.ui, body, laid.layout.content_h + inset, reveal);
    }

    /// The groups, headers, connectors and rows where the motion has them now, scrolled, with
    /// the clicks on the rows. Returns whether anything is still moving.
    fn paint_list(&mut self, f: &Frame, painter: &Painter, body: Rect, laid: &LaidOut, inset: f32) -> bool {
        let ui = f.ui;
        let now = f.time;
        let origin = body.min.to_vec2() + Vec2::new(0.0, inset - self.scroll.pos);
        // The cards draw under the notices, but nothing under one reacts to the pointer.
        let mut hit_frame = *f;
        hit_frame.base.clip.min.y = f.clip.min.y.max(body.top() + inset);
        let h = &hit_frame;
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
            section_header(&p, Rect::from_min_size(Pos2::new(r.left(), item.y(now)), r.size()).translate(origin), *section, &m, f.theme);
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
        // How each row's agent is on screen, and the one in the focused pane: highlighted at
        // rest, so the glass is on it when nothing else is selected.
        let mut marks: HashMap<AgentKey, (f32, f32, bool)> = HashMap::new();
        for (key, item) in motion.rows.iter() {
            let row = item.data.row();
            let parent = row.parent.map(|i| &*item.data.rows.rows[i].agent);
            marks.insert(*key, Self::seen(f, *key, &row.agent, parent));
        }
        let focus = marks
            .iter()
            .filter(|(_, m)| m.0 * m.1 > 0.5)
            .max_by(|a, b| (a.1.0 * a.1.1).total_cmp(&(b.1.0 * b.1.1)).then(b.0.cmp(a.0)))
            .map(|(k, _)| *k);
        self.view.focus = focus;
        self.end_jump(focus, f.focused, ui.ctx().cumulative_pass_nr(), &motion);
        let glide_key = self.glass_key();
        self.view.drawn_glass.clear();
        // How much of a row's own glass shows: none while the gliding glass is on it, coming
        // back as that glides away and going as it arrives, so the hand-off doesn't pop.
        let own = |key: AgentKey| {
            let time = if f.animate { motion::GLASS_GLIDE as f32 } else { 0.0 };
            1.0 - ui.ctx().animate_bool_with_time(f.id(("glass-here", key)), glide_key == Some(key), time)
        };
        let card_hover = |key: AgentKey, r: Rect| {
            let on = ui.rect_contains_pointer(r.intersect(h.clip));
            ui.ctx().animate_bool_with_time(f.id(("card-hover", key)), on, if f.animate { 0.12 } else { 0.0 })
        };
        for (key, r, opacity, top) in &cards {
            let (key, r, opacity) = (*key, *r, *opacity);
            if top.is_none() || !r.intersects(body) || opacity <= 0.0 {
                continue;
            }
            let look = CardLook { hover: card_hover(key, r) };
            let mut p = bp.clone();
            p.multiply_opacity(opacity);
            paint::card(&p, r, &look);
            // On screen, not where the gliding glass is: glass of its own, full for the focused
            // pane's agent, fainter for another pane's.
            let (seen, primary, _) = marks.get(&key).copied().unwrap_or_default();
            let strength = seen * f32::lerp(paint::GLASS_FAINT, paint::GLASS_FULL, primary) * own(key);
            if strength > 0.01 {
                paint::glass(&p, r, paint::CARD_RADIUS as f32, strength, f.theme.accent);
                self.view.drawn_glass.push((key, r, strength * opacity));
            }
        }
        // The selection's glass, over the cards and under what's on them, gliding to it.
        let target = self.glass_target(&motion, &cards, origin, now);
        // It fades in where it first lands and out where it was last.
        let on = ui.ctx().animate_bool_with_time(f.id("glass-on"), target.is_some(), if f.animate { motion::GLASS_FADE as f32 } else { 0.0 });
        let glided = self.glide_glass(target.map(|(k, r, radius)| (k, r.translate(-origin), radius)), now, f.animate);
        if on <= 0.0 {
            self.view.glass = None;
        }
        if let Some(r) = glided.filter(|_| on > 0.0) {
            let strength = on * if self.view.pressed.is_some() { paint::GLASS_PRESSED } else { paint::GLASS_FULL };
            let at = r.0.translate(origin);
            paint::glass(&bp, at, r.1, strength, f.theme.accent);
            if let Some(k) = glide_key {
                self.view.drawn_glass.push((k, at, strength));
            }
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
            let placed =
                Placed { row: placed.row, rect, level: placed.level, avatar: placed.avatar.translate(shift), text_x: placed.text_x + shift.x };
            let leaving = item.leaving;
            let mut hovered = false;
            let mut held = None;
            let mut hit = None;
            if !leaving {
                hit = h.interact(rect, ("row", key));
                hovered = hit.as_ref().is_some_and(|h| h.hovered()) || ui.rect_contains_pointer(rect.intersect(h.clip));
                held = self.hold(hit.as_ref(), hovered, Held::Row(key), now);
                if hit.as_ref().is_some_and(|h| h.is_pointer_button_down_on()) {
                    pressed = Some(key);
                }
                if !holding && hit.as_ref().is_some_and(|h| h.clicked()) {
                    self.jump(key);
                    ui.ctx().request_repaint();
                }
            }
            let (seen, primary, pinned) = marks.get(&key).copied().unwrap_or_default();
            let mut rp = bp.clone();
            rp.multiply_opacity(item.opacity(now));
            // A member on screen: its own glass under it, as a card's.
            let strength = seen * f32::lerp(paint::GLASS_FAINT, paint::GLASS_FULL, primary) * own(key);
            if row.parent.is_some() && strength > 0.01 {
                let at = paint::member_rect(rect);
                paint::glass(&rp, at, paint::MEMBER_RADIUS as f32, strength, f.theme.accent);
                self.view.drawn_glass.push((key, at, strength * item.opacity(now)));
            }
            let look = RowLook {
                selected: glide_key == Some(key),
                focused: f.focused,
                hover: ui.ctx().animate_bool_with_time(f.id(("hover", key)), hovered, if f.animate { 0.12 } else { 0.0 }),
                seen,
                primary,
                pinned,
                open: (row.parent.is_none() && item.data.rows.teams[row.team].is_team()).then(|| motion.teams.get(now, &key)),
                held,
            };
            let hits = paint::row(f, &rp, &placed, row, &item.data.layout.metrics, &look);
            self.shifted(Held::Row(key), hits.shifted);
            if leaving {
                continue;
            }
            // Over the row's own click (the later one takes it).
            if let Some(c) = hits.chevron
                && let Some(resp) = h.interact(c, ("chevron", key))
            {
                if resp.clicked() {
                    self.selected = Some(key);
                    self.toggle_team(key);
                    ui.ctx().request_repaint();
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if let Some((r, path)) = hits.worktree {
                let r = r.intersect(h.clip);
                if r.is_positive() {
                    ui.interact(r, f.id(("worktree", key)), Sense::hover()).on_hover_text(path);
                }
            }
            if let Some(resp) = hit {
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        }
        self.view.order = order;
        self.view.pressed = pressed;
        // A hold whose row isn't drawn (or a right click's the pointer left) is over.
        if self.view.reveal.is_some_and(|r| !r.drawn) {
            self.view.reveal = None;
        }
        motion.forget_gone(now);
        let gliding = self.view.glass.as_ref().is_some_and(|g| g.t(now) < 1.0);
        let busy = motion.busy(now) || gliding || self.view.reveal.is_some();
        self.view.motion = motion;
        busy
    }

    /// The notices over the list: their clicks (registered after the rows', so they win),
    /// swipes and closes, then drawn over what the list drew, so their glass takes it in.
    fn float_notes(&mut self, f: &Frame, painter: &Painter, notes: &NotesLaid) {
        let ui = f.ui;
        let ctx = ui.ctx();
        let time = |t: f32| if f.animate { t } else { 0.0 };
        let mut looks = Vec::with_capacity(notes.items.len());
        for (n, _, r, presence) in &notes.items {
            let key = &n.key;
            // Swiped away, then back saying something else: it's at rest again.
            if self.view.flung.get(key).is_some_and(|(_, was)| was != n) {
                self.view.flung.remove(key);
            }
            let mut close = None;
            // A notice still coming or going takes no clicks.
            if *presence >= 1.0 {
                let body = ui.interact(r.intersect(f.clip), f.id(("notice", key)), Sense::click_and_drag());
                close = f.interact(notice::close_rect(*r, &notes.style), ("notice-close", key));
                if body.dragged() {
                    // From the press: the first clear direction decides, so a drag up or down
                    // that starts on a notice still scrolls the list.
                    let d = ui.input(|i| i.pointer.interact_pos().zip(i.pointer.press_origin()).map(|(p, o)| p - o)).unwrap_or_default();
                    let s = self.view.swipe.get_or_insert_with(|| Swipe { key: key.clone(), dx: 0.0, sideways: None });
                    if s.key == *key {
                        if s.sideways.is_none() && d.length() > SWIPE_SLOP {
                            s.sideways = Some(d.x.abs() > d.y.abs());
                        }
                        if s.sideways == Some(true) {
                            s.dx = d.x;
                        }
                    }
                }
                if body.drag_stopped()
                    && let Some(dx) = self.view.swipe.take_if(|s| s.key == *key).and_then(|s| s.of(key))
                    && dx.abs() > notice::SWIPE_DISMISS * r.width()
                {
                    self.view.flung.insert(key.clone(), (dx, n.clone()));
                    self.view.notices.dismiss(n, f.time);
                    ctx.request_repaint();
                }
                if close.as_ref().is_some_and(|c| c.clicked()) {
                    self.view.notices.dismiss(n, f.time);
                    ctx.request_repaint();
                }
            }
            let hovered = close.as_ref().is_some_and(|c| c.hovered());
            if let Some(c) = close {
                c.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            let close_hover = ctx.animate_bool_with_time(f.id(("notice-close-hover", key)), hovered, time(0.12));
            let (target, secs) = match (self.view.swipe.as_ref().and_then(|s| s.of(key)), self.view.flung.get(key)) {
                (Some(dx), _) | (None, Some(&(dx, _))) => (dx, 0.0),
                _ => (0.0, time(0.15)),
            };
            let swipe = ctx.animate_value_with_time(f.id(("notice-swipe", key)), target, secs);
            if swipe != target {
                ctx.request_repaint();
            }
            looks.push(notice::Look { presence: *presence, swipe, close_hover });
        }
        // A swiped-away notice is kept only while it's still shown.
        self.view.flung.retain(|k, _| notes.items.iter().any(|(n, ..)| n.key == *k));
        // A drag is over once nothing is down, or once its notice is gone, wherever it let go
        // (a notice fading takes no input, so its own release may never come).
        let down = ui.input(|i| i.pointer.any_down());
        if self.view.swipe.as_ref().is_some_and(|s| !down || !notes.items.iter().any(|(n, ..)| n.key == s.key)) {
            self.view.swipe = None;
        }
        let closes = paint_notes(f, painter, notes, &looks);
        for (((n, _, r, _), look), close) in notes.items.iter().zip(&looks).zip(closes) {
            self.view.drawn_notes.push((n.key.clone(), r.translate(Vec2::new(look.swipe, 0.0)), close));
        }
    }

    /// Where the selection's glass goes this frame (on screen) and how round: on the row held
    /// down, else the selected one; over its whole card if it's a team's top row, else
    /// round the member's row. `None` with nothing selected.
    fn glass_target(
        &self,
        motion: &Motion,
        cards: &[(AgentKey, Rect, f32, Option<Arc<Agent>>)],
        origin: Vec2,
        now: f64,
    ) -> Option<(AgentKey, Rect, f32)> {
        let key = self.glass_key()?;
        if let Some((_, r, ..)) = cards.iter().find(|c| c.0 == key) {
            return Some((key, *r, paint::CARD_RADIUS as f32));
        }
        let item = motion.rows.get(&key)?;
        let placed = item.data.placed();
        let r = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
        Some((key, paint::member_rect(r), paint::MEMBER_RADIUS as f32))
    }

    /// Whether the jump the glass is held on is over, this frame: its row is gone (or
    /// going); an agent's pane has the focus, its own or another's than the one it jumped
    /// from; the focus came back to the one it jumped from; or the Agents pane is back,
    /// drawn again after a pass without it (a tab of its own, hidden) or focused again after
    /// a frame without the focus. Then the glass goes back to the focused pane's agent.
    fn end_jump(&mut self, focus: Option<AgentKey>, focused: bool, pass: u64, motion: &Motion) {
        let hidden = self.view.painted.is_some_and(|p| pass > p + 1);
        self.view.painted = Some(pass);
        let Some(j) = self.view.jumping.as_mut() else { return };
        let gone = motion.rows.get(&j.to).is_none_or(|item| item.leaving);
        let landed = focus.is_some_and(|k| k == j.to || Some(k) != j.from);
        let back = j.left && focus.is_some() && focus == j.from;
        let returned = hidden || (j.away && focused);
        if gone || landed || back || returned {
            self.view.jumping = None;
            return;
        }
        j.left |= focus != j.from;
        j.away |= !focused;
    }

    /// The row the selection's glass is on: the one held down, else the selected one, else
    /// the one jumped to until an agent's pane takes the focus, else the focused pane's.
    fn glass_key(&self) -> Option<AgentKey> {
        self.view.pressed.or_else(|| self.highlighted()).or(self.view.jumping.map(|j| j.to)).or(self.view.focus)
    }

    /// The selection's glass on `target` (its row's key, its rect as drawn this frame in
    /// the list, unscrolled, and how round): exactly there while it stays on that row, so it
    /// opens and closes with its card; blended to it from where it was when the selection
    /// moved there; there at once when nothing was selected. Returns where it is now.
    fn glide_glass(&mut self, target: Option<(AgentKey, Rect, f32)>, now: f64, animate: bool) -> Option<(Rect, f32)> {
        let Some((key, r, radius)) = target else {
            // Nothing to glide to: it stays where it was, fading out (see `paint_list`).
            return self.view.glass.as_ref().map(|g| g.drawn);
        };
        let g = self.view.glass.get_or_insert(Glass { key, from: (r, radius), start: f64::NEG_INFINITY, drawn: (r, radius), target: r });
        if g.key != key {
            *g = Glass { key, from: g.drawn, start: if animate { now } else { f64::NEG_INFINITY }, drawn: g.drawn, target: r };
        }
        let t = g.t(now);
        g.drawn = (Rect::lerp(g.from.0, r, t), f32::lerp(g.from.1, radius, t));
        g.target = r;
        Some(g.drawn)
    }

    /// Where the selection's glass is heading, in the list (unscrolled), for tests.
    #[cfg(test)]
    pub(super) fn glass_heading(&self) -> Option<Rect> {
        self.view.glass.as_ref().map(|g| g.target)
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
            // A finger's or the mouse's hold starts once: `pressed_and_held` lasts many frames,
            // and egui's own long press (which it also counts as a right click) comes later.
            // Either lasts until it lets go. A right click starts over.
            if crate::ui::hold::pressed_and_held(h) || h.long_touched() {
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
