//! Agents panes in the workspace: finding every agent (each process poll), in this
//! machine's panes and on the ssh hosts they connect to, opening and closing Agents panes
//! and the Agents tab, and jumping to an agent (or opening a pane on one). A sub-agent has
//! no terminal: its tab runs a follower of its transcript (`nex_host::transcript`), here for
//! an agent in a local pane, over ssh (`nex-host subagent`) for one on a host. The files of
//! agents in local panes are read on a background job ([`LocalReads`]).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use nex_host::clis::Cli;
use nex_host::proto::{Claude, SubAgent};

use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, Team, Viewing, remote_key, sub_key};
use crate::agents::{AgentsPane, local};
use crate::jobs::Job;
use crate::pane::{Axis, PaneId, PaneKind};
use crate::remote::SshTarget;
use crate::ui::icons;

use crate::app::App;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tab::Tab;

/// What [`App::scan_panes`] found in this machine's panes.
#[derive(Default)]
struct LocalScan {
    /// The agents running in panes here.
    probes: Vec<Probe>,
    /// The hosts ssh panes connect to.
    hosts: HashSet<SshTarget>,
    /// The `nex-host` session each ssh pane shows: the pane, its tab, and whether it rang.
    showing: HashMap<String, (PaneId, Option<usize>, bool)>,
    /// Each local agent found, as [`LocalReads::request`] wants it: pid, CLI and folder.
    wanted: Vec<(u32, Cli, Option<PathBuf>)>,
}

/// What the files of the agents running in this machine's panes say (their session file,
/// their sub-agents), read on a background job each process poll; the scan uses the last
/// answer, so the UI thread never reads them.
pub(in crate::app) struct LocalReads {
    job: Job<HashMap<(u32, Cli), LocalRead>>,
    last: HashMap<(u32, Cli), LocalRead>,
    /// The agents asked for most recently, answered or not.
    wanted: Vec<(u32, Cli)>,
    wake: egui::Context,
}

/// What one local agent's files say.
#[derive(Clone, Default)]
struct LocalRead {
    session: Option<Claude>,
    subagents: Vec<SubAgent>,
}

impl LocalReads {
    pub(in crate::app) fn new(wake: egui::Context) -> Self {
        LocalReads { job: Job::new(), last: HashMap::new(), wanted: Vec::new(), wake }
    }

    /// Take the job's answer if one came in: true when it did (the agents are worth
    /// tracking again now rather than at the next poll).
    pub(in crate::app) fn take_answer(&mut self) -> bool {
        let Some(answer) = self.job.poll() else { return false };
        self.last = answer;
        true
    }

    /// Ask again for `wanted` (each local agent: its pid, CLI and folder), unless a job is
    /// already on its way.
    fn request(&mut self, wanted: Vec<(u32, Cli, Option<PathBuf>)>) {
        self.wanted = wanted.iter().map(|(pid, cli, _)| (*pid, *cli)).collect();
        if wanted.is_empty() {
            self.last.clear();
            return;
        }
        if self.job.running() {
            return;
        }
        self.job.start("nex-agent-files", self.wake.clone(), move || {
            wanted
                .into_iter()
                .map(|(pid, cli, cwd)| {
                    let session = local::session(cli, pid);
                    let subagents = local::subagents(cli, pid, cwd.as_deref(), session.as_ref());
                    ((pid, cli), LocalRead { session, subagents })
                })
                .collect()
        });
    }

    /// Whether every agent asked for most recently has an answer. Until then the list shows
    /// them without what their files say (a Claude Code agent asking you something looks idle).
    pub(in crate::app) fn caught_up(&self) -> bool {
        self.wanted.iter().all(|key| self.last.contains_key(key))
    }

    fn get(&self, pid: u32, cli: Cli) -> Option<&LocalRead> {
        self.last.get(&(pid, cli))
    }
}

impl App {
    /// Re-read what every agent is doing: those running in panes here, and those `nex-host`
    /// keeps on the ssh hosts panes connect to (see `ssh/hosts.rs`). Run with the process
    /// poll, and only while something shows it (an Agents pane, or the title bar's label) or
    /// `system-notifications` wants to hear about it. The files of agents in local panes are
    /// read on a background job, asked for again here.
    pub(in crate::app) fn track_agents(&mut self) {
        let wanted = self.update_agents();
        self.local_reads.request(wanted);
    }

    /// Track the agents again with the local files' answer that just came in, without asking
    /// for them again (that waits for the next process poll).
    pub(in crate::app) fn retrack_agents(&mut self) {
        self.update_agents();
    }

