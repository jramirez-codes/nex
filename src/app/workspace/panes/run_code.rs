//! Running a note's code block: a terminal in a new tab, in the note's folder.

use crate::app::App;
use crate::pane::PaneId;
use crate::project_notes::Folder;

impl App {
    /// Run `code` (a code block of note pane `note`, whose Run button was pressed) in a terminal
    /// in a new tab, in the note's folder on its machine. Each press opens a new tab of its
    /// own: a terminal is never reused.
    pub(in crate::app) fn run_code_block(&mut self, ctx: &egui::Context, note: PaneId, code: String) {
        let Some(folder) = self.panes.note(note).map(|n| n.folder().clone()) else { return };
        let folder = self.linked(folder);
        let tabs = self.tabs.len();
        let Some(over_ssh) = self.open_run_tab(ctx, &folder) else { return };
        let opened = (self.tabs.len() > tabs).then(|| self.focused_pane()).flatten();
        match opened.and_then(|p| self.panes.terminal_mut(p)) {
            Some(t) => t.queue_run(code, over_ssh),
            None => self.toast_long(ctx, "Couldn't open a terminal to run it in."),
        }
    }

    /// Open a tab with a shell in `folder`, on its machine. Returns whether that pane runs
    /// `ssh`, or `None` if there is no way to get there (said in a toast).
    fn open_run_tab(&mut self, ctx: &egui::Context, folder: &Folder) -> Option<bool> {
        let Some(host) = folder.host() else {
            self.open_local_run_tab(ctx, folder)?;
            return Some(false);
        };
        let dir = folder.dir.to_string_lossy().into_owned();
        if host.direct.is_some() {
            self.next_remote_cwd = Some(dir);
            self.new_tab(ctx, None, None);
            self.next_remote_cwd = None;
            return Some(false);
        }
        if self.connect.active {
            self.toast_long(ctx, "Can't run this: nex isn't connected to the note's host.");
            return None;
        }
        if !cfg!(unix) {
            self.toast_long(ctx, "Running code on an ssh host isn't supported here.");
            return None;
        }
        let command = host.target.session_command(Some(&dir));
        self.new_tab(ctx, None, Some(command));
        Some(true)
    }

    /// [`App::open_run_tab`] for a folder on this machine.
    fn open_local_run_tab(&mut self, ctx: &egui::Context, folder: &Folder) -> Option<()> {
        if self.connect.active {
            self.toast_long(ctx, "Can't run this here: the note is on another machine.");
            return None;
        }
        // A shell would start somewhere else, and the commands would run there.
        if !folder.dir.is_dir() {
            self.toast_long(ctx, "Can't run this: the note's folder is gone.");
            return None;
        }
        self.new_tab(ctx, Some(folder.dir.clone()), None);
        Some(())
    }
}
