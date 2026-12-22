//! What counts as an agent, how its status is read, and how the list is ordered. The helpers
//! several files share are here:
//!
//! - `status`: recognising agents, their status, done until looked at.
//! - `list`: names, sorting, counts, elapsed times, the kept list, viewing.
//! - `agent_keys`: `AgentKey`'s identity and order.
//! - `keyboard`: keys through the rows, delete and space.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};

use super::model::{AgentKey, AgentKind, Counts, Probe, Source, Status, Team, Tracker, elapsed, remote_key, sub_key};
use super::{AgentsPane, Target};

mod agent_keys;
mod keyboard;
mod list;
mod status;

fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| s.to_string()).collect()
}

fn key(n: u64) -> AgentKey {
    AgentKey::Pane(n)
}

fn probe(pane: u64, tab: usize, kind: AgentKind, at: Instant) -> Probe {
    Probe {
        pane: key(pane),
        tab: Some(tab),
        kind,
        title: String::new(),
        mark: None,
        cwd: Some(PathBuf::from("/home/u/code/nex")),
        session_name: None,
        session_status: None,
        attention: false,
        last_output: at - Duration::from_secs(60),
        last_input: at - Duration::from_secs(60),
        source: Source::Local,
        reported: None,
        team: Team::default(),
    }
}

fn remote(host: &str, session: &str, status: Status, at: Instant) -> Probe {
    let target = crate::remote::SshTarget { opts: vec![], destination: host.into() };
    Probe {
        pane: remote_key(host, session),
        tab: None,
        reported: Some(status),
        source: Source::Remote { host: host.into(), target, session: session.into(), pane: None, asleep: false },
        ..probe(0, 0, AgentKind::CLAUDE, at)
    }
}

fn claude(pane: u64, status: &str, at: Instant) -> Probe {
    Probe { session_status: Some(status.into()), ..probe(pane, 0, AgentKind::CLAUDE, at) }
}

fn status_of(t: &Tracker, pane: AgentKey) -> Status {
    t.agents().iter().find(|a| a.pane == pane).unwrap().status
}
