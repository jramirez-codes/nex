//! Agents on ssh hosts (see `remote::host`): which hosts are watched, remembering the ones
//! with agents between runs, putting `nex-host`'s shim on them (see `nex-host/src/shim.rs`),
//! offering connection sharing for hosts that want a password, and stopping an agent.
//!
//! A host is watched while a pane is connected to it, or while it has agents. Hosts with
//! agents, and hosts where the shim was declined, are saved next to the session file
//! (`agent-hosts.json`), so detached agents are back in the Agents pane after restarting nex,
//! before any pane connects to their host again.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Id;
use serde_json::{Value, json};

use crate::app::ssh::sharing::SharingPrompt;
use crate::config::AgentShim;
use crate::jobs::Jobs;
use crate::remote::host::{self, HostError, Reach, Snapshot, State, Watch};
use crate::remote::ssh::host::RemoteHost;
use crate::remote::{self, RemoteError, SshTarget};
use crate::ui::alert::{Alert, AlertChoice, AlertIcon};
use crate::ui::notice::{Notice, Tone};
use crate::ui::theme::Theme;

use crate::app::App;

/// An alert about agents on a host.
#[derive(Clone, Debug)]
pub(in crate::app) enum AgentPrompt {
    /// Offer the shim on this host.
    Shim(SshTarget),
    /// Stop this agent? `what` names it ("Claude Code · Fix the tests").
    Stop { target: SshTarget, session: String, what: String },
    /// Delete note `file` of `folder`, which the row calls `title`?
    DeleteNote { folder: crate::project_notes::Folder, file: String, title: String, identity: crate::project_notes::store::Identity },
    /// Something failed: a title and what went wrong.
    Failed(String, String),
}

/// A background job's result.
enum Done {
    Shim(SshTarget, Result<(), HostError>),
    Stop(String, Result<(), HostError>),
}

/// Wakes the window when a job finishes, once it's known.
struct Repaint(Option<egui::Context>);