    /// Update what every agent is doing from the local files' last answer, and return the
    /// local agents whose files to read (none while nothing shows or wants them).
    fn update_agents(&mut self) -> Vec<(u32, Cli, Option<PathBuf>)> {
        self.local_reads.take_answer();
        if !self.panes.has(PaneKind::Agents) && !self.shows_agents_label() && !self.cfg.system_notifications {
            return Vec::new();
        }
        let now = Instant::now();
        // A sub-agent's tab that was closed shows nothing any more.
        let panes = &self.panes;
        self.sub_views.retain(|_, p| panes.is_terminal(*p));
        let LocalScan { mut probes, hosts, showing, wanted } = self.scan_panes();
        self.ssh.remote_hosts.sync(&hosts, self.connect.host.as_ref(), self.cfg.ssh_agents);
        self.offer_shim(&hosts);
        self.offer_sharing(&hosts);
        self.ssh.agent_notes = self.host_notes();
        probes.extend(self.remote_probes(&showing, now));
        self.agent_tracker.update(probes, now);
        wanted
    }

    /// Every pane once, in tab order (the sticky pane is in every tab: its first one): the
    /// agents running in them, the hosts ssh panes connect to, and which remote agent each
    /// of those shows.
    fn scan_panes(&self) -> LocalScan {
        let mut seen = HashSet::new();
        let mut scan = LocalScan::default();
        let tabs = self.tabs.iter().enumerate().map(|(i, t)| (Some(i), t)).chain(self.home_tab.iter().map(|t| (None, t)));
        for (index, tab) in tabs {
            for id in tab.root.iter() {
                if !seen.insert(id) {
                    continue;
                }
                let Some(t) = self.panes.terminal(id) else { continue };
                // A pane on the host the window is connected to itself: the session it shows.
                if let Some(remote) = &t.remote {
                    if let Some(session) = remote.session.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                        scan.showing.entry(session).or_insert((id, index, t.attention));
                    }
                    continue;
                }
                if let Some(target) = t.last_ssh_target() {
                    scan.hosts.insert(target.normalized());
                    if let Some(session) = t.remote_agent() {
                        scan.showing.entry(session).or_insert((id, index, t.attention));
                    }
                    continue;
                }
                let Some((pid, argv)) = t.foreground_job() else { continue };
                let Some(kind) = AgentKind::detect(&t.process, argv) else { continue };
                let Some(cli) = kind.cli() else { continue };
                scan.wanted.push((pid, cli, t.cwd.clone()));
                let read = self.local_reads.get(pid, cli);
                let session = read.and_then(|r| r.session.clone()).unwrap_or_default();
                let subagents = read.map_or(&[][..], |r| &r.subagents);
                let title = t.title();
                let (mark, rest) = icons::title_mark(&t.process, title);
                let lead = Probe {
                    pane: AgentKey::Pane(id),
                    tab: index,
                    kind,
                    title: rest.to_string(),
                    mark: mark.map(str::to_string),
                    cwd: t.cwd.clone(),
                    session_name: session.name,
                    session_status: session.status,
                    attention: t.attention,
                    last_output: t.last_output,
                    last_input: t.last_input,
                    source: Source::Local,
                    reported: None,
                    team: Team::default(),
                };
                scan.probes.extend(self.sub_probes(&lead, subagents));
                scan.probes.push(lead);
            }
        }
        scan
    }

    /// The agents `nex-host` reports on the watched hosts, each once (two panes may reach
    /// one host under different names), with the pane showing it, if one is (`showing`).
    fn remote_probes(&self, showing: &HashMap<String, (PaneId, Option<usize>, bool)>, now: Instant) -> Vec<Probe> {
        let mut probes = Vec::new();
        let mut listed = HashSet::new();
        for (target, snap) in self.ssh.remote_hosts.snapshots() {
            let host = target.host().to_string();
            for s in &snap.sessions {
                let Some(kind) = AgentKind::from_name(s.agent_kind()) else { continue };
                // One whose program ended has nothing left to show or attach to.
                let Some(status) = Status::from_host(s.status) else { continue };
                if !listed.insert((host.clone(), s.id.clone())) {
                    continue;
                }
                let shown = showing.get(&s.id).copied();
                let title = s.title.clone().unwrap_or_default();
                let (mark, rest) = icons::title_mark(kind.process(), &title);
                let lead = Probe {
                    pane: remote_key(&host, &s.id),
                    tab: shown.and_then(|(_, tab, _)| tab),
                    kind,
                    title: rest.to_string(),
                    mark: mark.map(str::to_string),
                    cwd: Some(PathBuf::from(home_relative(&s.cwd, snap.home.as_deref()))),
                    session_name: Some(s.name.clone()),
                    session_status: None,
                    attention: shown.is_some_and(|(_, _, attention)| attention),
                    last_output: now,
                    last_input: now,
                    source: Source::Remote {
                        host: host.clone(),
                        target: target.clone(),
                        session: s.id.clone(),
                        pane: shown.map(|(p, _, _)| p),
                        asleep: s.status == nex_host::proto::Status::Sleeping,
                    },
                    reported: Some(status),
                    team: Team { parent: s.parent.as_deref().map(|p| remote_key(&host, p)), role: s.role.clone(), started: s.started, sub: false },
                };
                probes.extend(self.sub_probes(&lead, &s.subagents));
                probes.push(lead);
            }
        }
        probes
    }

    /// Whether the title bar (or sidebar) label is the Agents one this frame: it is unless
    /// the special tab is showing a file explorer (opened with `--explorer` or a folder).
    pub(in crate::app) fn shows_agents_label(&self) -> bool {
        !self.home_is_files()
    }

    /// Whether the special tab holds a file explorer rather than an Agents pane.
    pub(in crate::app) fn home_is_files(&self) -> bool {
        let has = |t: &Tab, kind| t.root.iter().any(|id| self.pane_kind(id) == Some(kind));
        self.home_tab.as_ref().is_some_and(|t| has(t, PaneKind::Explorer) && !has(t, PaneKind::Agents))
    }

    /// Whether the special tab is worth keeping the window open for once the terminal tabs
    /// are gone: it has a terminal or a file explorer (an Agents pane alone has nothing
    /// left to watch).
    pub(in crate::app) fn home_keeps_window(&self) -> bool {
        self.home_tab.as_ref().is_some_and(|t| t.root.iter().any(|id| matches!(self.pane_kind(id), Some(PaneKind::Terminal | PaneKind::Explorer))))
    }

    /// What the Agents pane `id` marks "Viewing": the terminals of the tab on screen (only
    /// the focused one while it's zoomed). The focused pane is the primary; when that's the
    /// Agents pane itself, the pane it was opened from, else the tab's last focused terminal.
    ///
    /// On the Agents tab that's the terminals opened there, never the terminal tab you go
    /// back to (it isn't on screen), nor the pinned (sticky) pane: it is only there because
    /// it's pinned beside the Agents pane.
    pub(in crate::app) fn viewing(&self, id: PaneId) -> Viewing {
        let Some(tab) = self.cur_tab() else { return Viewing::default() };
        let marked = |p: &PaneId| self.panes.is_terminal(*p) && !(self.home_active && self.is_sticky(*p));
        let mut panes = if tab.zoomed { vec![tab.focused] } else { tab.root.panes() };
        panes.retain(marked);
        let primary = if tab.focused == id {
            self.panes.agents(id).and_then(|a| a.origin).filter(|o| tab.contains(*o)).or(tab.last_terminal)
        } else {
            Some(tab.focused)
        };
        Viewing { panes, primary: primary.filter(marked) }
    }

    /// Ctrl+Shift+A: close the shown tab's Agents pane if it has one (focus goes back to the
    /// pane it was opened from), else split one off the focused pane.
    pub(in crate::app) fn toggle_agents(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.cur_tab() else { return };
        if let Some((id, origin)) = tab.root.iter().find_map(|id| Some((id, self.panes.agents(id)?.origin))) {
            self.close_pane(ctx, id);
            if let Some(origin) = origin
                && let Some(tab) = self.tab_with(origin)
            {
                tab.focused = origin;
            }
            return;
        }
        let Some(from) = self.focused_pane() else { return };
        self.split_agents(ctx, from, Axis::Horizontal);
    }

    /// Split an Agents pane off `target`.
    pub(in crate::app) fn split_agents(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis) {
        let mut a = AgentsPane::new();
        a.origin = Some(target);
        let new = self.add_pane(Pane::Agents(a), None);
        self.track_agents();
        self.attach_split(ctx, target, axis, new);
    }

    /// The title bar's Agents label: show the special tab (opening it on an Agents pane the
    /// first time: the pinned one if that's an Agents pane, else a new one), or from it, go
    /// back to the terminal tab that was showing.
    pub(in crate::app) fn toggle_agents_tab(&mut self) {
        if self.home_active {
            if !self.tabs.is_empty() {
                self.home_active = false;
            }
            return;
        }
        if self.home_tab.is_none() {
            let tab = match self.sticky.iter().copied().find(|&id| self.panes.agents(id).is_some()) {
                // The pinned Agents pane already shows every agent: a second one would repeat it.
                Some(pinned) => self.with_sticky(Tab::new(pinned, pinned)),
                None => {
                    let id = self.add_pane(Pane::Agents(AgentsPane::new()), None);
                    self.with_sticky(Tab::new(id, id))
                }
            };
            self.home_tab = Some(tab);
            self.track_agents();
        }
        self.home_active = true;
    }

    /// The status of the pipeline terminal pane `id` shows, if it shows one (`nex-host pipe`
    /// on an ssh host, attached to from that pane), as its card says: its tab gets the
    /// pipeline's tile.
    pub(in crate::app) fn pane_pipeline(&self, id: PaneId) -> Option<Status> {
        let tracker = &self.agent_tracker;
        tracker.agents().iter().filter(|a| a.kind == AgentKind::Pipeline && a.shown_pane() == Some(id)).find_map(|a| tracker.pipeline_status(a.pane))
    }

    /// Whether terminal pane `id` runs an agent: an agent CLI in the foreground, or `ssh`
    /// showing one `nex-host` keeps. Read every frame, from what the last process poll found.
    pub(in crate::app) fn is_agent_pane(&self, id: PaneId) -> bool {
        let Some(t) = self.panes.terminal(id) else { return false };
        t.foreground_job().is_some_and(|(_, argv)| AgentKind::detect(&t.process, argv).is_some()) || t.remote_agent().is_some()
    }

    /// Show the agent behind card `key`: jump to its pane, or, for an agent on an ssh host
    /// that no pane shows, open a tab attached to it. A sub-agent's is the tab following its
    /// transcript: the one already open on it, else a new one.
    pub(in crate::app) fn focus_agent(&mut self, ctx: &egui::Context, key: AgentKey) {
        if let AgentKey::Pane(p) = key {
            self.focus_pane(p);
            return;
        }
        let Some(agent) = self.agent_tracker.agents().iter().find(|a| a.pane == key) else { return };
        if let Source::Sub { lead, id, .. } = agent.source.clone() {
            return self.open_sub_agent(ctx, key, lead, &id);
        }
        let Source::Remote { target, session, pane, .. } = agent.source.clone() else { return };
        match pane {
            Some(p) => self.focus_pane(p),
            None if self.connect.active => {
                // On the host the window is connected to: a pane attached to the session,
                // which closing only detaches.
                self.launch.attach_next = Some(session);
                self.new_tab(ctx, None, None);
                self.launch.attach_next = None;
                self.track_agents();
            }
            None => {
                self.new_tab(ctx, None, Some(target.attach_command(&session)));
                self.track_agents();
            }
        }
    }

    /// Show sub-agent `id` (card `key`) of the agent with card `lead`: focus the tab already
    /// following it, else open one, like a pipeline stage's: a terminal tab, closing which
    /// only closes the view. Should none open, its agent's pane is shown instead.
    fn open_sub_agent(&mut self, ctx: &egui::Context, key: AgentKey, lead: AgentKey, id: &str) {
        if let Some(&p) = self.sub_views.get(&key)
            && self.panes.is_terminal(p)
        {
            self.focus_pane(p);
            return;
        }
        let Some(lead_agent) = self.agent_tracker.agents().iter().find(|a| a.pane == lead).cloned() else { return };
        let before = self.focused_pane();
        let opened_tabs = self.tabs.len();
        match &lead_agent.source {
            Source::Remote { session, .. } if self.connect.active => {
                self.launch.launch_next = Some(vec!["sh".into(), "-c".into(), crate::remote::subagent_script(session, id)]);
                self.new_tab(ctx, None, None);
                self.launch.launch_next = None;
            }
            Source::Remote { target, session, .. } => {
                self.new_tab(ctx, None, Some(target.subagent_command(session, id)));
            }
            Source::Local => {
                let Some(command) = lead.pane().and_then(|p| self.local_follower(p, id)) else { return self.focus_agent(ctx, lead) };
                self.new_tab(ctx, lead_agent.cwd.clone(), Some(command));
            }
            Source::Sub { .. } => return self.focus_agent(ctx, lead),
        }
        let opened = (self.tabs.len() > opened_tabs).then(|| self.focused_pane()).flatten().filter(|p| Some(*p) != before);
        match opened {
            Some(p) => {
                // Titled with its task: the follower sets the terminal's title to it.
                self.sub_views.insert(key, p);
                self.track_agents();
            }
            // No pane could be started: its agent's, rather than nothing.
            None => self.focus_agent(ctx, lead),
        }
    }

    /// The command for a tab following sub-agent `id` of the agent in local pane `lead`:
    /// this program's hidden `--follow-subagent`, with the transcript's path (empty when it
    /// can't be found: the tab says so).
    fn local_follower(&self, lead: PaneId, id: &str) -> Option<Vec<String>> {
        let t = self.panes.terminal(lead)?;
        let path = t
            .foreground_job()
            .and_then(|(pid, argv)| local::subagent_transcript(AgentKind::detect(&t.process, argv)?.cli()?, pid, t.cwd.as_deref(), id));
        follower_command(&path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
    }

    /// The cards of the sub-agents `lead` is running (see `nex_host::subagents`), each with
    /// the tab following it, if one is open.
    fn sub_probes(&self, lead: &Probe, subs: &[nex_host::proto::SubAgent]) -> Vec<Probe> {
        subs.iter()
            .map(|sa| {
                let key = sub_key(lead.pane, &sa.id);
                let pane = self.sub_views.get(&key).copied().filter(|p| self.panes.is_terminal(*p));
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

    /// `Delete` on card `key`, for an agent on an ssh host: ask before stopping it.
    pub(in crate::app) fn dismiss_agent(&mut self, key: AgentKey) {
        let Some(agent) = self.agent_tracker.agents().iter().find(|a| a.pane == key) else { return };
        let Source::Remote { target, session, .. } = agent.source.clone() else { return };
        let what = format!("{} \u{00b7} {}", agent.kind.label(), agent.name);
        self.confirm_stop(target, session, what);
    }

    /// What the toast says when pane `id` closes while it shows an agent on an ssh host: it
    /// keeps running there.
    pub(in crate::app) fn detach_notice(&self, id: PaneId) -> Option<String> {
        let t = self.panes.terminal(id)?;
        let (host, session) = match &t.remote {
            Some(remote) if remote.keep => {
                let session = remote.session.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
                (crate::app::ssh::hosts::direct_target(&remote.host).host().to_string(), session)
            }
            Some(_) => return None,
            None => (t.last_ssh_target()?.host().to_string(), t.remote_agent()?),
        };
        let agent = self.agent_tracker.agents().iter().find(|a| a.pane == remote_key(&host, &session));
        let what = agent.map_or("The agent", |a| a.kind.label());
        Some(format!("{what} keeps running on {host} \u{00b7} reopen it from Agents"))
    }

    /// Show pane `pane`: its tab, focused.
    fn focus_pane(&mut self, pane: PaneId) {
        if let Some(i) = self.tabs.iter().position(|t| t.contains(pane)) {
            // The sticky pane is in every tab: stay on the shown one if it can.
            if !self.cur_tab().is_some_and(|t| t.contains(pane)) {
                self.show_tab(i);
            }
        } else if self.home_tab.as_ref().is_some_and(|t| t.contains(pane)) {
            self.home_active = true;
        } else {
            return;
        }
        if let Some(tab) = self.cur_tab_mut() {
            tab.focused = pane;
            tab.zoomed = false;
        }
    }
}

/// This program, following the transcript at `path` (see `cli::Args::follow_subagent`).
#[cfg(not(test))]
fn follower_command(path: &str) -> Option<Vec<String>> {
    let exe = std::env::current_exe().ok()?;
    Some(vec![exe.to_string_lossy().into_owned(), format!("--follow-subagent={path}")])
}

/// The test binary isn't nex: a stand-in that keeps the tab open as the follower would.
#[cfg(test)]
fn follower_command(path: &str) -> Option<Vec<String>> {
    Some(vec!["sh".into(), "-c".into(), "sleep 5".into(), format!("--follow-subagent={path}")])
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
    use std::time::{Duration, Instant};

    use super::{LocalReads, home_relative};
    use crate::agents::local;

    fn claude() -> nex_host::clis::Cli {
        nex_host::clis::detect(&["claude".to_string()]).unwrap()
    }

    /// Poll for an answer, as frames would.
    fn wait(reads: &mut LocalReads) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !reads.take_answer() {
            assert!(Instant::now() < deadline, "the job never finished");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn local_reads_deliver_on_the_job() {
        let cli = claude();
        let mut reads = LocalReads::new(egui::Context::default());
        reads.request(Vec::new());
        assert!(!reads.job.running());
        assert!(reads.get(u32::MAX, cli).is_none());
        reads.request(vec![(u32::MAX, cli, None)]);
        wait(&mut reads);
        let read = reads.get(u32::MAX, cli).unwrap();
        assert!(read.session.is_none());
        assert!(read.subagents.is_empty());
        reads.request(Vec::new());
        assert!(reads.get(u32::MAX, cli).is_none(), "no agents left: the last answer goes");
    }

    #[test]
    fn caught_up_once_every_agent_asked_for_has_an_answer() {
        let cli = claude();
        let mut reads = LocalReads::new(egui::Context::default());
        assert!(reads.caught_up(), "nothing asked for");
        reads.request(vec![(u32::MAX, cli, None)]);
        assert!(!reads.caught_up(), "asked, not answered");
        wait(&mut reads);
        assert!(reads.caught_up());
        // A new agent alongside: not caught up until it has been read too.
        reads.request(vec![(u32::MAX, cli, None), (u32::MAX - 1, cli, None)]);
        assert!(!reads.caught_up());
        wait(&mut reads);
        assert!(reads.caught_up());
        reads.request(Vec::new());
        assert!(reads.caught_up());
    }

    #[test]
    fn no_agents_left_drops_the_last_answer_even_while_a_job_runs() {
        let cli = claude();
        let mut reads = LocalReads::new(egui::Context::default());
        reads.request(vec![(u32::MAX, cli, None)]);
        wait(&mut reads);
        reads.request(vec![(u32::MAX - 1, cli, None)]);
        reads.request(Vec::new());
        assert!(reads.get(u32::MAX, cli).is_none());
        wait(&mut reads);
    }

    #[test]
    fn a_second_request_waits_for_the_first() {
        let cli = claude();
        let mut reads = LocalReads::new(egui::Context::default());
        reads.request(vec![(u32::MAX, cli, None)]);
        reads.request(vec![(u32::MAX - 1, cli, None)]);
        wait(&mut reads);
        assert!(reads.get(u32::MAX, cli).is_some());
        assert!(reads.get(u32::MAX - 1, cli).is_none());
        let deadline = Instant::now() + Duration::from_millis(50);
        while Instant::now() < deadline {
            assert!(!reads.take_answer(), "only the first request was made");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Measures what a process poll costs the UI thread, reading on it against asking the job:
    /// `cargo test --release local_reads_measure -- --ignored --nocapture`. Set
    /// `NEX_MEASURE_PID` to a running `claude`'s pid to read a real agent's files (else this
    /// test's own pid, which has none); its folder is read from `/proc`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn local_reads_measure() {
        const POLLS: u32 = 20;
        let pid = std::env::var("NEX_MEASURE_PID").ok().and_then(|p| p.parse().ok());
        let cwd = match pid {
            Some(pid) => std::fs::read_link(format!("/proc/{pid}/cwd")).ok(),
            None => std::env::current_dir().ok(),
        };
        let (cli, pid) = (claude(), pid.unwrap_or_else(std::process::id));
        let t = Instant::now();
        for _ in 0..POLLS {
            let session = local::session(cli, pid);
            std::hint::black_box(local::subagents(cli, pid, cwd.as_deref(), session.as_ref()));
        }
        let old = t.elapsed();
        let mut reads = LocalReads::new(egui::Context::default());
        let mut new = Duration::ZERO;
        for _ in 0..POLLS {
            let wanted = vec![(pid, cli, cwd.clone())];
            let t = Instant::now();
            reads.request(wanted);
            std::hint::black_box(reads.take_answer());
            new += t.elapsed();
            // The next poll comes long after the job is done.
            while reads.job.running() {
                reads.take_answer();
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let us = |d: Duration| d.as_secs_f64() * 1e6 / f64::from(POLLS);
        eprintln!("per poll on the UI thread: reading {:.1} \u{b5}s, asking the job {:.1} \u{b5}s", us(old), us(new));
    }

    #[test]
    fn remote_folders_read_from_the_remote_home() {
        assert_eq!(home_relative("/home/me/code/nex", Some("/home/me")), "~/code/nex");
        assert_eq!(home_relative("/home/me", Some("/home/me")), "~");
        assert_eq!(home_relative("/home/media", Some("/home/me")), "/home/media");
        assert_eq!(home_relative("/srv/app", None), "/srv/app");
    }
}
