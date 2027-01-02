//! Asking the user about agents on a host: offering the shim and connection sharing,
//! confirming a stop or a note's deletion, the alert itself and what its jobs report back.

use std::collections::HashSet;

use egui::Id;

use crate::app::App;
use crate::app::ssh::hosts::{Done, reach};
use crate::app::ssh::sharing::SharingPrompt;
use crate::config::AgentShim;
use crate::pane::PaneId;
use crate::remote::host;
use crate::remote::{self, SshTarget};
use crate::ui::overlays::alert::{Alert, AlertChoice, AlertIcon};
use crate::ui::theme::Theme;

/// An alert about agents on a host.
#[derive(Clone, Debug)]
pub(in crate::app) enum AgentPrompt {
    /// Offer the shim on this host.
    Shim(SshTarget),
    /// End this agent or `pipeline` that `nex-host` keeps (on `target`, else this machine)?
    /// `what` names it ("Claude Code · Fix the tests").
    Stop { target: Option<SshTarget>, session: String, what: String, pipeline: bool },
    /// End the agent running as `pid` in local pane `pane`, and close the pane?
    End { pane: PaneId, pid: u32, what: String },
    /// Delete note `file` of `folder`, which the row calls `title`?
    DeleteNote { folder: crate::project_notes::Folder, file: String, title: String, identity: crate::project_notes::store::Identity },
    /// Something failed: a title and what went wrong.
    Failed(String, String),
}

/// What the alert says goes when an agent `nex-host` keeps is ended, and what doesn't.
const ENDS_WITH_IT: &str = "with the commands it's running, its sub-agents and its helpers. \
     Files it changed and its saved conversation stay.";

/// The same for one in a plain local pane: `nex-host` doesn't know that it started the agents it
/// did, so they stay.
const ENDS_WITH_LOCAL: &str = "with the commands it's running and its built-in sub-agents. \
     Agents it started through nex-host keep running. \
     Files it changed and its saved conversation stay.";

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
        if !self.refuse_moving(&folder, &file, &identity) {
            self.ssh.agent_prompt = Some(AgentPrompt::DeleteNote { folder, file, title, identity });
        }
    }

    /// Ask before stopping the agent `session` on `target`, or with none, on this machine.
    pub(in crate::app) fn confirm_stop(&mut self, target: Option<SshTarget>, session: String, what: String, pipeline: bool) {
        self.ssh.agent_prompt = Some(AgentPrompt::Stop { target, session, what, pipeline });
    }

    /// Results of the shim, stop and spawn jobs: a sub-agent's tab, toasts, and alerts when they failed.
    pub(in crate::app) fn poll_agent_jobs(&mut self, ctx: &egui::Context) {
        for (_, d) in self.ssh.remote_hosts.jobs.poll() {
            let Some(d) = d else { continue };
            match d {
                Done::Shim(target, Ok(())) => {
                    if let Some(w) = self.ssh.remote_hosts.watches.get(&target) {
                        w.set_shim(true);
                    }
                    let msg = format!("claude, codex, pi and opencode on {} now keep running after their pane closes", target.host());
                    self.toast_long(ctx, msg);
                }
                Done::Shim(target, Err(e)) => {
                    let title = format!("Couldn't set it up on {}", target.host());
                    self.ssh.agent_prompt = Some(AgentPrompt::Failed(title, e.to_string()));
                }
                Done::Stop(_, Ok(())) => {}
                Done::Stop(host, Err(e)) => {
                    self.ssh.agent_prompt = Some(AgentPrompt::Failed(format!("Couldn't delete it on {host}"), e.to_string()));
                }
                Done::Spawned { target, parent, started: Ok(session) } => self.show_sub_agent(ctx, target.as_ref(), parent, session),
                Done::Spawned { target, started: Err(e), .. } => {
                    let host = target.as_ref().map_or("this computer", SshTarget::host);
                    self.ssh.agent_prompt = Some(AgentPrompt::Failed(format!("Couldn't start a sub-agent on {host}"), e.to_string()));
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
                "claude, codex, pi and opencode started in nex's ssh panes there will keep running \
                 after their pane closes, and show up in Agents. nex adds a few marked lines to the \
                 host's shell config, which you can remove at any time."
                    .to_string(),
                "Set Up",
                Some("Not Now"),
            ),
            AgentPrompt::Stop { what, target, pipeline, .. } => {
                let what = target.as_ref().map_or(what.clone(), |t| format!("{what} on {}", t.host()));
                let (title, body) = if *pipeline {
                    ("Delete this pipeline?", format!("{what} will be ended, with the agents of its stages. Files they changed stay."))
                } else {
                    ("Delete this agent?", format!("{what} will be ended, {ENDS_WITH_IT}"))
                };
                (AlertIcon::Warning, title.to_string(), body, "Delete", Some("Cancel"))
            }
            AgentPrompt::End { what, .. } => (
                AlertIcon::Warning,
                "Delete this agent?".to_string(),
                format!("{what} will be ended and its pane closed, {ENDS_WITH_LOCAL}"),
                "Delete",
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
                let host = target.as_ref().map_or("this computer", SshTarget::host).to_string();
                let direct = target.as_ref().and_then(|t| self.ssh.remote_hosts.direct_host(t));
                self.ssh
                    .remote_hosts
                    .spawn("nex-host-kill", move || Done::Stop(host, host::kill(reach(target.as_ref(), direct.as_deref()), &session)));
            }
            (AgentPrompt::End { pane, pid, .. }, AlertChoice::Primary) => self.end_local_agent(ctx, pane, pid),
            (AgentPrompt::DeleteNote { folder, file, identity, .. }, AlertChoice::Primary) => self.delete_note(ctx, folder, file, identity),
            _ => {}
        }
    }
}
