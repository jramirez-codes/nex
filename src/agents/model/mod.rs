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
//! a poll knows of one, [`Probe`]), `tracker` (the [`Tracker`] and its [`Counts`]),
//! `traffic` (the messages between agents, [`Traffic`]), and here:
//! the [`Agent`] itself, where it runs and who started it, the keys cards go by, the shared
//! list ([`Agents`]), and what's on screen ([`Viewing`]).

mod kind;
mod probe;
mod tracker;
mod traffic;

use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use kind::{AgentKind, Status};
pub use probe::Probe;
pub use tracker::{Counts, Tracker};
pub use traffic::{Event, Tone, Traffic};

use crate::pane::PaneId;

/// Where an agent sits in a team: who started it (`nex-host spawn`, or a pipeline running
/// it as a stage), what for, and when, so a team's members keep the order they started in.
/// Agents on ssh hosts have one, and so does every sub-agent (one a Claude Code or Codex
/// agent runs inside its own process: the Task tool, a spawned thread).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Team {
    /// The card of the agent that started it.
    pub parent: Option<AgentKey>,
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
        lead: AgentKey,
        /// Its id within that agent (`nex_host::proto::SubAgent::id`).
        id: String,
        /// The pane showing it (its transcript's tab), if one is.
        pane: Option<PaneId>,
    },
    /// Held by this machine's `nex-host` daemon (a pipeline, or an agent it or `nex-host` started).
    Daemon { session: String, pane: Option<PaneId>, asleep: bool },
}

/// What an agent's card goes by. The agent in one of this machine's panes goes by that pane; one
/// on an ssh host, or a sub-agent, by a key of its own (the same every poll), which is never a
/// pane's.
///
/// Ordered panes, then sub-agents, then agents on ssh hosts, as the tagged ids were.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AgentKey {
    /// The agent in this pane.
    Pane(PaneId),
    /// A sub-agent (see [`sub_key`]).
    Sub(u64),
    /// An agent on an ssh host (see [`remote_key`]).
    Remote(u64),
    /// Not an agent: a row of an agent card's project-notes group (its Notes row, a note,
    /// `+ New note`), by a hash of the card and what it is. No pane or agent has it.
    Note(u64),
}

impl AgentKey {
    /// The pane, for an agent in one of this machine's panes.
    pub fn pane(self) -> Option<PaneId> {
        match self {
            AgentKey::Pane(p) => Some(p),
            AgentKey::Sub(_) | AgentKey::Remote(_) | AgentKey::Note(_) => None,
        }
    }
}

/// The host name this machine's daemon agents go by in keys: no ssh host's is empty.
pub const DAEMON_HOST: &str = "";

/// The key a remote agent's card goes by, the same for the same agent every poll.
pub fn remote_key(host: &str, session: &str) -> AgentKey {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (host, session).hash(&mut h);
    AgentKey::Remote(h.finish())
}

/// The key sub-agent `id` of the agent with card `lead` goes by, the same every poll.
pub fn sub_key(lead: AgentKey, id: &str) -> AgentKey {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (lead, id).hash(&mut h);
    AgentKey::Sub(h.finish())
}

pub(super) fn shown_pane(key: AgentKey, source: &Source) -> Option<PaneId> {
    match source {
        Source::Local => key.pane(),
        Source::Remote { pane, .. } | Source::Sub { pane, .. } | Source::Daemon { pane, .. } => *pane,
    }
}

/// An agent as the Agents pane shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    /// The key its card goes by.
    pub pane: AgentKey,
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
    /// When it last stopped working (finished its turn), else `since`. Unlike `since`, being
    /// looked at (Done turning Idle) doesn't move it: what a pipeline's stages are ranked by
    /// for which are still in review.
    pub finished: Instant,
    pub source: Source,
    pub team: Team,
}

impl Agent {
    /// The pane it's on, if one shows it (see [`Probe`]'s).
    pub fn shown_pane(&self) -> Option<PaneId> {
        shown_pane(self.pane, &self.source)
    }

    /// Whether it's asleep in its `nex-host` (see [`Source::Remote`]).
    pub fn asleep(&self) -> bool {
        matches!(self.source, Source::Remote { asleep: true, .. } | Source::Daemon { asleep: true, .. })
    }

    /// What its row calls it (and an agent's pipelines say they're from): its `name`, except
    /// while its title says a task, when `name` is that task (see [`Probe`]'s): then its
    /// session's name, else its folder, else its kind, so the task isn't said twice.
    pub fn label(&self) -> String {
        if self.kind == AgentKind::Pipeline || self.task.is_none() {
            return self.name.clone();
        }
        if let Some(s) = self.session.as_deref().filter(|s| !s.is_empty()) {
            return s.to_string();
        }
        self.cwd
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.kind.process().to_string())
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

/// The panes the Agents pane marks "Viewing": those of the tab on screen, the pinned ones
/// with them (on the Agents tab too). Every pane of a split counts; the one with focus is
/// the primary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Viewing {
    /// In the tab's layout order (only the focused one when it's zoomed).
    pub panes: Vec<PaneId>,
    /// The pane with focus (when that's the Agents pane itself, the one it was opened from).
    pub primary: Option<PaneId>,
    /// Those of `panes` that are pinned (they follow you from tab to tab).
    pub pinned: Vec<PaneId>,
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

    /// Whether `a` is on screen in a pinned pane.
    pub fn pinned(&self, a: &Agent) -> bool {
        a.shown_pane().is_some_and(|p| self.pinned.contains(&p))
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

/// How long after `d` has passed [`elapsed`] says something else: the next second under a
/// minute, the next minute under an hour, and so on.
pub fn elapsed_changes_in(d: Duration) -> Duration {
    let s = d.as_secs();
    let next = match s {
        0..5 => 5,
        5..60 => s + 1,
        60..3600 => (s / 60 + 1) * 60,
        3600..86400 => (s / 3600 + 1) * 3600,
        _ => (s / 86400 + 1) * 86400,
    };
    Duration::from_secs(next).saturating_sub(d)
}