impl crate::jobs::Wake for Repaint {
    fn wake(&self) {
        if let Some(c) = &self.0 {
            c.request_repaint();
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct Hosts {
    watches: HashMap<SshTarget, Watch>,
    /// Hosts with agents, watched with no pane on them.
    remembered: Vec<SshTarget>,
    /// Hosts the shim was declined on (Not Now): not offered again.
    declined: Vec<SshTarget>,
    /// Hosts the shim was offered on (or is going on) this run.
    offered: HashSet<SshTarget>,
    /// Connection sharing was offered for a host that wanted a password, this run.
    sharing_offered: bool,
    loaded: bool,
    /// Background jobs, polled each frame.
    jobs: Jobs<Done>,
    /// The host the window is connected to itself (Android, `--remote`): the only one
    /// watched, over that connection.
    direct: Option<(SshTarget, Arc<RemoteHost>)>,
    /// Repaints the window when a watch hears something.
    ctx: Option<egui::Context>,
    /// A watch heard something since the Agents pane last looked (see [`Self::take_heard`]).
    heard: Arc<AtomicBool>,
}

impl Hosts {
    pub(in crate::app) fn set_ctx(&mut self, ctx: &egui::Context) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
    }

    /// Whether a watch heard something (a host's agents changed, or its connection did)
    /// since this was last asked: the Agents pane then catches up in this frame, rather
    /// than at the next process poll.
    pub(in crate::app) fn take_heard(&self) -> bool {
        self.heard.swap(false, Ordering::Relaxed)
    }

    /// What a watch calls when it hears something: note it, and repaint.
    fn waker(&self) -> impl Fn() + Send + use<> {
        let (ctx, heard) = (self.ctx.clone(), self.heard.clone());
        move || {
            heard.store(true, Ordering::Relaxed);
            if let Some(c) = &ctx {
                c.request_repaint();
            }
        }
    }

    /// Watch `target` (remembered, as a host with agents is) through a fake showing
    /// `snapshot`; what's returned stands in for the watch hearing something.
    #[cfg(test)]
    pub(in crate::app) fn watch_fake(&mut self, target: SshTarget, snapshot: Snapshot) -> impl Fn() + use<> {
        self.loaded = true;
        self.remembered.push(target.clone());
        self.watches.insert(target, Watch::fake(snapshot));
        self.waker()
    }

    fn load_once(&mut self) {
        if !self.loaded {
            self.loaded = true;
            (self.remembered, self.declined) = load();
        }
    }

    /// Watch the hosts `panes` are connected to, and the remembered ones; stop watching hosts
    /// with neither a pane nor an agent. With `enabled` off, watch nothing. With `direct` (the
    /// host the window is connected to itself), watch only that one.
    pub(in crate::app) fn sync(&mut self, panes: &HashSet<SshTarget>, direct: Option<&Arc<RemoteHost>>, enabled: bool) {
        if !enabled {
            self.watches.clear();
            return;
        }
        if let Some(host) = direct {
            self.sync_direct(host);
            return;
        }
        self.load_once();
        // Forget hosts that turned out to have no agents left.
        let mut changed = false;
        for (target, w) in &self.watches {
            // Looked at in place: this runs every frame, and a copy would clone every session.
            let (has_agents, live) = w.with_snapshot(|s| (!s.sessions.is_empty(), s.state == State::Live));
            let known = self.remembered.contains(target);
            if has_agents && !known {
                self.remembered.push(target.clone());
                changed = true;
            } else if !has_agents && known && live {
                self.remembered.retain(|t| t != target);
                changed = true;
            }
        }
        if changed {
            self.save();
        }

        let wanted: HashSet<&SshTarget> = panes.iter().chain(self.remembered.iter()).collect();
        self.watches.retain(|t, _| wanted.contains(t));
        for target in wanted {
            // Tests never connect anywhere.
            if !self.watches.contains_key(target) && !cfg!(test) {
                let watch = Watch::start(target.clone(), self.waker());
                self.watches.insert(target.clone(), watch);
            }
        }
    }

    fn sync_direct(&mut self, host: &Arc<RemoteHost>) {
        let target = direct_target(host);
        if self.direct.as_ref().is_none_or(|(t, h)| *t != target || !Arc::ptr_eq(h, host)) {
            self.watches.clear();
            self.direct = Some((target.clone(), host.clone()));
        }
        if !self.watches.contains_key(&target) && !cfg!(test) {
            let watch = Watch::start_direct(host.clone(), self.waker());
            self.watches.insert(target, watch);
        }
    }

    /// The host the window is connected to itself, if `target` is it.
    pub(in crate::app) fn direct_host(&self, target: &SshTarget) -> Option<Arc<RemoteHost>> {
        self.direct.as_ref().filter(|(t, _)| t == target).map(|(_, h)| h.clone())
    }

    /// Every watched host and what's known about it, looked at in place (nothing is copied), in
    /// the order of their destinations. `visit` runs with that host's snapshot locked: only look.
    pub(in crate::app) fn for_each_snapshot(&self, mut visit: impl FnMut(&SshTarget, &Snapshot)) {
        let mut targets: Vec<&SshTarget> = self.watches.keys().collect();
        targets.sort_by(|a, b| a.destination.cmp(&b.destination));
        for t in targets {
            self.watches[t].with_snapshot(|s| visit(t, s));
        }
    }

    /// What `read` makes of one watched host's snapshot, looked at in place (nothing is copied);
    /// `None` if `target` isn't watched. `read` runs with the snapshot locked: only look.
    pub(in crate::app) fn with_snapshot_of<R>(&self, target: &SshTarget, read: impl FnOnce(&Snapshot) -> R) -> Option<R> {
        self.watches.get(target).map(|w| w.with_snapshot(read))
    }

    /// A remote pane's directory: the one its shell `reported`, else that of the agent it's
    /// `showing` (host and session id), as the host gave it (absolute: a `~/…` would be
    /// quoted when handed to `cd`), else unknown.
    pub(in crate::app) fn pane_dir(&self, reported: Option<String>, showing: impl FnOnce() -> Option<(SshTarget, String)>) -> Option<String> {
        reported.or_else(|| {
            let (target, session) = showing()?;
            self.watches.get(&target)?.with_snapshot(|s| s.sessions.iter().find(|s| s.id == session).map(|s| s.cwd.clone()))
        })
    }

    /// The host a pane is on that could have the shim and doesn't, not yet offered or declined.
    fn shim_candidate(&self, panes: &HashSet<SshTarget>) -> Option<SshTarget> {
        self.watches
            .iter()
            .filter(|(t, _)| panes.contains(*t) && !self.offered.contains(*t) && !self.declined.contains(*t))
            .find(|(_, w)| w.with_snapshot(|s| s.state == State::Live && s.shim == Some(false)))
            .map(|(t, _)| t.clone())
    }

    /// A host a pane is on that nex can't log into without a password.
    fn needs_login(&self, panes: &HashSet<SshTarget>) -> Option<&SshTarget> {
        self.watches
            .iter()
            .find(|(t, w)| panes.contains(*t) && w.with_snapshot(|s| s.state == State::Failed(HostError::Remote(RemoteError::NeedsLogin))))
            .map(|(t, _)| t)
    }

    fn decline(&mut self, target: SshTarget) {
        if !self.declined.contains(&target) {
            self.declined.push(target);
            self.save();
        }
    }

    fn save(&self) {
        save(&self.remembered, &self.declined);
    }

    /// Run `job` on a worker thread; its result comes back through [`App::poll_agent_jobs`].
    fn spawn(&mut self, name: &str, job: impl FnOnce() -> Done + Send + 'static) {
        self.jobs.push(name, Repaint(self.ctx.clone()), (), job);
    }

    fn start_shim_install(&mut self, target: SshTarget) {
        self.offered.insert(target.clone());
        self.spawn("nex-host-shim", move || {
            let r = host::install_shim(&target);
            Done::Shim(target, r)
        });
    }
}

impl App {
    /// After the hosts are synced: offer the shim on a host a pane is on (or, with
    /// `ssh-agent-shim = on`, just put it there).
    pub(in crate::app) fn offer_shim(&mut self, panes: &HashSet<SshTarget>) {
        if self.cfg.ssh_agent_shim == AgentShim::Off || self.ssh.agent_prompt.is_some() || self.ssh.sharing_prompt.is_some() {
            return;
        }
        let Some(target) = self.ssh.remote_hosts.shim_candidate(panes) else { return };
        match self.cfg.ssh_agent_shim {
            AgentShim::On => self.ssh.remote_hosts.start_shim_install(target),
            _ => {
                self.ssh.remote_hosts.offered.insert(target.clone());
                self.ssh.agent_prompt = Some(AgentPrompt::Shim(target));
            }
        }
    }

    /// A host a pane is on wants a password, so its agents can't be seen: offer connection
    /// sharing (once a run), which lets nex ride the login typed into that pane. The prompt
    /// then says to log in once more, since the pane's session started before sharing did.
    pub(in crate::app) fn offer_sharing(&mut self, panes: &HashSet<SshTarget>) {
        if !remote::SHARING_SUPPORTED
            || self.ssh.remote_hosts.sharing_offered
            || self.ssh.sharing_declined
            || self.ssh.sharing_prompt.is_some()
            || self.ssh.agent_prompt.is_some()
        {
            return;
        }
        let Some(host) = self.ssh.remote_hosts.needs_login(panes).map(|t| t.host().to_string()) else { return };
        self.ssh.remote_hosts.sharing_offered = true;
        if !remote::sharing_enabled() {
            self.ssh.sharing_prompt = Some(SharingPrompt::Offer(host, "Its agents show up in Agents a moment later"));
        }
    }

    /// Ask before deleting note `file` of `folder`, which the Agents pane's row calls `title`.
    pub(in crate::app) fn confirm_delete_note(
        &mut self,
        folder: crate::project_notes::Folder,
        file: String,
        title: String,
        identity: crate::project_notes::store::Identity,
    ) {
        self.ssh.agent_prompt = Some(AgentPrompt::DeleteNote { folder, file, title, identity });
    }

    /// Ask before stopping the agent `session` on `target`.
    pub(in crate::app) fn confirm_stop(&mut self, target: SshTarget, session: String, what: String) {
        self.ssh.agent_prompt = Some(AgentPrompt::Stop { target, session, what });
    }

    /// Results of the shim and stop jobs: toasts, and alerts when they failed.
    pub(in crate::app) fn poll_agent_jobs(&mut self, ctx: &egui::Context) {
        for (_, d) in self.ssh.remote_hosts.jobs.poll() {
            let Some(d) = d else { continue };
            match d {
                Done::Shim(target, Ok(())) => {
                    if let Some(w) = self.ssh.remote_hosts.watches.get(&target) {
                        w.set_shim(true);
                    }
                    let msg = format!("claude, codex and pi on {} now keep running after their pane closes", target.host());
                    self.toast_long(ctx, msg);
                }
                Done::Shim(target, Err(e)) => {
                    let title = format!("Couldn't set it up on {}", target.host());
                    self.ssh.agent_prompt = Some(AgentPrompt::Failed(title, e.to_string()));
                }
                Done::Stop(_, Ok(())) => {}
                Done::Stop(host, Err(e)) => {
                    self.ssh.agent_prompt = Some(AgentPrompt::Failed(format!("Couldn't stop it on {host}"), e.to_string()));
                }
            }
        }
    }

    /// The alert, if one is up.
    pub(in crate::app) fn agent_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        let Some(prompt) = self.ssh.agent_prompt.clone() else { return };
        let (icon, title, body, primary, secondary) = match &prompt {
            AgentPrompt::Shim(target) => (
                AlertIcon::Done,
                format!("Keep agents running on {}?", target.host()),
                "claude, codex and pi started in nex's ssh panes there will keep running after \
                 their pane closes, and show up in Agents. nex adds a few marked lines to the \
                 host's shell config, which you can remove at any time."
                    .to_string(),
                "Set Up",
                Some("Not Now"),
            ),
            AgentPrompt::Stop { what, target, .. } => (
                AlertIcon::Warning,
                "Stop this agent?".to_string(),
                format!("{what} on {} will be ended. Whatever it's in the middle of is lost.", target.host()),
                "Stop",
                Some("Cancel"),
            ),
            AgentPrompt::DeleteNote { folder, title, .. } => (
                AlertIcon::Warning,
                "Delete this note?".to_string(),
                format!("“{title}” will be deleted from {}. This can't be undone.", folder.label()),
                "Delete",
                Some("Cancel"),
            ),
            AgentPrompt::Failed(title, e) => (AlertIcon::Warning, title.clone(), e.clone(), "OK", None),
        };
        let alert =
            Alert { id: Id::new("nex-agents-alert"), icon, title: &title, body: &body, steps: &[], primary, secondary, touch: self.cfg.sidebar() };
        let Some(choice) = alert.show(ctx, theme) else { return };
        self.ssh.agent_prompt = None;
        match (prompt, choice) {
            (AgentPrompt::Shim(target), AlertChoice::Primary) => self.ssh.remote_hosts.start_shim_install(target),
            (AgentPrompt::Shim(target), AlertChoice::Secondary) => self.ssh.remote_hosts.decline(target),
            (AgentPrompt::Stop { target, session, .. }, AlertChoice::Primary) => {
                let host = target.host().to_string();
                let direct = self.ssh.remote_hosts.direct_host(&target);
                self.ssh.remote_hosts.spawn("nex-host-kill", move || {
                    let result = host::kill(direct.as_deref().map_or(Reach::Ssh(&target), Reach::Direct), &session);
                    Done::Stop(host, result)
                });
            }
            (AgentPrompt::DeleteNote { folder, file, identity, .. }, AlertChoice::Primary) => self.delete_note(ctx, folder, file, identity),
            _ => {}
        }
    }

    /// A notice per watched host that isn't working, for the top of the Agents pane.
    pub(in crate::app) fn host_notes(&self) -> Vec<Notice> {
        let hosts = &self.ssh.remote_hosts;
        let mut needs_login = false;
        hosts.for_each_snapshot(|_, s| needs_login |= s.state == State::Failed(HostError::Remote(RemoteError::NeedsLogin)));
        // Read only when it matters: a host wants a password.
        let sharing = needs_login && remote::sharing_enabled();
        let mut notes = Vec::new();
        hosts.for_each_snapshot(|t, s| notes.extend(host_note(t, s, sharing)));
        notes
    }
}

/// The notice for one host, if it isn't working. `sharing`: connection sharing is on.
fn host_note(t: &SshTarget, s: &Snapshot, sharing: bool) -> Option<Notice> {
    let host = t.host();
    let (title, detail, tone) = match &s.state {
        // Sharing is on, but the pane's login started before it was.
        State::Failed(HostError::Remote(RemoteError::NeedsLogin)) if sharing => {
            ("Password needed", format!("{host} \u{00b7} exit and ssh back in to share the login"), Tone::Warning)
        }
        State::Failed(HostError::Remote(RemoteError::NeedsLogin)) => {
            ("Password needed", format!("{host} \u{00b7} its agents can't be shown"), Tone::Warning)
        }
        State::Failed(HostError::Unsupported(system)) => ("Not supported", format!("{host} \u{00b7} no helper for {system}"), Tone::Warning),
        State::Failed(HostError::Remote(RemoteError::Other(e))) => {
            let detail = match reason(e, host) {
                "" => format!("{host} \u{00b7} trying again"),
                why => format!("{host} \u{00b7} trying again \u{00b7} {why}"),
            };
            ("Not connected", detail, Tone::Warning)
        }
        // An older nex-host still holds agents there; it hands over once they finish.
        State::Live if s.daemon_version.is_some() => ("Update waiting", format!("{host} \u{00b7} switches over when its agents finish"), Tone::Info),
        State::Connecting | State::Live => return None,
    };
    Some(Notice { key: host.to_string().into(), title: title.into(), detail, tone })
}

/// Why a host can't be reached, without repeating what the notice says already ("Not
/// connected to devbox: ").
fn reason<'a>(e: &'a str, host: &str) -> &'a str {
    let e = e.trim();
    e.strip_prefix("Not connected to ").and_then(|rest| rest.strip_prefix(host)).and_then(|rest| rest.strip_prefix(':')).map_or(e, str::trim)
}

