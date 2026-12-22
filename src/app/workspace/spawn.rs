//! Starting a pane's shell: here, or on the host the window is connected to.

use std::path::PathBuf;

use egui::Rect;

use crate::app::App;
use crate::app::workspace::draw::metrics::cell_px;
use crate::app::workspace::panes::Pane;
use crate::pane::PaneId;
use crate::terminal::Terminal;

impl App {
    /// Spawn a shell sized for `card`, so its first output is already laid out correctly
    /// (on the connected host, where the window is a thin client).
    /// `font_size` is the new pane's own zoom level (`None` = config default). `command` runs
    /// instead of the shell.
    pub(in crate::app) fn spawn_pane(
        &mut self,
        ctx: &egui::Context,
        cwd: Option<PathBuf>,
        command: Option<Vec<String>>,
        card: Rect,
        font_size: Option<f32>,
    ) -> Option<PaneId> {
        let id = self.alloc_pane_id();
        self.spawn_pane_as(ctx, id, cwd, command, card, font_size)
    }

    /// [`spawn_pane`](Self::spawn_pane) under the given `id` (a fresh one, or one the
    /// session restore reserved), which it returns on success.
    pub(in crate::app) fn spawn_pane_as(
        &mut self,
        ctx: &egui::Context,
        id: PaneId,
        cwd: Option<PathBuf>,
        command: Option<Vec<String>>,
        card: Rect,
        font_size: Option<f32>,
    ) -> Option<PaneId> {
        if self.connect.active {
            return self.spawn_remote_pane(ctx, id, card, font_size);
        }
        let m = self.metrics_for(ctx, font_size.unwrap_or(self.cfg.font_size));
        let size = self.grid_for(card, ctx.pixels_per_point(), m);
        let cell_px = cell_px(ctx, m);
        let spawned = match self.launch.early_terminal.take() {
            Some(mut t) => {
                t.resize(size, cell_px);
                t.attach(ctx);
                Ok(t)
            }
            None => {
                let command = command.or_else(|| self.launch.first_command.take());
                Terminal::spawn(id, &self.cfg, command, cwd, size, cell_px, ctx)
            }
        };
        match spawned {
            Ok(t) => {
                self.insert_pane(id, Pane::Terminal(t), font_size);
                Some(id)
            }
            Err(e) => {
                eprintln!("nex: failed to spawn shell: {e}");
                None
            }
        }
    }

    /// A pane on the host the window is connected to: a shell it left there (see
    /// `App::adopt`), else a new one in the focused pane's folder there. `RemotePane` and
    /// `Terminal::spawn_remote` exist on unix only, so this keeps its type gate.
    #[cfg(unix)]
    fn spawn_remote_pane(&mut self, ctx: &egui::Context, id: PaneId, card: Rect, font_size: Option<f32>) -> Option<PaneId> {
        let host = self.connect.host.clone()?;
        let cwd = self.next_remote_cwd.take().or_else(|| self.focused_pane().and_then(|id| self.pane_remote_cwd(id)));
        // An agent picked in the Agents pane stays running when its pane closes; a shell
        // doesn't.
        let (session, keep) = match self.launch.attach_next.clone() {
            Some(agent) => (Some(agent), true),
            None => (self.launch.adopt.pop(), false),
        };
        let session = std::sync::Arc::new(std::sync::Mutex::new(session));
        let m = self.metrics_for(ctx, font_size.unwrap_or(self.cfg.font_size));
        let size = self.grid_for(card, ctx.pixels_per_point(), m);
        let remote = crate::terminal::RemotePane { host, session, keep, command: self.launch.launch_next.take() };
        match Terminal::spawn_remote(&self.cfg, remote, cwd, size, cell_px(ctx, m), ctx) {
            Ok(t) => {
                self.insert_pane(id, Pane::Terminal(t), font_size);
                Some(id)
            }
            Err(e) => {
                eprintln!("nex: failed to open a pane on the host: {e}");
                None
            }
        }
    }

    /// Remote panes need a unix socket pair (see `terminal/remote.rs`).
    #[cfg(not(unix))]
    fn spawn_remote_pane(&mut self, _ctx: &egui::Context, _id: PaneId, _card: Rect, _font_size: Option<f32>) -> Option<PaneId> {
        None
    }
}

#[cfg(test)]
mod tests {
    use egui::Rect;

    use crate::app::tests::{DESKTOP, TestApp};
    use crate::app::workspace::panes::Pane;
    use crate::config::Config;

    #[test]
    fn spawn_pane_as_opens_a_terminal_under_the_given_id() {
        let mut h = TestApp::new(Config::default(), DESKTOP);
        h.frames(2);
        let next = h.app.next_id;
        let id = next + 100;
        let ctx = h.ctx.clone();
        let card = Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(600.0, 400.0));
        let got = h.app.spawn_pane_as(&ctx, id, Some(std::env::temp_dir()), None, card, None);
        assert_eq!(got, Some(id));
        assert!(h.app.panes.is_terminal(id));
        assert_eq!(h.app.next_id, next, "the id counter stays where it was");
    }

    #[test]
    fn add_pane_as_keeps_a_pane_under_the_given_id() {
        let mut h = TestApp::new(Config::default(), DESKTOP);
        h.frames(2);
        let next = h.app.next_id;
        let id = next + 100;
        h.app.add_pane_as(id, Pane::Agents(crate::agents::AgentsPane::new()), None);
        assert!(h.app.panes.get(id).is_some());
        assert_eq!(h.app.next_id, next, "the id counter stays where it was");
    }
}
