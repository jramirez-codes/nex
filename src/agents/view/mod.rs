//! Drawing the Agents pane: a card per team under small grey section headers, the
//! highlighted one under a piece of accent-tinted Liquid Glass that glides from card to card. Pipelines
//! come first (each run from a shell, and each agent that started runs, with its runs nested
//! under it; a run never moves between sections), then the other agents in Needs you,
//! Working, Done and Idle, each sorted by the agent's type, then by the name on its card; an
//! empty section is left out.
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
//! The work divides by role, a folder or file for each: `rows` (what each row shows,
//! worked out once per change of the list, and what it says), `state` (what's kept between
//! frames: [`ViewState`], the motion, the balls on the connectors, the selection's glass, a press and hold, what's on
//! screen, the pulse, the host notices), `layout` (where everything goes), `list` (the
//! list's drawing: headers, cards, glass, connectors, rows, and their clicks) and `paint`
//! (the leaf painters, the words, the titles that run on into line 2, the tree connectors).
//! Here are what a frame shares (`Frame`) and the orchestration: `paint`, what's open, the
//! selection and scrolling. Tests are in `tests`.
//!
//! Start at [`AgentsPane::paint`], below.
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

mod follow;
mod layout;
mod list;
mod paint;
mod rows;
mod state;
pub(in crate::agents) use rows::NoteItem;
use state::LaidOut;
pub(in crate::agents) use state::ViewState;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
#[cfg(test)]
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, FontId, Painter, Rect, Ui, Vec2};

use crate::agents::model::{AgentKey, Agents, Traffic, Viewing};
use crate::agents::view::paint::{empty_state, notes_layout};
use crate::agents::view::rows::{RowKind, Rows};
use crate::agents::view::state::{pulse, viewing};
use crate::agents::{AgentsPane, Target};
use crate::ui::motion::glide::animations;
use crate::ui::overlays::notice::Notice;
use crate::ui::theme::Theme;
use crate::ui::widgets::PaneFrame;

/// The host notices' inset from the body's edges.
const SIDE: f32 = 18.0;

/// What [`AgentsPane::paint`] draws, besides where.
pub struct PaintArgs<'a> {
    /// The pane's id, for its widgets' ids.
    pub pane: u64,
    pub focused: bool,
    pub c: &'a Theme,
    /// All the agents, sorted.
    pub agents: &'a Agents,
    /// The messages between them: each runs a ball along the line joining the two.
    pub traffic: &'a Traffic,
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
    /// The messages between them, for the balls on the connectors.
    traffic: &'a Traffic,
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
        let PaintArgs { pane, focused, c, agents, traffic, notes, viewing, project_notes, open_note } = args;
        let ctx = ui.ctx().clone();
        let (time, window_focused) = ctx.input(|i| (i.time, i.focused));
        let f = Frame {
            base: PaneFrame { ui, theme: c, pane, clip: rect.intersect(painter.clip_rect()), focused },
            viewing,
            traffic,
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
        self.view.body_h = Some(body.height());
        self.view.drawn_notes.clear();
        if !body.is_positive() {
            return;
        }

        let (rows, remade) = self.view.rows(agents, project_notes);
        if remade {
            self.remade(&rows);
            self.view.follow.fell = None;
            self.view.follow.fell_keyed = false;
        }
        let drawn = &self.view.motion.rows;
        self.view.blobs.update(&rows, f.pulse, f.animate, |key| drawn.get(&key).is_some());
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
        self.follow_move(&rows);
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
                // Its folders are open unless the user closed them (looked up only when any is:
                // the key is a copy of the row's path, made every frame).
                let none_closed = self.folders_closed.is_empty();
                for note in rows.rows[team.notes..team.rows.end].iter().filter_map(|r| r.note.as_ref()) {
                    if let NoteItem::Folder { path, .. } = &note.item
                        && (none_closed || !self.folders_closed.contains(&(note.folder.clone(), path.clone())))
                    {
                        open.insert(note.key);
                    }
                }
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
    /// first row, where it's no longer highlighted: no key moved it there. A pane just opened starts there too, silently: Enter goes to the most urgent
    /// agent, but no row is highlighted for it (see [`AgentsPane::highlighted`]).
    fn fix_selection(&mut self) {
        let has = |targets: &[(Target, Rect)], t: Target| targets.iter().any(|(x, _)| *x == t);
        if self.selected.is_none_or(|p| !has(&self.targets, Target::Row(p))) {
            let top = self.selected.and_then(|p| self.team_of.get(&p).copied()).filter(|k| has(&self.targets, Target::Row(*k)));
            let first = self.targets.first().map(|(Target::Row(k), _)| *k);
            let was = self.selected;
            self.selected = top.or(first);
            if let Some(fell) = was.zip(self.selected) {
                self.view.follow.fell = Some(fell);
                self.view.follow.fell_keyed = top.is_none() && self.view.keyed;
            }
            if top.is_none() {
                self.view.keyed = false;
            }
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
}
