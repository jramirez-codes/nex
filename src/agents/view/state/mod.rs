//! What the Agents view keeps between frames ([`ViewState`], and the layout it holds,
//! [`LaidOut`]), and what each piece of it does. Start with `ViewState` here, then follow
//! the piece you're after.
//!
//! - `balls`: the balls running along the connectors, one for each message.
//! - `blobs`: how each liquid blob badge moves, eased when its count of agents changes.
//! - `comet`: what a ball looks like: a glow, and the ball with its tail in one shape.
//! - `glass`: the selection's glass gliding to the selected card, and the jump it's held on.
//! - `motion_state`: where every row, header and connector is on its way to.
//! - `notes`: the host notices over the list: swipes, closes, drawing.
//! - `pulse`: the breathing badges' clock and the repaints it asks for.
//! - `reveal`: a press and hold scrolling cut-off lines.
//! - `viewing`: what's on screen, how a row shows it, and the teams that opens.

pub(in crate::agents::view) mod balls;
pub(in crate::agents::view) mod blobs;
mod comet;
pub(in crate::agents::view) mod glass;
pub(in crate::agents::view) mod motion_state;
pub(in crate::agents::view) mod notes;
pub(in crate::agents::view) mod pulse;
pub(in crate::agents::view) mod reveal;
pub(in crate::agents::view) mod viewing;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::Rect;

use crate::agents::model::{AgentKey, Agents, Viewing};
use crate::agents::view::follow::Follow;
use crate::agents::view::layout::{self, Layout};
use crate::agents::view::paint::connectors::{Connectors, team_connectors};
use crate::agents::view::paint::titles::Titles;
use crate::agents::view::rows::{NoteRow, Rows};
use crate::agents::view::state::balls::Balls;
use crate::agents::view::state::blobs::Blobs;
use crate::agents::view::state::glass::{Glass, Jump};
use crate::agents::view::state::motion_state::Motion;
use crate::agents::view::state::notes::Swipe;
use crate::agents::view::state::pulse::Pulse;
use crate::agents::view::state::reveal::Reveal;
use crate::project_notes::Library;
use crate::ui::overlays::notice::{Notice, NoticeKey, Notices};

/// What the view keeps between frames.
pub(in crate::agents) struct ViewState {
    /// Scroll so the highlighted row is in view on the next frame (after a key moved it).
    pub(in crate::agents) reveal_selection: bool,
    /// A key moved the keyboard's row since the last click in the pane or jump, so it's drawn
    /// highlighted. Otherwise only the agent being viewed is, and the keyboard's row is just
    /// where the next key starts from (and Enter goes).
    pub(in crate::agents) keyed: bool,
    /// The row last jumped to: the selection's glass is held on it until the jump is over
    /// (see `end_jump`), so it glides there even while the tab opened for it shows no agent
    /// yet (an asleep agent's, attaching to its session).
    pub(in crate::agents) jumping: Option<Jump>,
    /// The egui pass the list was last drawn in.
    pub(in crate::agents::view) painted: Option<u64>,
    /// The rows, made again only when the list's or the notes' generation changes.
    pub(in crate::agents::view) rows: Option<Arc<Rows>>,
    /// The open set a layout is made with: the open teams and the open Notes groups (kept
    /// to reuse its room).
    pub(in crate::agents) open: HashSet<AgentKey>,
    /// The Notes rows of the last rows, by key: what a click or key on one does.
    pub(in crate::agents) note_rows: HashMap<AgentKey, NoteRow>,
    /// What carries the selection over a note's move.
    pub(in crate::agents::view) follow: Follow,
    /// The top rows whose title runs on into line 2, kept until what they depend on changes.
    pub(in crate::agents::view) titles: Titles,
    /// Where they go: kept until the rows, the width or the open teams change.
    pub(in crate::agents::view) laid: Option<Arc<LaidOut>>,
    /// Where each row, header and team's connectors is on its way to.
    pub(in crate::agents::view) motion: Motion,
    /// The balls running along the connectors, one for each message.
    pub(in crate::agents::view) balls: Balls,
    /// What was on screen last frame: a member newly in view opens its team.
    pub(in crate::agents::view) viewing: Viewing,
    /// The order the rows are drawn in this frame (kept to reuse its room).
    pub(in crate::agents::view) order: Vec<(bool, f32, AgentKey)>,
    /// A row pressed and held, its cut-off lines scrolling.
    pub(in crate::agents::view) reveal: Option<Reveal>,
    /// The host notices above the list, kept while they fade out.
    pub(in crate::agents::view) notices: Notices,
    /// A drag that started on a notice, while the pointer is down.
    pub(in crate::agents::view) swipe: Option<Swipe>,
    /// Notices swiped away, by key: how far they went and what they said, kept while they
    /// fade out (and dropped if one comes back saying something else).
    pub(in crate::agents::view) flung: HashMap<NoticeKey, (f32, Notice)>,
    /// How far below the body's top the list's content starts this frame (the notices'
    /// height).
    pub(in crate::agents) inset: f32,
    /// How tall the pane's body was when last drawn (`None` before that).
    pub(in crate::agents) body_h: Option<f32>,
    /// The notices drawn this frame: key, card (where it is, swiped) and close target.
    pub(in crate::agents) drawn_notes: Vec<(NoticeKey, Rect, Rect)>,
    /// The breathing badges' clock, kept still while the window isn't focused.
    pub(in crate::agents::view) pulse: Pulse,
    /// How the liquid blob badges move, on that clock.
    pub(in crate::agents::view) blobs: Blobs,
    /// The selection's glass, gliding to the next card or row when the selection moves.
    /// `None` while nothing is selected.
    pub(in crate::agents::view) glass: Option<Glass>,
    /// The agent's row pressed last frame (the pointer or a finger held down on it, not on its
    /// chevron): the glass is on it while it's held. Never a notes row.
    pub(in crate::agents::view) pressed: Option<AgentKey>,
    /// The row whose agent is on screen in the focused pane, as of this frame: the gliding
    /// glass is on it when nothing is held or selected.
    pub(in crate::agents::view) focus: Option<AgentKey>,
    /// Each piece of glass drawn this frame: its row, where (on screen), and how strong.
    pub(in crate::agents) drawn_glass: Vec<(AgentKey, Rect, f32)>,
}

