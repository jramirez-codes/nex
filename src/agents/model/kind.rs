//! What kind of agent it is ([`AgentKind`]), and what it's doing ([`Status`]).

use nex_host::clis::Cli;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    /// One of the agent CLIs (`nex_host::clis`: Claude Code, Codex, Pi, OpenCode).
    Cli(Cli),
    /// `nex-host pipe` running a pipeline on an ssh host: its stages are its team.
    Pipeline,
}

impl AgentKind {
    /// Claude Code and Codex, for tests.
    #[cfg(test)]
    pub const CLAUDE: AgentKind = AgentKind::Cli(nex_host::clis::CLAUDE);
    #[cfg(test)]
    pub const CODEX: AgentKind = AgentKind::Cli(nex_host::clis::CODEX);

    /// The agent a foreground process is, from its name and command line.
    pub fn detect(process: &str, argv: &[String]) -> Option<AgentKind> {
        nex_host::clis::ALL.iter().find(|c| process == c.kind() || c.program_len(argv).is_some()).map(|c| AgentKind::Cli(*c))
    }

    /// The agent `nex-host` reports as `kind` (`claude`, `codex`, `pi`, `opencode`, `pipeline`);
    /// other programs it holds aren't agents.
    pub fn from_name(kind: &str) -> Option<AgentKind> {
        match kind {
            nex_host::proto::PIPELINE_KIND => Some(AgentKind::Pipeline),
            _ => nex_host::clis::by_kind(kind).map(AgentKind::Cli),
        }
    }

    /// Its CLI, unless it's a pipeline.
    pub fn cli(self) -> Option<Cli> {
        match self {
            AgentKind::Cli(c) => Some(c),
            AgentKind::Pipeline => None,
        }
    }

    /// The process name its app tile is drawn for (see `ui::icons::app_tile`).
    pub fn process(self) -> &'static str {
        match self {
            AgentKind::Cli(c) => c.kind(),
            AgentKind::Pipeline => crate::ui::icons::PIPELINE_PROCESS,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::Cli(c) => c.label(),
            AgentKind::Pipeline => "Pipeline",
        }
    }
}

/// What an agent is doing. Ordered by how much it wants the user: the list shows agents
/// that need you first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    NeedsYou,
    /// It stopped working and you haven't looked at its pane since (see [`Tracker`](crate::agents::model::Tracker)).
    Done,
    Working,
    Idle,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::NeedsYou, Status::Done, Status::Working, Status::Idle];

    pub fn label(self) -> &'static str {
        match self {
            Status::NeedsYou => "Needs you",
            Status::Done => "Done",
            Status::Working => "Working",
            Status::Idle => "Idle",
        }
    }

    /// What `nex-host` says an agent on an ssh host is doing, or `None` once its program
    /// has ended (it's no longer listed). One asleep is idle (it's drawn dimmed, see
    /// [`Agent::asleep`](crate::agents::model::Agent::asleep)).
    pub fn from_host(s: nex_host::proto::Status) -> Option<Status> {
        use nex_host::proto::Status as Host;
        match s {
            Host::NeedsYou => Some(Status::NeedsYou),
            Host::Working => Some(Status::Working),
            Host::Idle | Host::Sleeping => Some(Status::Idle),
            Host::Exited => None,
        }
    }
}
