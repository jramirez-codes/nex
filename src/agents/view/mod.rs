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
//! A standalone agent's card (local, or on an ssh host whose notes are listed) ends with a Notes group, even when its folder has no notes yet, laid out as
//! a nested pipeline and its stages are: a Notes row (its chevron folds the group; open by
//! default on the card whose agent is on screen), a row per note, and `+ New note`. A click on
//! a note asks the app to open it, on `+ New note` to make one; right-clicking the card offers
//! "New note" too.
//!
//! The work divides by role: `rows` (what each row shows, worked out once per change of
//! the list), `text` (the words), `layout` (where everything goes), `titles` (which titles
//! run on into line 2, kept between frames), `paint` (the leaf painters), `viewing` (what's
//! on screen), `reveal` (a press and hold scrolling cut-off lines), `motion_state` (where
//! everything that moves is, and the selection's glass), `list` (the list's drawing: headers,
//! cards, glass, connectors, rows), `notes` (the host notices: swipes,
//! closes, drawing), `pulse` (the breathing badges' clock and the repaints it asks for), and
//! here the state kept between frames ([`ViewState`]), what a frame shares (`Frame`), and the
//! orchestration: `paint`, scrolling, clicks and motion. Tests are in `tests`, a file for each
//! of these.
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
mod list;
mod motion_state;
mod notes;
mod paint;
mod pulse;
mod reveal;
mod rows;
pub(in crate::agents) use rows::{NoteItem, NoteRow};
#[cfg(test)]
mod tests;
mod text;
mod titles;
mod viewing;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, FontId, Painter, Rect, Ui, Vec2};

use crate::agents::model::{Agent, AgentKey, Agents, Viewing};
use crate::agents::view::layout::Layout;
use crate::agents::view::motion_state::{Connectors, Glass, Motion};
use crate::agents::view::notes::Swipe;
use crate::agents::view::paint::{empty_state, notes_layout};
use crate::agents::view::pulse::Pulse;
use crate::agents::view::reveal::{Held, Reveal};
use crate::agents::view::rows::{RowKind, Rows};
use crate::agents::view::titles::Titles;
use crate::agents::{AgentsPane, Target};
use crate::project_notes::Library;
use crate::ui::glide::{Lerp, animations};
use crate::ui::notice::{Notice, NoticeKey, Notices};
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
    /// The rows, made again only when the list's or the notes' generation changes.
    rows: Option<Arc<Rows>>,
    /// The open set a layout is made with: the open teams and the open Notes groups (kept
    /// to reuse its room).
    pub(in crate::agents) open: HashSet<AgentKey>,
    /// The Notes rows of the last rows, by key: what a click or key on one does.
    pub(in crate::agents) note_rows: HashMap<AgentKey, NoteRow>,
    /// The top rows whose title runs on into line 2, kept until what they depend on changes.
    titles: Titles,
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
    flung: HashMap<NoticeKey, (f32, Notice)>,
    /// How far below the body's top the list's content starts this frame (the notices'
    /// height).
    pub(super) inset: f32,
    /// The notices drawn this frame: key, card (where it is, swiped) and close target.
    pub(super) drawn_notes: Vec<(NoticeKey, Rect, Rect)>,
    /// The breathing badges' clock, kept still while the window isn't focused.
    pulse: Pulse,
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
            open: HashSet::new(),
            note_rows: HashMap::new(),
            titles: Titles::default(),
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
            pulse: Pulse::default(),
            glass: None,
            pressed: None,
            focus: None,
            drawn_glass: Vec::new(),
        }
    }

    /// `agents` as rows: the ones made last time, unless the list or `notes` changed since.
    /// Says whether they were made again.
    fn rows(&mut self, agents: &Agents, notes: &Library) -> (Arc<Rows>, bool) {
        if let Some(rows) = self.rows.as_ref().filter(|r| r.generation == agents.generation() && r.notes_generation == notes.generation()) {
            return (Arc::clone(rows), false);
        }
        let rows = Arc::new(Rows::new(agents, notes));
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
    /// Each standalone agent's folder's project notes, local or on its host: its card's Notes group.
    pub project_notes: &'a crate::project_notes::Library,
    /// The note (folder, file) shown in a note pane of the tab on screen (the focused one
    /// first): its row is highlighted.
    pub open_note: Option<(&'a crate::project_notes::Folder, &'a str)>,
}