impl ViewState {
    /// A row jumped to its agent `to`: the highlight isn't drawn, the glass goes to it.
    pub(in crate::agents) fn jumped_to(&mut self, to: AgentKey) {
        self.unkey();
        self.jumping = Some(Jump { to, from: self.focus, left: false, away: false });
    }

    /// A click or a jump puts the keyboard's highlight away, for good: a note's move told of
    /// later doesn't bring it back.
    pub(in crate::agents) fn unkey(&mut self) {
        self.keyed = false;
        self.follow.fell_keyed = false;
    }

    pub(in crate::agents) fn new() -> ViewState {
        ViewState {
            reveal_selection: false,
            keyed: false,
            jumping: None,
            painted: None,
            rows: None,
            open: HashSet::new(),
            note_rows: HashMap::new(),
            follow: Follow::default(),
            titles: Titles::default(),
            laid: None,
            motion: Motion::default(),
            balls: Balls::default(),
            viewing: Viewing::default(),
            order: Vec::new(),
            reveal: None,
            notices: Notices::default(),
            swipe: None,
            flung: HashMap::new(),
            inset: 0.0,
            body_h: None,
            drawn_notes: Vec::new(),
            pulse: Pulse::default(),
            blobs: Blobs::default(),
            glass: None,
            pressed: None,
            focus: None,
            drawn_glass: Vec::new(),
        }
    }

    /// `agents` as rows: the ones made last time, unless the list or `notes` changed since.
    /// Says whether they were made again.
    pub(in crate::agents::view) fn rows(&mut self, agents: &Agents, notes: &Library) -> (Arc<Rows>, bool) {
        if let Some(rows) = self.rows.as_ref().filter(|r| r.generation == agents.generation() && r.notes_generation == notes.generation()) {
            return (Arc::clone(rows), false);
        }
        let rows = Arc::new(Rows::new(agents, notes));
        self.rows = Some(Arc::clone(&rows));
        (rows, true)
    }

    /// Where `rows` go `width` wide with `open` open: last frame's layout while none of them
    /// changed, else a new one. Says whether it's new, and whether only the width changed.
    pub(in crate::agents::view) fn laid_out(
        &mut self,
        rows: &Arc<Rows>,
        width: f32,
        open: &HashSet<AgentKey>,
        long: &HashSet<AgentKey>,
    ) -> (Arc<LaidOut>, bool, bool) {
        if let Some(laid) = self.laid.as_ref().filter(|l| l.fits(rows, width, open, long)) {
            return (Arc::clone(laid), false, false);
        }
        let resized = self.laid.as_ref().is_some_and(|l| l.width != width);
        let laid = Arc::new(LaidOut::new(rows, width, open, long));
        self.laid = Some(Arc::clone(&laid));
        (laid, true, resized)
    }
}

/// A layout of the rows, and what it was made from (see [`ViewState::laid_out`]).
pub(in crate::agents::view) struct LaidOut {
    pub(in crate::agents::view) rows: Arc<Rows>,
    pub(in crate::agents::view) width: f32,
    pub(in crate::agents::view) open: HashSet<AgentKey>,
    /// The top rows whose title runs on into line 2 (see [`Titles`]).
    pub(in crate::agents::view) long: HashSet<AgentKey>,
    pub(in crate::agents::view) layout: Arc<Layout>,
    /// Each open team's connectors ([`Layout::slots`] tied to their rows), by its top row's key.
    pub(in crate::agents::view) connectors: Vec<(AgentKey, Arc<Connectors>)>,
}

impl LaidOut {
    fn new(rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> LaidOut {
        let layout = layout::layout_titled(rows, width, open, long);
        let connectors = team_connectors(rows, &layout).into_iter().map(|(key, c)| (key, Arc::new(c))).collect();
        LaidOut { rows: Arc::clone(rows), width, open: open.clone(), long: long.clone(), layout: Arc::new(layout), connectors }
    }

    /// Whether it is the layout of `rows`, `width` wide with `open` open.
    fn fits(&self, rows: &Arc<Rows>, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> bool {
        Arc::ptr_eq(&self.rows, rows) && self.width == width && self.open == *open && self.long == *long
    }
}
