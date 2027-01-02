//! `Spawn sub-agent` in an agent's menu: starting another agent of its CLI under it.

use crate::agents::model::AgentKey;
use crate::app::App;

impl App {
    /// Start an agent of the same CLI under `parent`, one `nex-host` keeps.
    pub(in crate::app) fn spawn_sub_agent(&mut self, _parent: AgentKey) {}
}
