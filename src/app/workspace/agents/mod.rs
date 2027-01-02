//! Agents panes in the workspace: opening and closing Agents panes and the Agents tab, and
//! jumping to an agent (or opening a pane on one). A sub-agent has no terminal: its tab runs
//! a follower of its transcript (`nex_host::transcript`), here for an agent in a local pane,
//! over ssh (`nex-host subagent`) for one on a host. Finding the agents is `tracking.rs`;
//! this file is what the user does with them. The agents a `nex-host` keeps (on a host or this
//! machine) are turned into cards in `hosted.rs`; `spawn_sub.rs` starts one under another.
//! Which tab what is picked opens in is `opens.rs`. Its tests are `tests.rs`.

use std::path::PathBuf;

use crate::agents::model::{AgentKey, AgentKind, DAEMON_HOST, Source, Viewing, remote_key};
use crate::agents::{AgentsPane, local};
use crate::pane::{Axis, PaneId, PaneKind};
use crate::remote::SshTarget;

use crate::app::App;
use crate::app::ssh::hosts::AgentPrompt;
use crate::app::workspace::agents::opens::Opens;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;

mod hosted;
pub(in crate::app) mod opens;
mod spawn_sub;
#[cfg(test)]
mod tests;
pub(in crate::app) mod tracking;

/// How long an agent ended in a local pane has to finish before it is killed.
#[cfg(unix)]
const END_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

impl App {
    /// Whether the title bar (or sidebar) label is the Agents one this frame: it is unless
    /// the special tab is showing a file explorer (opened with `--explorer` or a folder).
    pub(in crate::app) fn shows_agents_label(&self) -> bool {
        !self.home_is_files()
    }

    /// Whether the special tab holds a file explorer rather than an Agents pane.
    pub(in crate::app) fn home_is_files(&self) -> bool {
        let has = |t: &Tab, kind| t.root.iter().any(|id| self.pane_kind(id) == Some(kind));
        self.tabs.home().is_some_and(|t| has(t, PaneKind::Explorer) && !has(t, PaneKind::Agents))
    }

    /// Whether the special tab is worth keeping the window open for once the terminal tabs
    /// are gone: it has a terminal, a file explorer or a note (an Agents pane alone has
    /// nothing left to watch).
    pub(in crate::app) fn home_keeps_window(&self) -> bool {
        self.tabs.home().is_some_and(|t| t.root.iter().any(|id| self.pane_kind(id).is_some_and(PaneKind::keeps_window)))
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
        let marked = |p: &PaneId| self.panes.is_terminal(*p);
        let mut panes = if tab.zoomed { vec![tab.focused] } else { tab.root.panes() };
        panes.retain(marked);
        let pinned = panes.iter().copied().filter(|p| self.is_sticky(*p)).collect();
        let primary = if tab.focused == id {
            self.panes.agents(id).and_then(|a| a.origin).filter(|o| tab.contains(*o)).or(tab.last_terminal)
        } else {
            Some(tab.focused)
        };
        Viewing { panes, primary: primary.filter(marked), pinned }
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
        if self.tabs.home_shown() {
            self.tabs.leave_home();
            return;
        }
        if self.tabs.home().is_none() {
            let tab = match self.sticky.ids().into_iter().find(|&id| self.panes.agents(id).is_some()) {
                // The pinned Agents pane already shows every agent: a second one would repeat it.
                Some(pinned) => self.with_sticky(Tab::new(pinned, pinned)),
                None => {
                    let id = self.add_pane(Pane::Agents(AgentsPane::new()), None);
                    self.with_sticky(Tab::new(id, id))
                }
            };
            self.tabs.set_home(tab);
            self.track_agents();
        }
        self.tabs.show_home();
    }

    /// Show the agent behind card `key`: jump to its pane, or, for an agent `nex-host` keeps
    /// (on an ssh host, or this machine) that no pane shows, open a tab attached to it. A sub-agent's is the tab following its
    /// transcript: the one already open on it, else a new one.
    pub(in crate::app) fn focus_agent(&mut self, ctx: &egui::Context, key: AgentKey) {
        self.open_agent(ctx, key, Opens::OwnTab);
    }

