//! The agents a `nex-host` keeps, as the Agents pane's probes: those on the watched ssh
//! hosts, and those of this machine's own daemon. Both list a snapshot's sessions the same
//! way ([`App::session_probes`]). Sub-agents' cards are made here too.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use nex_host::proto::{Session, SubAgent};

use crate::agents::model::{AgentKey, AgentKind, DAEMON_HOST, Probe, Source, Status, Team, remote_key, sub_key};
use crate::pane::PaneId;
use crate::ui::icons;

use crate::app::App;

/// The `nex-host` session each pane of this window shows: the pane, its tab, and whether it
/// rang.
type Shown = HashMap<String, (PaneId, Option<usize>, bool)>;

impl App {
    /// The agents `nex-host` reports on the watched hosts, each once (two panes may reach
    /// one host under different names), with the pane showing it, if one is (`showing`).
    pub(super) fn remote_probes(&self, showing: &Shown, now: Instant) -> Vec<Probe> {
        let mut probes = Vec::new();
        let mut listed = HashSet::new();
        self.ssh.remote_hosts.for_each_snapshot(|target, snap| {
            let host = target.host();
            let sessions = snap.sessions.iter().filter(|s| !listed.contains(&(host.to_string(), s.id.clone())));
            let cwd = |dir: &str| Some(PathBuf::from(home_relative(dir, snap.home.as_deref())));
            let source =
                |s: &Session, pane, asleep| Source::Remote { host: host.to_string(), target: target.clone(), session: s.id.clone(), pane, asleep };
            self.session_probes(&mut probes, host, sessions, showing, now, cwd, source);
            listed.extend(snap.sessions.iter().map(|s| (host.to_string(), s.id.clone())));
        });
        probes
    }

    /// The agents and pipelines of this machine's `nex-host`, with the local pane showing
    /// each, if one is (`attached`).
    pub(super) fn daemon_probes(&self, attached: &Shown, now: Instant) -> Vec<Probe> {
        let mut probes = Vec::new();
        self.ssh.remote_hosts.with_local_snapshot(|snap| {
            let cwd = |dir: &str| (!dir.is_empty()).then(|| PathBuf::from(dir));
            let source = |s: &Session, pane, asleep| Source::Daemon { session: s.id.clone(), pane, asleep };
            self.session_probes(&mut probes, DAEMON_HOST, snap.sessions.iter(), attached, now, cwd, source);
        });
        probes
    }

    /// Add to `probes` the cards of `sessions`, listed by the `nex-host` that goes by `host`
    /// in keys, and of their sub-agents. `cwd` reads a session's folder, `source` says where
    /// its agent runs, given the pane showing it and whether it's asleep.
    #[allow(clippy::too_many_arguments)]
    fn session_probes<'a>(
        &self,
        probes: &mut Vec<Probe>,
        host: &str,
        sessions: impl Iterator<Item = &'a Session>,
        showing: &Shown,
        now: Instant,
        cwd: impl Fn(&str) -> Option<PathBuf>,
        source: impl Fn(&Session, Option<PaneId>, bool) -> Source,
    ) {
        for s in sessions {
            let Some(kind) = AgentKind::from_name(s.agent_kind()) else { continue };
            // One whose program ended has nothing left to show or attach to.
            let Some(status) = Status::from_host(s.status) else { continue };
            let shown = showing.get(&s.id).copied();
            let title = s.title.clone().unwrap_or_default();
            let (mark, rest) = icons::title_mark(kind.process(), &title);
            let key: AgentKey = remote_key(host, &s.id);
            let lead = Probe {
                pane: key,
                tab: shown.and_then(|(_, tab, _)| tab),
                kind,
                title: rest.to_string(),
                mark: mark.map(str::to_string),
                cwd: cwd(&s.cwd),
                session_name: Some(s.name.clone()),
                session_status: None,
                attention: shown.is_some_and(|(_, _, attention)| attention),
                last_output: now,
                last_input: now,
                source: source(s, shown.map(|(p, _, _)| p), s.status == nex_host::proto::Status::Sleeping),
                reported: Some(status),
                team: Team { parent: s.parent.as_deref().map(|p| remote_key(host, p)), role: s.role.clone(), started: s.started, sub: false },
            };
            probes.extend(self.sub_probes(&lead, &s.subagents));
            probes.push(lead);
        }
    }

    /// The cards of the sub-agents `lead` is running (see `nex_host::subagents`), each with
    /// the tab following it, if one is open.
    pub(super) fn sub_probes(&self, lead: &Probe, subs: &[SubAgent]) -> Vec<Probe> {
        subs.iter()
            .map(|sa| {
                let key = sub_key(lead.pane, &sa.id);
                let pane = self.agents.sub_views.get(&key).copied().filter(|p| self.panes.is_terminal(*p));
                let tab = pane.and_then(|p| self.tabs.iter().position(|t| t.contains(p)));
                Probe {
                    pane: key,
                    tab,
                    kind: lead.kind,
                    title: sa.name.clone(),
                    mark: None,
                    cwd: lead.cwd.clone(),
                    session_name: None,
                    session_status: None,
                    attention: false,
                    last_output: lead.last_output,
                    last_input: lead.last_input,
                    source: Source::Sub { lead: lead.pane, id: sa.id.clone(), pane },
                    reported: Some(if sa.done { Status::Done } else { Status::Working }),
                    team: Team { parent: Some(lead.pane), role: sa.role.clone(), started: sa.started, sub: true },
                }
            })
            .collect()
    }
}

/// `dir` on a host whose home is `home`, as `~/…` when it's in there.
fn home_relative(dir: &str, home: Option<&str>) -> String {
    match home.filter(|h| h.len() > 1).and_then(|h| dir.strip_prefix(h)) {
        Some("") => "~".into(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => dir.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::home_relative;

    #[test]
    fn remote_folders_read_from_the_remote_home() {
        assert_eq!(home_relative("/home/me/code/nex", Some("/home/me")), "~/code/nex");
        assert_eq!(home_relative("/home/me", Some("/home/me")), "~");
        assert_eq!(home_relative("/home/media", Some("/home/me")), "/home/media");
        assert_eq!(home_relative("/srv/app", None), "/srv/app");
    }
}
