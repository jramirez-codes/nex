//! Which panes run an agent, and what each one is doing.
//!
//! Every process poll the app hands the [`Tracker`] one [`Probe`] per agent pane (what the
//! terminal knows about it, plus Claude Code's session file when there is one). The tracker
//! turns those into [`Agent`]s sorted for display, and remembers since when each has been
//! in its current state.
//!
//! The pane is drawn far more often than the agents change, so what a frame needs is made
//! when they do and shared after that: the list is [`Agents`] (each agent behind an `Arc`,
//! with a generation that changes only when the list does, for the view to cache on), and
//! the counts' wording is kept in a `Tally`.
//!
//! `kind` (what kind of agent, [`AgentKind`], and what it's doing, [`Status`]), `probe` (what
//! a poll knows of one, [`Probe`]), `tracker` (the [`Tracker`] and its [`Counts`]), and here:
//! the [`Agent`] itself, where it runs and who started it, the keys cards go by, the shared
//! list ([`Agents`]), and what's on screen ([`Viewing`]).

mod kind;
mod probe;
mod tracker;

use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use kind::{AgentKind, Status};
pub use probe::Probe;
pub use tracker::{Counts, Tracker};

use crate::pane::PaneId;

/// Where an agent sits in a team: who started it (`nex-host spawn`, or a pipeline running
/// it as a stage), what for, and when, so a team's members keep the order they started in.
/// Agents on ssh hosts have one, and so does every sub-agent (one a Claude Code or Codex
/// agent runs inside its own process: the Task tool, a spawned thread).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Team {
    /// The card of the agent that started it.
    pub parent: Option<PaneId>,
    /// Its role (`reviewer`) or pipeline stage (`build`).
    pub role: Option<String>,
    /// When it started (unix ms).
    pub started: u64,
    /// It's a sub-agent of `parent`, inside that agent's process: it has no pane, program
    /// or bell of its own (see [`Source::Sub`]).
    pub sub: bool,
}

/// Where an agent runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// In one of this machine's panes.
    Local,
    /// Held by `nex-host` on an ssh host (see `remote::host`): it keeps running when no pane
    /// shows it.
    Remote {
        /// The host's name (the card shows its folder instead).
        host: String,
        target: crate::remote::SshTarget,
        /// Its `nex-host` session id.
        session: String,
        /// The pane showing it right now, if one is.
        pane: Option<PaneId>,
        /// `nex-host` has put it to sleep (its program ended to save memory, until a pane
        /// or a message wakes it): it counts as idle, and is drawn dimmed.
        asleep: bool,
    },
    /// Inside another agent's process: a sub-agent (see [`Team::sub`]). It has no terminal
    /// of its own; its tab follows its transcript (`nex_host::transcript`).
    Sub {
        /// The card of the agent running it.
        lead: PaneId,
        /// Its id within that agent (`nex_host::proto::SubAgent::id`).
        id: String,
        /// The pane showing it (its transcript's tab), if one is.
        pane: Option<PaneId>,
    },
}

/// The key a remote agent's card goes by: never a real pane's id (those count up from 1),
/// and the same for the same agent every poll.
pub fn remote_key(host: &str, session: &str) -> PaneId {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (host, session).hash(&mut h);
    h.finish() | (1 << 63)
}

/// Whether `key` is a remote agent's (see [`remote_key`]) rather than a pane's.
pub fn is_remote_key(key: PaneId) -> bool {
    key & (1 << 63) != 0
}

/// Whether `key` is a sub-agent's (see [`sub_key`]).
pub fn is_sub_key(key: PaneId) -> bool {
    key & (1 << 62) != 0 && !is_remote_key(key)
}

/// The key sub-agent `id` of the agent with card `lead` goes by: never a pane's or a remote
/// agent's (see [`remote_key`]), and the same every poll.
pub fn sub_key(lead: PaneId, id: &str) -> PaneId {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (lead, id).hash(&mut h);
    (h.finish() & !(1 << 63)) | (1 << 62)
}

pub(super) fn shown_pane(key: PaneId, source: &Source) -> Option<PaneId> {
    match source {
        Source::Local => Some(key),
        Source::Remote { pane, .. } | Source::Sub { pane, .. } => *pane,
    }
}