    /// [`focus_agent`](Self::focus_agent), in a tab of its own or the one on screen (`opens`).
    pub(in crate::app) fn open_agent(&mut self, ctx: &egui::Context, key: AgentKey, opens: Opens) {
        if let AgentKey::Pane(p) = key {
            self.show_open_pane(ctx, p, opens);
            return;
        }
        let Some(agent) = self.agents.tracker.agents().iter().find(|a| a.pane == key) else { return };
        if let Source::Sub { lead, id, .. } = agent.source.clone() {
            return self.open_sub_agent(ctx, key, lead, &id, opens);
        }
        if let Source::Daemon { session, pane, .. } = agent.source.clone() {
            let cwd = agent.cwd.clone();
            match pane {
                Some(p) => self.show_open_pane(ctx, p, opens),
                None => self.open_attached(ctx, None, session, cwd, opens),
            }
            return;
        }
        let Source::Remote { target, session, pane, .. } = agent.source.clone() else { return };
        match pane {
            Some(p) => self.show_open_pane(ctx, p, opens),
            None => self.open_attached(ctx, Some(&target), session, None, opens),
        }
    }

    /// Open a terminal attached to agent `session` of the `nex-host` on `target`, else of this
    /// machine's (starting in `cwd`). Closing it leaves the agent running.
    fn open_attached(&mut self, ctx: &egui::Context, target: Option<&SshTarget>, session: String, cwd: Option<PathBuf>, opens: Opens) {
        match target {
            None => {
                let bin = self.ssh.remote_hosts.local_bin().to_string_lossy().into_owned();
                self.open_agent_terminal(ctx, cwd.filter(|d| d.is_dir()), Some(vec![bin, "attach".into(), session]), opens);
            }
            Some(_) if self.connect.active => {
                // On the host the window is connected to: a pane attached to the session,
                // which closing only detaches.
                self.launch.attach_next = Some(session);
                self.open_agent_terminal(ctx, None, None, opens);
                self.launch.attach_next = None;
            }
            Some(target) => {
                self.open_agent_terminal(ctx, None, Some(target.attach_command(&session)), opens);
            }
        }
        self.track_agents();
    }