/// `agent-hosts.json`, next to the session file.
fn path() -> Option<PathBuf> {
    Some(crate::session::path()?.with_file_name("agent-hosts.json"))
}

fn load() -> (Vec<SshTarget>, Vec<SshTarget>) {
    // Tests never reach this machine's real hosts.
    if cfg!(test) {
        return Default::default();
    }
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| from_json(&t)).unwrap_or_default()
}

fn save(hosts: &[SshTarget], declined: &[SshTarget]) {
    if cfg!(test) {
        return;
    }
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, to_json(hosts, declined)) {
        eprintln!("nex: can't save {}: {e}", path.display());
    }
}

fn targets_to_json(hosts: &[SshTarget]) -> Vec<Value> {
    hosts.iter().map(|t| json!({ "destination": t.destination, "opts": t.opts })).collect()
}

fn to_json(hosts: &[SshTarget], declined: &[SshTarget]) -> String {
    serde_json::to_string_pretty(&json!({ "hosts": targets_to_json(hosts), "shim_declined": targets_to_json(declined) })).unwrap_or_default()
}

fn targets_from_json(v: Option<&Value>) -> Vec<SshTarget> {
    let Some(hosts) = v.and_then(Value::as_array) else { return Vec::new() };
    hosts
        .iter()
        .filter_map(|h| {
            let destination = h.get("destination")?.as_str()?.to_string();
            let opts = h.get("opts")?.as_array()?.iter().map(|o| o.as_str().map(str::to_string)).collect::<Option<Vec<_>>>()?;
            // Only options ssh takes before a destination: nothing that could run a command.
            (!destination.starts_with('-') && opts.iter().all(|o| !o.contains('\n'))).then_some(SshTarget { opts, destination })
        })
        .collect()
}

