//! The Agents pane and the agents it lists, in the whole app.
//!
//! - `pane`: the pane itself (opening, drawing, jumping, the Agents tab); start here.
//! - `viewing`: which agents are marked as being looked at.
//! - `ssh_hosts`: agents on ssh hosts.
//! - `local_daemon`: agents and pipelines of this machine's own `nex-host`.
//! - `sub_agents`: sub-agents, each in a tab of its own.
//! - `attention`: the attention dots, at rest and pulsing.
//! - `gone_agent`: a thin client's layout whose only agent was stopped meanwhile.
//! - `links`: `nex://agent/...` links.
//! - `selection`: selecting with the mouse over an agent that takes the mouse.

mod attention;
mod delete_and_spawn;
mod gone_agent;
mod links;
#[cfg(unix)]
mod local_daemon;
mod pane;
mod same_tab;
mod selection;
mod ssh_hosts;
mod sub_agents;
mod viewing;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKey, AgentKind, Probe, Source};
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::config::Config;

/// A local agent of `kind` in `pane` on tab `tab`, its session saying `status`, quiet for the
/// last 30 seconds.
pub(super) fn probe(pane: u64, tab: Option<usize>, kind: AgentKind, status: &str) -> Probe {
    let now = Instant::now();
    Probe {
        pane: AgentKey::Pane(pane),
        tab,
        kind,
        title: "Refactor the session reader".into(),
        mark: Some("✳".into()),
        cwd: Some(PathBuf::from("/home/u/code/nex")),
        session_name: None,
        session_status: Some(status.into()),
        attention: false,
        last_output: now - Duration::from_secs(30),
        last_input: now - Duration::from_secs(30),
        source: Source::Local,
        reported: None,
        team: Default::default(),
    }
}

/// An app whose shell has an Agents pane opened beside it, as Ctrl+Shift+A does.
pub(super) fn shell_with_agents_pane() -> TestApp {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    h
}
