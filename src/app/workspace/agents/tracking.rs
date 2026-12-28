//! Which agents run where: every agent running in this machine's panes and on the ssh hosts
//! they connect to, found again each process poll. The files of agents in local panes are
//! read on a background job ([`LocalReads`]).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use nex_host::clis::{self, Cli};
use nex_host::proto::{Claude, SubAgent};

use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, Team, Traffic, remote_key, sub_key};
use crate::agents::{self, local};
use crate::jobs::Job;
use crate::pane::{PaneId, PaneKind};
use crate::remote::SshTarget;
use crate::remote::host::State;
use crate::ui::icons;

use crate::app::App;
use crate::app::ssh::hosts::direct_target;

/// Every agent running in a pane or on a watched host, what it's doing, and who hears about
/// it. Kept by `App` as `agents`.
pub(in crate::app) struct AgentsState {
    /// Every agent running in a pane and what it's doing, as of the last process poll; what
    /// Agents panes and the title bar's Agents label show.
    pub(in crate::app) tracker: agents::model::Tracker,
    /// The messages between them, for the balls Agents panes run along their lines.
    pub(in crate::app) traffic: Traffic,
    /// The files of agents in this machine's panes, read off the UI thread (see `track_agents`).
    pub(in crate::app) local_reads: LocalReads,
    /// Which agent changes get a system notification (`system-notifications`).
    pub(in crate::app) notifier: agents::notify::Notifier,
    /// The pane showing each sub-agent opened from the Agents pane, by its card's key.
    pub(in crate::app) sub_views: HashMap<AgentKey, PaneId>,
}