/// Everything a frame's drawing shares.
#[derive(Clone, Copy)]
struct Frame<'a> {
    /// What every pane's frame has; `clip` is the pane's visible content.
    base: PaneFrame<'a>,
    /// Which agents are on screen, for their rows' `Tab N`.
    viewing: &'a Viewing,
    now: Instant,
    /// Seconds, for what moves.
    time: f64,
    /// Seconds on the pulse's clock ([`pulse`]), for the breathing badges and moving tiles:
    /// `time` in steps, still while the window isn't focused.
    pulse: f64,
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
        let PaintArgs { pane, focused, c, agents, notes, viewing, project_notes, open_note } = args;
        let ctx = ui.ctx().clone();
        let (time, window_focused) = ctx.input(|i| (i.time, i.focused));
        let f = Frame {
            base: PaneFrame { ui, theme: c, pane, clip: rect.intersect(painter.clip_rect()), focused },
            viewing,
            now: Instant::now(),
            time,
            pulse: self.view.pulse.tick(time, window_focused),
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

        let (rows, remade) = self.view.rows(agents, project_notes);
        if remade {
            self.remade(&rows);
        }
        // A member coming into view opens its team, so its row is there to be marked.
        if self.view.viewing != *viewing {
            let was = std::mem::replace(&mut self.view.viewing, viewing.clone());
            self.expanded.extend(viewing::teams_to_open(viewing, &was, &rows));
        }
        let long = self.view.titles.long(painter, &rows, body.width(), viewing, f.now);
        let open = self.open_set(&rows, viewing);
        let (laid, relaid, resized) = self.view.laid_out(&rows, body.width(), &open, &long);
        self.view.open = open;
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
        let busy = self.paint_list(&f, painter, body, &laid, inset, open_note);
        self.scroll.scrollbar(ui, painter, body, f.id("scrollbar"), laid.layout.content_h + inset);
        self.float_notes(&f, painter, &notes);
        if busy {
            ctx.request_repaint();
        }
        // Working badges breathe, a step of the pulse at a time, while the window has the focus
        // and the pane shows (a hidden pane isn't drawn, so asks for nothing); ages tick when
        // one of them would read differently.
        if rows.breathes && f.animate && window_focused && f.clip.is_positive() {
            ctx.request_repaint_after(pulse::delay_to_next(f.time, ctx.input(|i| i.predicted_dt)));
        }
        if let Some(next) = pulse::next_age_change(&rows, f.now) {
            ctx.request_repaint_after(next);
        }
    }

    /// The teams and Notes groups that are open: `expanded`, and the Notes row of every folder
    /// whose group is open ([`AgentsPane::notes_open`]: by default the card whose agent is on
    /// screen). Reuses the set kept in the view state.
    fn open_set(&mut self, rows: &Rows, viewing: &Viewing) -> HashSet<AgentKey> {
        let mut open = std::mem::take(&mut self.view.open);
        open.clear();
        open.extend(self.expanded.iter().copied());
        for team in &rows.teams {
            let Some(row) = rows.rows.get(team.notes).filter(|r| r.kind == RowKind::NotesGroup) else { continue };
            let Some(note) = &row.note else { continue };
            let on_screen = || viewing::seen_under(viewing, &rows.rows[team.rows.start].agent, None).is_some();
            if self.notes_open.get(&note.folder).copied().unwrap_or_else(on_screen) {
                open.insert(row.key());
            }
        }
        open
    }

    /// The header's counts after the pane's title, each in its color: `2 need you`,
    /// `7 working`, `1 in review` (non-zero ones only), as of the last frame drawn.
    pub fn header_counts(&self) -> Vec<(Color32, &str)> {
        self.view.rows.as_ref().map_or_else(Vec::new, |r| r.counts.iter().map(|(b, t)| (paint::badge_color(*b), t.as_str())).collect())
    }

    /// The rows were made again (the list changed): each row of a card that opens (its
    /// members and its notes rows too) has its card noted for the keys, and teams that broke up, or whose top row is gone, close.
    fn remade(&mut self, rows: &Rows) {
        self.team_of.clear();
        self.view.note_rows.clear();
        for team in rows.teams.iter().filter(|t| t.opens()) {
            for row in &rows.rows[team.rows.clone()] {
                self.team_of.insert(row.key(), team.key);
            }
        }
        for row in &rows.rows {
            if let Some(note) = &row.note {
                self.view.note_rows.insert(note.key, note.clone());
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

    /// Where the selection's glass goes this frame (on screen) and how round: on the row held
    /// down, else the selected one; on its own row, as round as its card, if it's a team's
    /// top row, else inset round the member's row. `None` with nothing selected.
    fn glass_target(&self, motion: &Motion, origin: Vec2, now: f64) -> Option<(AgentKey, Rect, f32)> {
        let key = self.glass_key()?;
        let item = motion.rows.get(&key)?;
        let placed = item.data.placed();
        let r = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
        let top = item.data.rows.teams[item.data.row().team].key == key;
        let (r, radius) = paint::row_glass(r, top, placed.last);
        Some((key, r, radius))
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
    /// moves with its row; blended to it from where it was when the selection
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
