//! What happens when the last tab goes: the window closes, or a thin client opens a new
//! shell in its place.

use std::time::{Duration, Instant};

use egui::ViewportCommand;

use crate::pane::PaneId;

use crate::app::App;
use crate::app::workspace;

/// A new shell opened in place of an ended last tab (`App::replace_ended_tab`) that ends
/// within this long isn't replaced again.
const REPLACE_WINDOW: Duration = Duration::from_secs(5);

impl App {
    /// Close the window once no tabs are left. With only the Files tab left (or an Agents tab
    /// with a terminal or explorer split into it), show it. Returns `true` if the window is
    /// closing.
    pub(in crate::app) fn close_if_empty(&mut self, ctx: &egui::Context) -> bool {
        if self.tabs.is_empty() {
            // A home tab still being restored keeps the window if its panes would.
            self.open_home_pending_panes(ctx);
        }
        if self.tabs.is_empty() && !self.home_keeps_window() {
            if self.replace_ended_tab(ctx) {
                return false;
            }
            if self.forgets_session_when_empty() {
                self.forget_session();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return true;
        }
        self.session.had_tabs = true;
        false
    }

    /// A thin client (Android, `--remote`) whose last tab ended on the host without the user
    /// closing it: its agent was stopped from another connection while the phone slept, or
    /// its shell was killed. Rather than close the window (which an Android app can't open
    /// again without being restarted), open a new shell on the host in its place. Should that
    /// one end right away too, go back to the connect screen instead of trying again and
    /// again. Returns `true` if the window stays open.
    fn replace_ended_tab(&mut self, ctx: &egui::Context) -> bool {
        let Some(host) = self.connect.host.clone().filter(|_| self.connect.active && !self.session.closed_by_user) else { return false };
        let now = Instant::now();
        let again = self.connect.replaced_at.is_some_and(|at| now.duration_since(at) < REPLACE_WINDOW);
        self.connect.replaced_at = Some(now);
        if !again {
            self.new_tab(ctx, None, None);
        }
        if self.tabs.is_empty() {
            self.connect.say(format!("The shell on {} ended right away. Connect to try again.", host.server.host));
        }
        true
    }

    /// What `mark_session_dirty` watches for a pane or tab coming or going, or another tab
    /// showing: cheap to build every frame.
    pub(in crate::app) fn layout_fingerprint(&self) -> (usize, bool, PaneId, usize, Option<workspace::tab_set::Shown>) {
        let panes = self.tabs.all().map(|t| t.root.len()).sum();
        (self.tabs.len(), self.tabs.home().is_some(), self.next_id, panes, self.tabs.shown())
    }
}
