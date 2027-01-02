//! Agents on ssh hosts (see `remote::host`): which hosts are watched, remembering the ones
//! with agents between runs, putting `nex-host`'s shim on them (see `nex-host/src/agent_setup/shim.rs`),
//! offering connection sharing for hosts that want a password, stopping an agent and
//! starting one under another.
//!
//! A host is watched while a pane is connected to it, or while it has agents. Hosts with
//! agents, and hosts where the shim was declined, are saved next to the session file
//! (`agent-hosts.json`), so detached agents are back in the Agents pane after restarting nex,
//! before any pane connects to their host again.
//!
//! This machine's own `nex-host` is watched apart from the hosts ([`Hosts::sync_local`]):
//! whenever it's installed, whatever `ssh-agents` says, except in a window on another host.
//!
//! Start here, at [`Hosts`], which watches them. Children: `prompts` (asking the user),
//! `notes` (the notice for a host that isn't working), `saved` (`agent-hosts.json`) and
//! `tests`.

mod notes;
mod prompts;
mod saved;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nex_host::clis::Cli;

use crate::agents::model::AgentKey;
use crate::jobs::Jobs;
use crate::remote::host::{self, HostError, Reach, Snapshot, State, Watch};
use crate::remote::ssh::host::RemoteHost;
use crate::remote::{RemoteError, SshTarget};

pub(in crate::app) use prompts::AgentPrompt;
use saved::{load, save};

/// A background job's result.
enum Done {
    Shim(SshTarget, Result<(), HostError>),
    Stop(String, Result<(), HostError>),
    /// A sub-agent started under card `parent`, on `target` (else this machine): its session.
    Spawned {
        target: Option<SshTarget>,
        parent: AgentKey,
        started: Result<String, HostError>,
    },
}

/// How a job reaches the `nex-host` on `target` (none: this machine's), which is the window's
/// own host when `direct` is given.
fn reach<'a>(target: Option<&'a SshTarget>, direct: Option<&'a RemoteHost>) -> Reach<'a> {
    match (target, direct) {
        (_, Some(direct)) => Reach::Direct(direct),
        (Some(target), None) => Reach::Ssh(target),
        (None, None) => Reach::Local,
    }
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
    /// The watch on this machine's own `nex-host`, apart from `watches` (see [`Self::sync_local`]).
    local: Option<Watch>,
    /// This machine's `nex-host`, when a test puts it elsewhere.
    local_bin: Option<PathBuf>,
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

    /// Where this machine's `nex-host` is installed. Tests never find the real one.
    pub(in crate::app) fn local_bin(&self) -> PathBuf {
        if let Some(bin) = &self.local_bin {
            return bin.clone();
        }
        let home = if cfg!(test) { None } else { crate::platform::home_dir() };
        home.unwrap_or_else(|| PathBuf::from("/nonexistent")).join(".nex/bin/nex-host")
    }

    /// Watch this machine's `nex-host` when it's installed, unless the window is on another
    /// host (`remote_window`). `ssh-agents` doesn't turn it off.
    pub(in crate::app) fn sync_local(&mut self, remote_window: bool) {
        let wanted = crate::platform::LOCAL_AGENTS && !remote_window && self.local_bin().is_file();
        if !wanted {
            self.local = None;
        } else if self.local.is_none() {
            // Tests never connect anywhere.
            self.local = Some(if cfg!(test) { Watch::fake(Snapshot::default()) } else { Watch::start_local(self.waker()) });
        }
    }

    /// What `read` makes of this machine's `nex-host` snapshot, if it's watched. `read` runs
    /// with the snapshot locked: only look.
    pub(in crate::app) fn with_local_snapshot<R>(&self, read: impl FnOnce(&Snapshot) -> R) -> Option<R> {
        self.local.as_ref().map(|w| w.with_snapshot(read))
    }

    /// Watch a fake `nex-host` installed at `bin` and showing `snapshot`, as
    /// [`watch_fake`](Self::watch_fake) does an ssh host.
    #[cfg(all(test, unix))]
    pub(in crate::app) fn watch_fake_local(&mut self, bin: PathBuf, snapshot: Snapshot) -> impl Fn() + use<> {
        self.local_bin = Some(bin);
        self.local = Some(Watch::fake(snapshot));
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

    /// Run `job` on a worker thread; its result comes back through [`App::poll_agent_jobs`](crate::app::App::poll_agent_jobs).
    fn spawn(&mut self, name: &str, job: impl FnOnce() -> Done + Send + 'static) {
        self.jobs.push(name, Repaint(self.ctx.clone()), (), job);
    }

    /// Start an agent of `cli` under `session` (card `parent`) on `target`, else this machine.
    pub(in crate::app) fn start_sub_agent(&mut self, target: Option<SshTarget>, session: String, cli: Cli, parent: AgentKey) {
        let direct = target.as_ref().and_then(|t| self.direct_host(t));
        self.spawn("nex-host-spawn", move || {
            let started = host::start_under(reach(target.as_ref(), direct.as_deref()), cli, &session);
            Done::Spawned { target, parent, started }
        });
    }

    fn start_shim_install(&mut self, target: SshTarget) {
        self.offered.insert(target.clone());
        self.spawn("nex-host-shim", move || {
            let r = host::install_shim(&target);
            Done::Shim(target, r)
        });
    }
}

/// The host the window is connected to itself, as an [`SshTarget`]: how the Agents pane names
/// hosts.
pub(in crate::app) fn direct_target(host: &RemoteHost) -> SshTarget {
    let s = &host.server;
    let opts = if s.port == 22 { Vec::new() } else { vec!["-p".into(), s.port.to_string()] };
    SshTarget { opts, destination: format!("{}@{}", s.user, s.host) }
}
