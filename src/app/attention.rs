//! Bells and agents that want the user: answered by looking at them, or sent on as system
//! notifications.

use egui::ViewportCommand;

use crate::agents;
use crate::pane::PaneId;

use crate::app::App;

impl App {
    /// Looking at a pane (the shown tab's focused pane, window focused) answers its bell, and
    /// an agent on it that was done or needed you. Run after this frame's tab switches and
    /// before drawing, so the shown tab never flashes a dot.
    pub(in crate::app) fn clear_seen_attention(&mut self, ctx: &egui::Context) {
        let window_focused = ctx.input(|i| i.focused);
        let seen = window_focused.then(|| self.cur_tab().map(|t| t.focused)).flatten();
        if let Some(t) = seen.and_then(|id| self.panes.terminal_mut(id)) {
            t.attention = false;
        }
        self.agents.tracker.mark_seen(seen, std::time::Instant::now());
        // An agent finished or wants input while nex is in the background: flag it in the
        // dock/taskbar, as a bell does.
        if self.agents.tracker.take_alerted() && !window_focused {
            flag_in_taskbar(ctx);
        }
        self.send_agent_notifications(window_focused, seen);
    }

    /// With `system-notifications` on, a system notification for each agent that started
    /// needing you and each pipeline run that finished, unless it's on screen. Off, the
    /// notifier starts over, so turning it on doesn't send what was already so.
    fn send_agent_notifications(&mut self, focused: bool, pane: Option<PaneId>) {
        if !self.cfg.system_notifications {
            self.agents.notifier = agents::notify::Notifier::default();
            return;
        }
        // What's so the first time it sees the list isn't news: wait until the agents' files
        // have been read, or an agent already asking you something would read as idle first
        // and then seem to start asking.
        if !self.agents.notifier.started() && !self.agents.local_reads.caught_up() {
            return;
        }
        let looking = agents::notify::Looking { focused, agents_tab: self.tabs.home_shown() && !self.home_is_files(), pane };
        let list = self.agents.tracker.agents();
        for note in self.agents.notifier.update(list, list.generation(), looking) {
            crate::platform::notify(&note.title, &note.body);
        }
    }
}

/// Flag the window in the dock/taskbar: something in it wants the user while they are elsewhere.
pub(in crate::app) fn flag_in_taskbar(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
}