/// An agent as the Agents pane shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub pane: PaneId,
    pub tab: Option<usize>,
    pub kind: AgentKind,
    pub name: String,
    /// What its terminal's title says it's doing, live (see [`Probe`]'s `task`); `None`
    /// while the title is only the program's name.
    pub task: Option<String>,
    /// The name its session goes by, when it has one (on an ssh host, `nex-host`'s: `build`,
    /// `build-2`).
    pub session: Option<String>,
    pub mark: Option<String>,
    pub cwd: Option<std::path::PathBuf>,
    pub status: Status,
    /// Since when it has been in `status`.
    pub since: Instant,
    pub source: Source,
    pub team: Team,
}

impl Agent {
    /// The pane it's on, if one shows it (see [`Probe`]'s).
    pub fn shown_pane(&self) -> Option<PaneId> {
        shown_pane(self.pane, &self.source)
    }

    /// Whether it's asleep on its ssh host (see [`Source::Remote`]).
    pub fn asleep(&self) -> bool {
        matches!(self.source, Source::Remote { asleep: true, .. })
    }

    /// Whether its app tile moves: a pipeline's does while it's running.
    pub fn tile_animates(&self) -> bool {
        tile_animates(self.kind, self.status)
    }

    /// Where its app tile's motion is at `time` (seconds), or `None` when the tile is still
    /// (see [`tile_phase`]).
    pub fn tile_phase(&self, animate: bool, time: f64) -> Option<f32> {
        tile_phase(self.kind, self.status, animate, time)
    }
}

/// Whether an agent of `kind` in `status` has a moving app tile: a pipeline that's running.
pub fn tile_animates(kind: AgentKind, status: Status) -> bool {
    kind == AgentKind::Pipeline && status == Status::Working
}

/// Where the app tile of an agent of `kind` in `status` is in its motion at `time` (seconds;
/// see [`icons::pipeline_phase`]), or `None` when it's still: it isn't a running pipeline, or
/// animations are off (`animate`).
///
/// [`icons::pipeline_phase`]: crate::ui::icons::pipeline_phase
pub fn tile_phase(kind: AgentKind, status: Status, animate: bool, time: f64) -> Option<f32> {
    (animate && tile_animates(kind, status)).then(|| crate::ui::icons::pipeline_phase(time))
}

/// The panes the Agents pane marks "Viewing": those of the tab on screen (on the Agents tab,
/// the terminals opened there, not the pinned pane). Every pane of a split counts; the one
/// with focus is the primary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Viewing {
    /// In the tab's layout order (only the focused one when it's zoomed).
    pub panes: Vec<PaneId>,
    /// The pane with focus (when that's the Agents pane itself, the one it was opened from).
    pub primary: Option<PaneId>,
}

/// How an agent is on screen: in the focused pane, or in another pane of the same tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Primary,
    Shared,
}

impl Viewing {
    /// Whether `a` is on screen, by the pane that shows it (a helper by its lead's; an agent
    /// on an ssh host by the pane attached to it, so a detached one never is).
    pub fn of(&self, a: &Agent) -> Option<Seen> {
        let pane = a.shown_pane()?;
        if self.primary == Some(pane) {
            Some(Seen::Primary)
        } else if self.panes.contains(&pane) {
            Some(Seen::Shared)
        } else {
            None
        }
    }
}

/// The agents as the [`Tracker`] sorted them, shared rather than copied: whoever draws them
/// holds the same `Arc`s. Reads as a slice of them.
#[derive(Clone, Debug, Default)]
pub struct Agents {
    list: Vec<Arc<Agent>>,
    generation: u64,
}

impl Agents {
    /// `agents` as a list of its own, with a generation no other list has.
    pub fn new(agents: Vec<Agent>) -> Agents {
        Agents { list: agents.into_iter().map(Arc::new).collect(), generation: next_generation() }
    }

    /// Which list this is: the same number as long as nothing in it changed, and a new one
    /// (never used before, by any list) when something did. What's worked out from the list
    /// is good until this changes.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

impl Deref for Agents {
    type Target = [Arc<Agent>];

    fn deref(&self) -> &[Arc<Agent>] {
        &self.list
    }
}

/// A generation no [`Agents`] has had (the empty default's is 0).
pub(super) fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A short elapsed time: "now", "45s", "12m", "3h", "2d".
pub fn elapsed(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..5 => "now".into(),
        5..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}