impl AgentsState {
    pub(in crate::app) fn new(wake: egui::Context) -> Self {
        AgentsState {
            tracker: Default::default(),
            traffic: Default::default(),
            local_reads: LocalReads::new(wake),
            notifier: Default::default(),
            sub_views: HashMap::new(),
        }
    }
}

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
    /// Each local agent's card, with what [`LocalReads::get`] knows it by.
    leads: Vec<(AgentKey, u32, Cli)>,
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
    /// keeps on the ssh hosts panes connect to (see `ssh/hosts/`). Run with the process
    /// poll, and only while something shows it (an Agents pane, or the title bar's label) or
    /// `system-notifications` wants to hear about it. The files of agents in local panes are
    /// read on a background job, asked for again here.
    pub(in crate::app) fn track_agents(&mut self) {
        let wanted = self.update_agents();
        self.agents.local_reads.request(wanted);
    }

    /// Track the agents again with the local files' answer that just came in, without asking
    /// for them again (that waits for the next process poll).
    pub(in crate::app) fn retrack_agents(&mut self) {
        self.update_agents();
    }

    /// Update what every agent is doing from the local files' last answer, and return the
    /// local agents whose files to read (none while nothing shows or wants them).
    fn update_agents(&mut self) -> Vec<(u32, Cli, Option<PathBuf>)> {
        self.agents.local_reads.take_answer();
        // Nothing to show or notify: unless a `nex://` link is looking for an agent.
        if !self.panes.has(PaneKind::Agents) && !self.shows_agents_label() && !self.cfg.system_notifications && self.launch.link.is_none() {
            // The host the window is connected to is still watched: its list says which panes
            // show an agent (see `shows_agent`).
            if let Some(host) = &self.connect.host {
                self.ssh.remote_hosts.sync(&HashSet::new(), Some(host), self.cfg.ssh_agents);
            }
            self.agents.traffic.reset();
            return Vec::new();
        }
        let now = Instant::now();
        // A sub-agent's tab that was closed shows nothing any more.
        let panes = &self.panes;
        self.agents.sub_views.retain(|_, p| panes.is_terminal(*p));
        let LocalScan { mut probes, hosts, showing, wanted, leads } = self.scan_panes();
        self.ssh.remote_hosts.sync(&hosts, self.connect.host.as_ref(), self.cfg.ssh_agents);
        self.feed_traffic(&leads, now);
        self.offer_shim(&hosts);
        self.offer_sharing(&hosts);
        self.ssh.agent_notes = self.host_notes();
        probes.extend(self.remote_probes(&showing, now));
        self.agents.tracker.update(probes, now);
        wanted
    }

    /// One round of [`Traffic`](crate::agents::model::Traffic): what each host being heard from
    /// reports, and the sub-agents of each local agent whose files have been read.
    fn feed_traffic(&mut self, leads: &[(AgentKey, u32, Cli)], now: Instant) {
        let traffic = &mut self.agents.traffic;
        traffic.start_round(now);
        self.ssh.remote_hosts.for_each_snapshot(|target, snap| {
            // While the connection is down its last line is old: not reported, so that what it
            // missed by the time it is back isn't taken for new.
            if snap.state != State::Live {
                return;
            }
            let host = target.host();
            traffic.host(host, &snap.mail, now);
            for s in &snap.sessions {
                if let Some(cli) = clis::by_kind(s.agent_kind()) {
                    report_subs(traffic, remote_key(host, &s.id), cli, s.claude.as_ref(), &s.subagents, now);
                }
            }
        });
        for &(lead, pid, cli) in leads {
            if let Some(read) = self.agents.local_reads.get(pid, cli) {
                report_subs(traffic, lead, cli, read.session.as_ref(), &read.subagents, now);
            }
        }
        traffic.end_round();
    }

    /// Every pane once, in tab order (the sticky pane is in every tab: its first one): the
    /// agents running in them, the hosts ssh panes connect to, and which remote agent each
    /// of those shows.
    fn scan_panes(&self) -> LocalScan {
        let mut seen = HashSet::new();
        let mut scan = LocalScan::default();
        let tabs = self.tabs.iter().enumerate().map(|(i, t)| (Some(i), t)).chain(self.tabs.home().into_iter().map(|t| (None, t)));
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
                let read = self.agents.local_reads.get(pid, cli);
                let session = t.program_report(cli).or_else(|| read.and_then(|r| r.session.clone())).unwrap_or_default();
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
                scan.leads.push((lead.pane, pid, cli));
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
        self.ssh.remote_hosts.for_each_snapshot(|target, snap| {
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
        });
        probes
    }

    /// The status of the pipeline terminal pane `id` shows, if it shows one (`nex-host pipe`
    /// on an ssh host, attached to from that pane), as its card says: its tab gets the
    /// pipeline's tile.
    pub(in crate::app) fn pane_pipeline(&self, id: PaneId) -> Option<Status> {
        let tracker = &self.agents.tracker;
        tracker.agents().iter().filter(|a| a.kind == AgentKind::Pipeline && a.shown_pane() == Some(id)).find_map(|a| tracker.pipeline_status(a.pane))
    }

    /// Whether terminal pane `id` runs an agent: an agent CLI in the foreground, or `ssh`
    /// showing one `nex-host` keeps. Read every frame, from what the last process poll found.
    pub(in crate::app) fn is_agent_pane(&self, id: PaneId) -> bool {
        let Some(t) = self.panes.terminal(id) else { return false };
        t.foreground_job().is_some_and(|(_, argv)| AgentKind::detect(&t.process, argv).is_some()) || t.remote_agent().is_some()
    }

    /// Whether terminal pane `id` shows an agent, wherever it runs: [`is_agent_pane`](Self::is_agent_pane),
    /// or a pane on the host the window is connected to whose session the host lists as an agent.
    /// Asks the host's list itself: the tracker stands still while nothing shows the agents.
    pub(in crate::app) fn shows_agent(&self, id: PaneId) -> bool {
        let Some(remote) = self.panes.terminal(id).and_then(|t| t.remote.as_ref()) else { return self.is_agent_pane(id) };
        let Some(session) = remote.session.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
        let runs_agent = |s: &nex_host::proto::Session| AgentKind::from_name(s.agent_kind()).is_some() && Status::from_host(s.status).is_some();
        self.ssh
            .remote_hosts
            .with_snapshot_of(&direct_target(&remote.host), |snap| snap.sessions.iter().any(|s| s.id == session && runs_agent(s)))
            .unwrap_or(false)
    }

    /// The cards of the sub-agents `lead` is running (see `nex_host::subagents`), each with
    /// the tab following it, if one is open.
    fn sub_probes(&self, lead: &Probe, subs: &[nex_host::proto::SubAgent]) -> Vec<Probe> {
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

/// Report `lead`'s sub-agents, unless its CLI says which conversation it is in and hasn't yet:
/// its list is empty until then, whatever it has.
fn report_subs(traffic: &mut Traffic, lead: AgentKey, cli: Cli, session: Option<&Claude>, subs: &[SubAgent], now: Instant) {
    let conversation = session.and_then(|s| s.session_id.as_deref());
    if conversation.is_some() || !cli.keeps_session() {
        traffic.subs(lead, conversation, subs, now);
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
    use std::time::{Duration, Instant};

    use super::{Claude, LocalRead, LocalReads, SubAgent, home_relative};
    use crate::agents::local;
    use crate::agents::model::{AgentKey, sub_key};
    use crate::app::tests::TestApp;
    use crate::config::Config;
    use crate::platform::ProcInfo;

    fn claude() -> nex_host::clis::Cli {
        nex_host::clis::detect(&["claude".to_string()]).unwrap()
    }

    /// The sub-agents of an agent in a pane here are followed once its files say which
    /// conversation it is in, and not from what they list first.
    #[test]
    fn a_local_agents_sub_agents_are_followed_once_its_files_are_read() {
        const PID: u32 = 4242;
        let mut h = TestApp::new(Config::default(), egui::Vec2::new(1400.0, 800.0));
        h.frames(1);
        h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
        h.finish_proc_poll();
        let pane = h.app.focused_pane().unwrap();
        let info = ProcInfo { name: Some("claude".into()), cwd: None, argv: vec!["claude".into()], job: Some(PID) };
        h.app.panes.terminal_mut(pane).unwrap().apply_process_info(info);
        // A round, with what the files said last (`update_agents` reads none itself).
        let mut round = |conversation: Option<&str>, subs: &[(&str, bool)]| {
            let session = conversation.map(|id| Claude { session_id: Some(id.into()), ..Claude::default() });
            let subagents = subs.iter().map(|&(id, done)| SubAgent { id: id.into(), name: id.into(), role: None, started: 1, done }).collect();
            h.app.agents.local_reads.last.insert((PID, claude()), LocalRead { session, subagents });
            assert_eq!(h.app.update_agents().len(), 1, "the agent is found");
            h.app.agents.traffic.events().map(|e| (e.from, e.to)).collect::<Vec<_>>()
        };
        let lead = AgentKey::Pane(pane);
        assert_eq!(round(None, &[]), [], "its conversation isn't known yet");
        assert_eq!(round(Some("one"), &[("old", false)]), [], "what it had already");
        let new = sub_key(lead, "new");
        assert_eq!(round(Some("one"), &[("old", false), ("new", false)]), [(lead, new)]);
        assert_eq!(round(Some("one"), &[("old", false), ("new", true)]), [(lead, new), (new, lead)]);
        assert_eq!(round(None, &[]).len(), 2, "one failed read");
        assert_eq!(round(Some("one"), &[("old", false), ("new", true)]).len(), 2, "is no news");
        assert_eq!(round(Some("two"), &[("other", false)]).len(), 2, "nor is another conversation");
    }

    /// Nothing is followed before the agent's files have been read at all.
    #[test]
    fn an_agent_whose_files_are_unread_reports_nothing() {
        let mut h = TestApp::new(Config::default(), egui::Vec2::new(1400.0, 800.0));
        let lead = AgentKey::Pane(1);
        let read = |subs: &[&str]| LocalRead {
            session: Some(Claude { session_id: Some("one".into()), ..Claude::default() }),
            subagents: subs.iter().map(|id| SubAgent { id: (*id).into(), name: "look".into(), role: None, started: 1, done: false }).collect(),
        };
        let leads = [(lead, 4242, claude())];
        h.app.feed_traffic(&leads, Instant::now());
        h.app.agents.local_reads.last.insert((4242, claude()), read(&["a", "b"]));
        h.app.feed_traffic(&leads, Instant::now());
        assert_eq!(h.app.agents.traffic.events().count(), 0, "the first read is its first report");
        h.app.agents.local_reads.last.insert((4242, claude()), read(&["a", "b", "c"]));
        h.app.feed_traffic(&leads, Instant::now());
        assert_eq!(h.app.agents.traffic.events().count(), 1);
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