/// The host the window is connected to itself, as an [`SshTarget`]: how the Agents pane names
/// hosts.
pub(in crate::app) fn direct_target(host: &RemoteHost) -> SshTarget {
    let s = &host.server;
    let opts = if s.port == 22 { Vec::new() } else { vec!["-p".into(), s.port.to_string()] };
    SshTarget { opts, destination: format!("{}@{}", s.user, s.host) }
}

fn from_json(text: &str) -> (Vec<SshTarget>, Vec<SshTarget>) {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Default::default() };
    (targets_from_json(v.get("hosts")), targets_from_json(v.get("shim_declined")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_not_connected_reason_drops_what_the_notice_says() {
        assert_eq!(reason("Not connected to devbox: connection refused", "devbox"), "connection refused");
        assert_eq!(reason("Not connected to devbox:", "devbox"), "");
        assert_eq!(reason("connection refused", "devbox"), "connection refused");
        // Another host's message is kept whole.
        assert_eq!(reason("Not connected to prod: timed out", "devbox"), "Not connected to prod: timed out");
    }

    #[test]
    fn finds_a_pane_host_that_wants_a_password() {
        let (devbox, prod) = (SshTarget { opts: vec![], destination: "devbox".into() }, SshTarget { opts: vec![], destination: "prod".into() });
        let mut hosts = Hosts::default();
        let failed = Snapshot { state: State::Failed(HostError::Remote(RemoteError::NeedsLogin)), ..Default::default() };
        hosts.watches.insert(devbox.clone(), Watch::fake(failed.clone()));
        hosts.watches.insert(prod.clone(), Watch::fake(Snapshot { state: State::Live, ..Default::default() }));
        assert_eq!(hosts.needs_login(&HashSet::from([devbox.clone(), prod.clone()])), Some(&devbox));
        // Only hosts a pane is on: that pane's login is the one to share.
        assert_eq!(hosts.needs_login(&HashSet::from([prod])), None);
    }

    /// What the shell reported comes first, then the directory of the agent the pane shows,
    /// then nothing.
    #[test]
    fn pane_dir_falls_back_to_the_agents_directory() {
        let devbox = SshTarget { opts: vec![], destination: "devbox".into() };
        let agent: nex_host::proto::Session = serde_json::from_value(json!({
            "id": "a1", "kind": "claude", "name": "fix", "cwd": "/home/me/src/app", "argv": ["claude"], "pid": 1, "started": 0,
            "last_output": 0, "last_input": 0, "status": "idle"
        }))
        .unwrap();
        let mut hosts = Hosts::default();
        hosts.watches.insert(
            devbox.clone(),
            Watch::fake(Snapshot { state: State::Live, sessions: vec![agent], home: Some("/home/me".into()), ..Default::default() }),
        );
        let showing = |id: &str| Some((devbox.clone(), id.to_string()));

        assert_eq!(hosts.pane_dir(Some("/srv".into()), || showing("a1")), Some("/srv".into()), "OSC 7 first");
        assert_eq!(hosts.pane_dir(None, || showing("a1")), Some("/home/me/src/app".into()), "absolute, not ~/src/app");
        assert_eq!(hosts.pane_dir(None, || showing("gone")), None);
        assert_eq!(hosts.pane_dir(None, || Some((SshTarget { opts: vec![], destination: "prod".into() }, "a1".into()))), None, "only that host's");
        assert_eq!(hosts.pane_dir(None, || None), None);
    }

    #[test]
    fn a_finished_job_comes_back_once() {
        let mut hosts = Hosts::default();
        hosts.spawn("test", || Done::Stop("devbox".into(), Ok(())));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut done = loop {
            let done = hosts.jobs.poll();
            if !done.is_empty() {
                break done;
            }
            assert!(std::time::Instant::now() < deadline, "the job never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(done.len(), 1);
        assert!(matches!(done.pop(), Some(((), Some(Done::Stop(h, Ok(()))))) if h == "devbox"));
        assert!(hosts.jobs.poll().is_empty());
    }

    #[test]
    fn remembered_hosts_round_trip() {
        let hosts = vec![
            SshTarget { opts: vec![], destination: "devbox".into() },
            SshTarget { opts: vec!["-p".into(), "2222".into(), "-J".into(), "jump".into()], destination: "me@gpu".into() },
        ];
        let declined = vec![SshTarget { opts: vec![], destination: "prod".into() }];
        assert_eq!(from_json(&to_json(&hosts, &declined)), (hosts.clone(), declined));
        assert_eq!(from_json(r#"{"hosts":[{"destination":"devbox","opts":[]}]}"#), (hosts[..1].to_vec(), vec![]), "older files");
        assert_eq!(from_json("not json"), (vec![], vec![]));
        assert_eq!(from_json(r#"{"hosts":[{"destination":"-oProxyCommand=x","opts":[]}]}"#).0, vec![]);
    }

    fn target(name: &str) -> SshTarget {
        SshTarget { opts: vec![], destination: name.into() }
    }

    fn session(id: &str) -> nex_host::proto::Session {
        serde_json::from_value(json!({
            "id": id, "kind": "claude", "name": "fix", "cwd": "/home/me/src/app", "argv": ["claude"], "pid": 1, "started": 0,
            "last_output": 0, "last_input": 0, "status": "idle"
        }))
        .unwrap()
    }

    #[test]
    fn visits_hosts_in_destination_order() {
        let mut hosts = Hosts::default();
        for (name, state) in
            [("prod.example", State::Live), ("devbox", State::Connecting), ("mid", State::Failed(HostError::Remote(RemoteError::NeedsLogin)))]
        {
            hosts.watches.insert(target(name), Watch::fake(Snapshot { state, ..Default::default() }));
        }
        let mut seen = Vec::new();
        hosts.for_each_snapshot(|t, s| seen.push((t.clone(), s.state.clone())));
        let names: Vec<_> = seen.iter().map(|(t, _)| t.destination.as_str()).collect();
        assert_eq!(names, ["devbox", "mid", "prod.example"]);
    }

    #[test]
    fn visiting_copies_no_sessions() {
        let mut hosts = Hosts::default();
        let devbox = target("devbox");
        hosts
            .watches
            .insert(devbox.clone(), Watch::fake(Snapshot { state: State::Live, sessions: vec![session("a1"), session("a2")], ..Default::default() }));
        let direct = hosts.watches[&devbox].with_snapshot(|s| s.sessions.as_ptr());
        let mut visited = None;
        hosts.for_each_snapshot(|_, s| visited = Some(s.sessions.as_ptr()));
        assert_eq!(visited, Some(direct));
        assert_eq!(hosts.with_snapshot_of(&devbox, |s| s.sessions.as_ptr()), Some(direct));
    }

    #[test]
    fn reads_one_host_in_place() {
        let mut hosts = Hosts::default();
        hosts.watches.insert(target("devbox"), Watch::fake(Snapshot { state: State::Live, sessions: vec![session("a1")], ..Default::default() }));
        assert_eq!(hosts.with_snapshot_of(&target("devbox"), |s| (s.state.clone(), s.sessions.len())), Some((State::Live, 1)));
        assert_eq!(hosts.with_snapshot_of(&target("other"), |s| s.sessions.len()), None);
    }

    fn note(state: State, daemon_version: Option<&str>, sharing: bool) -> Option<(String, String, Tone)> {
        let s = Snapshot { state, daemon_version: daemon_version.map(Into::into), ..Default::default() };
        host_note(&target("devbox"), &s, sharing).map(|n| (n.title.to_string(), n.detail, n.tone))
    }

    #[test]
    fn a_note_per_state() {
        let login = || State::Failed(HostError::Remote(RemoteError::NeedsLogin));
        let other = |e: &str| State::Failed(HostError::Remote(RemoteError::Other(e.into())));
        let expect = |title: &str, detail: &str, tone| Some((title.to_string(), detail.to_string(), tone));
        assert_eq!(note(login(), None, true), expect("Password needed", "devbox \u{00b7} exit and ssh back in to share the login", Tone::Warning));
        assert_eq!(note(login(), None, false), expect("Password needed", "devbox \u{00b7} its agents can't be shown", Tone::Warning));
        assert_eq!(
            note(State::Failed(HostError::Unsupported("plan9".into())), None, false),
            expect("Not supported", "devbox \u{00b7} no helper for plan9", Tone::Warning)
        );
        assert_eq!(
            note(other("Not connected to devbox: connection refused"), None, false),
            expect("Not connected", "devbox \u{00b7} trying again \u{00b7} connection refused", Tone::Warning)
        );
        assert_eq!(note(other("Not connected to devbox:"), None, false), expect("Not connected", "devbox \u{00b7} trying again", Tone::Warning));
        assert_eq!(
            note(State::Live, Some("nex-host 0.1.0 (protocol 1)"), false),
            expect("Update waiting", "devbox \u{00b7} switches over when its agents finish", Tone::Info)
        );
        assert_eq!(note(State::Live, None, false), None);
        assert_eq!(note(State::Connecting, None, false), None);
    }

    /// Run with `--ignored --nocapture`: what looking at every host costs.
    #[test]
    #[ignore]
    fn measure_visitor() {
        let mut hosts = Hosts::default();
        for name in ["devbox", "prod.example", "gpu.example", "build.example"] {
            let sessions = (0..500).map(|i| session(&format!("s{i}"))).collect();
            hosts.watches.insert(target(name), Watch::fake(Snapshot { state: State::Live, sessions, ..Default::default() }));
        }
        let mut live = 0;
        let start = std::time::Instant::now();
        for _ in 0..1_000 {
            hosts.for_each_snapshot(|_, s| live += usize::from(s.state == State::Live));
        }
        println!("for_each_snapshot: {:?} (live {live})", start.elapsed());
    }
}
