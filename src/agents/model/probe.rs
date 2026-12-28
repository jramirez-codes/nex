//! What the app knows about one agent pane at a poll ([`Probe`]).

use std::path::PathBuf;
use std::time::Instant;

use crate::agents::model::{AgentKey, AgentKind, Source, Status, Team, shown_pane};
use crate::pane::PaneId;

/// What the app knows about one agent pane at a poll.
#[derive(Clone, Debug)]
pub struct Probe {
    /// The key its card goes by.
    pub pane: AgentKey,
    /// Position of its tab in the tab strip (0-based); `None` in the Agents / Files tab.
    pub tab: Option<usize>,
    pub kind: AgentKind,
    /// The pane's title without its leading icon (Claude Code puts the task there).
    pub title: String,
    /// The icon leading the title (Claude Code's ✳, or a spinner frame while it works).
    pub mark: Option<String>,
    pub cwd: Option<PathBuf>,
    /// The session file's `name` and `status` (Claude Code only).
    pub session_name: Option<String>,
    pub session_status: Option<String>,
    /// The program rang the bell or sent a notification the user hasn't seen.
    pub attention: bool,
    pub last_output: Instant,
    pub last_input: Instant,
    pub source: Source,
    /// What it's doing, when someone already worked it out (`nex-host` for remote agents).
    pub reported: Option<Status>,
    pub team: Team,
}

impl Probe {
    /// The best guess at what it's doing: what nex-host already worked out, else
    /// `nex_host::proto::status`, the rule nex-host uses for remote agents, so there is
    /// nothing to keep in step.
    pub fn status(&self, now: Instant) -> Status {
        if let Some(s) = self.reported {
            // A bell the pane showing it heard counts too.
            return if self.attention { Status::NeedsYou } else { s };
        }
        use nex_host::proto::{self, Status as Host};
        let reported = self.session_status.as_deref().and_then(Host::from_claude);
        let mark = self.kind.cli().zip(self.mark.as_deref()).and_then(|(cli, m)| cli.title_status(m));
        // The rule counts in ms on one clock: put `now` at the top of u64 and each instant that
        // long before it.
        let at = |t: Instant| u64::MAX - now.saturating_duration_since(t).as_millis() as u64;
        let s = proto::status(reported, self.attention, mark, at(self.last_output), at(self.last_input), u64::MAX);
        Status::from_host(s).unwrap_or(Status::Idle)
    }

    /// The pane it's on, if one shows it: its own, or for an agent on an ssh host, the pane
    /// attached to it.
    pub(super) fn shown_pane(&self) -> Option<PaneId> {
        shown_pane(self.pane, &self.source)
    }

    /// What its title says it's doing right now, unless the title is only the program's
    /// name. A pipeline's is how its run stands (`nex_host::proto::pipeline_title`).
    pub(super) fn task(&self) -> Option<&str> {
        let title = self.kind.cli().map_or(self.title.as_str(), |c| c.title_task(&self.title)).trim();
        let generic = title.is_empty() || title.eq_ignore_ascii_case(self.kind.label()) || title.eq_ignore_ascii_case(self.kind.process());
        (!generic).then_some(title)
    }

    /// What to call it: the task in its title, else its session's name, else its folder. A
    /// pipeline keeps its name: its title changes with every report.
    pub(super) fn name(&self) -> String {
        if self.kind != AgentKind::Pipeline
            && let Some(task) = self.task()
        {
            return task.to_string();
        }
        if let Some(n) = &self.session_name {
            return n.clone();
        }
        self.cwd.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.kind.label().to_string())
    }
}