    /// Show sub-agent `id` (card `key`) of the agent with card `lead`: focus the tab already
    /// following it, else open one, like a pipeline stage's: a terminal tab, closing which
    /// only closes the view. Should none open, its agent's pane is shown instead, where it is.
    fn open_sub_agent(&mut self, ctx: &egui::Context, key: AgentKey, lead: AgentKey, id: &str, opens: Opens) {
        if let Some(&p) = self.agents.sub_views.get(&key)
            && self.panes.is_terminal(p)
        {
            self.show_open_pane(ctx, p, opens);
            return;
        }
        let Some(lead_agent) = self.agents.tracker.agents().iter().find(|a| a.pane == lead).cloned() else { return };
        let opened = match &lead_agent.source {
            Source::Remote { session, .. } if self.connect.active => {
                self.launch.launch_next = Some(vec!["sh".into(), "-c".into(), crate::remote::subagent_script(session, id)]);
                let opened = self.open_agent_terminal(ctx, None, None, opens);
                self.launch.launch_next = None;
                opened
            }
            Source::Remote { target, session, .. } => self.open_agent_terminal(ctx, None, Some(target.subagent_command(session, id)), opens),
            Source::Daemon { session, .. } => {
                let command = vec!["sh".into(), "-c".into(), crate::remote::local_subagent_script(session, id)];
                self.open_agent_terminal(ctx, lead_agent.cwd.clone().filter(|d| d.is_dir()), Some(command), opens)
            }
            Source::Local => {
                let Some(command) = lead.pane().and_then(|p| self.local_follower(p, id)) else { return self.focus_agent(ctx, lead) };
                self.open_agent_terminal(ctx, lead_agent.cwd.clone(), Some(command), opens)
            }
            Source::Sub { .. } => return self.focus_agent(ctx, lead),
        };
        match opened {
            Some(p) => {
                // Titled with its task: the follower sets the terminal's title to it.
                self.agents.sub_views.insert(key, p);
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

    /// `Delete` on card `key`: ask before ending its agent (or pipeline). A sub-agent inside
    /// another agent's process can't be ended on its own.
    pub(in crate::app) fn dismiss_agent(&mut self, key: AgentKey) {
        let Some(agent) = self.agents.tracker.agents().iter().find(|a| a.pane == key) else { return };
        let what = format!("{} \u{00b7} {}", agent.kind.label(), agent.name);
        let pipeline = agent.kind == AgentKind::Pipeline;
        match agent.source.clone() {
            Source::Remote { target, session, .. } => self.confirm_stop(Some(target), session, what, pipeline),
            Source::Daemon { session, .. } => self.confirm_stop(None, session, what, pipeline),
            Source::Local => {
                let Some(pane) = key.pane() else { return };
                if let Some(pid) = self.local_agent_pid(pane) {
                    self.ssh.agent_prompt = Some(AgentPrompt::End { pane, pid, what });
                }
            }
            Source::Sub { .. } => {}
        }
    }

    /// The pid of the agent in the foreground of local pane `pane`, if one is: asked of the OS
    /// now, as the last process poll can be seconds old.
    fn local_agent_pid(&mut self, pane: PaneId) -> Option<u32> {
        let t = self.panes.terminal_mut(pane)?;
        t.refresh_process_info();
        let (pid, argv) = t.foreground_job()?;
        AgentKind::detect(&t.process, argv).map(|_| pid)
    }

    /// End the agent running as `pid` in local pane `pane`, with all it started, and close the
    /// pane. Nothing when it ended while the alert was up: the pane is someone's shell again.
    pub(in crate::app) fn end_local_agent(&mut self, ctx: &egui::Context, pane: PaneId, pid: u32) {
        if self.local_agent_pid(pane) != Some(pid) {
            return;
        }
        // Before the pane goes: its hangup would end the agent, and what it started couldn't be
        // found from it any more.
        #[cfg(unix)]
        nex_host::tree::end_tree(pid, END_GRACE);
        self.close_pane(ctx, pane);
        self.track_agents();
    }

    /// On quit: what a deleted agent left behind is killed now, not when its grace is over, as
    /// nothing of nex is there to do it then.
    pub(in crate::app) fn finish_ending_agents() {
        #[cfg(unix)]
        nex_host::tree::finish_kills(std::time::Duration::from_secs(1));
    }

    /// What the toast says when pane `id` closes while it shows an agent `nex-host` keeps, on
    /// an ssh host or this machine: it keeps running there.
    pub(in crate::app) fn detach_notice(&self, id: PaneId) -> Option<String> {
        let t = self.panes.terminal(id)?;
        let kind_of = |host: &str, session: &str| {
            let agent = self.agents.tracker.agents().iter().find(|a| a.pane == remote_key(host, session));
            agent.map_or("The agent", |a| a.kind.label())
        };
        if let Some(session) = t.local_agent() {
            return Some(format!("{} keeps running \u{00b7} reopen it from Agents", kind_of(DAEMON_HOST, &session)));
        }
        let (host, session) = match &t.remote {
            Some(remote) if remote.keep => {
                let session = remote.session.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
                (crate::app::ssh::hosts::direct_target(&remote.host).host().to_string(), session)
            }
            Some(_) => return None,
            None => (t.last_ssh_target()?.host().to_string(), t.remote_agent()?),
        };
        let what = kind_of(&host, &session);
        Some(format!("{what} keeps running on {host} \u{00b7} reopen it from Agents"))
    }

    /// Show pane `pane`: its tab, focused.
    pub(in crate::app) fn focus_pane(&mut self, pane: PaneId) {
        if let Some(i) = self.tabs.iter().position(|t| t.contains(pane)) {
            // The sticky pane is in every tab: stay on the shown one if it can.
            if !self.cur_tab().is_some_and(|t| t.contains(pane)) {
                self.show_tab(i);
            }
        } else if self.tabs.home().is_some_and(|t| t.contains(pane)) {
            self.tabs.show_home();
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
