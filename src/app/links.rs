//! Opening a `nex://agent/<host>/<agent-id>` link (`crate::link`): connect to the host if the
//! window works on one and isn't connected yet, show the Agents pane, then the agent's pane, as
//! tapping its card does. The platform hands the links over (`platform::opened_links`); this is
//! the same for every OS. A link whose host or agent turns out not to exist ends in a toast.
// TEMPORARY until open_link is written: the app part removes these two lines.
#![allow(dead_code)]

use std::time::Instant;

use crate::app::App;
use crate::link::AgentLink;

/// A link still being opened: waiting for its host to connect, or for the host's agents to
/// come in.
#[derive(Clone, Debug)]
pub(in crate::app) struct PendingLink {
    pub(in crate::app) link: AgentLink,
    /// When it arrived.
    pub(in crate::app) since: Instant,
}

impl App {
    /// Act on the links the platform opened nex with since the last frame, and carry on with
    /// one still being opened. Runs every frame, the connect screen's too.
    pub(in crate::app) fn handle_links(&mut self, ctx: &egui::Context) {
        for text in crate::platform::opened_links(ctx) {
            self.open_link(ctx, &text);
        }
        self.advance_link(ctx);
    }

    /// Start opening the link `text` (it replaces one still being opened). A text that isn't
    /// a link nex opens says why in a toast.
    pub(in crate::app) fn open_link(&mut self, _ctx: &egui::Context, _text: &str) {
        // Filled in by the app part (see the spec).
    }

    /// Take the pending link (`launch.link`) a step further: connect, wait, or show the agent.
    fn advance_link(&mut self, _ctx: &egui::Context) {
        // Filled in by the app part (see the spec).
    }
}
