//! `Spawn sub-agent` in an agent's menu: starting another agent of its CLI under it, with no
//! task, and the tab that opens on it. The start runs on a background job
//! (`remote::host::start_under`), so a tab opens only on one that is up.

use crate::agents::model::{AgentKey, Source};
use crate::app::App;
use crate::app::workspace::agents::opens::Opens;
use crate::pane::PaneKind;
use crate::remote::SshTarget;

impl App {
    /// Start an agent of the same CLI under `parent`, one `nex-host` keeps, in its folder on
    /// its machine. [`show_sub_agent`](Self::show_sub_agent) follows once it is up, else an alert.
    pub(in crate::app) fn spawn_sub_agent(&mut self, parent: AgentKey) {
        let Some(agent) = self.agents.tracker.agents().iter().find(|a| a.pane == parent) else { return };
        let Some(cli) = agent.kind.cli() else { return };
        let (target, session) = match agent.source.clone() {
            Source::Remote { target, session, .. } => (Some(target), session),
            Source::Daemon { session, .. } => (None, session),
            Source::Local | Source::Sub { .. } => return,
        };
        self.ssh.remote_hosts.start_sub_agent(target, session, cli, parent);
    }

    /// Sub-agent `session` of card `parent` is up on `target` (else this machine): open a tab
    /// on it, and unfold its parent's card in every Agents pane.
    pub(in crate::app) fn show_sub_agent(&mut self, ctx: &egui::Context, target: Option<&SshTarget>, parent: AgentKey, session: String) {
        let cwd = self.agents.tracker.agents().iter().find(|a| a.pane == parent).and_then(|a| a.cwd.clone());
        self.open_attached(ctx, target, session, cwd, Opens::OwnTab);
        let panes: Vec<_> = self.panes.ids(PaneKind::Agents).collect();
        for id in panes {
            if let Some(a) = self.panes.agents_mut(id) {
                a.unfold(parent);
            }
        }
    }
}
