//! Project notes in the window: opening a note pane from the Agents pane (focusing the one
//! already showing that note), making a new note, which note the tab on screen shows, and
//! keeping the agents' folders' notes listed (`App::project_notes`).

use crate::agents::model::{AgentKind, Source};
use crate::app::App;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tab::Tab;
use crate::pane::{Axis, PaneId};
use crate::project_notes::Folder;
use crate::project_notes::pane::NotePane;
use crate::project_notes::store::Host;

impl App {
    /// Open note `file` of folder `folder` in a pane beside `from` (the Agents pane that
    /// asked), or focus the pane already showing it.
    pub(in crate::app) fn open_note(&mut self, ctx: &egui::Context, from: PaneId, folder: Folder, file: String) {
        let shown = self.panes.notes().find(|(_, n)| *n.folder() == folder && n.file() == file).map(|(id, _)| id);
        if let Some(id) = shown {
            self.focus_pane(id);
            return;
        }
        let folder = self.linked(folder);
        self.show_note_pane(ctx, from, NotePane::open(ctx, folder, file));
    }

    /// Make a note `Untitled` in folder `folder`, then open it as
    /// [`open_note`](Self::open_note) does, with the caret in its title.
    pub(in crate::app) fn new_note(&mut self, ctx: &egui::Context, from: PaneId, folder: Folder) {
        let folder = self.linked(folder);
        self.show_note_pane(ctx, from, NotePane::create(ctx, folder));
    }

    /// `folder` with its host reached the way it is now: over the window's own connection
    /// when the host is the one the window is connected to (Android, `--remote`), else `ssh`.
    /// The Agents pane names folders by host only, so a pane's first read would otherwise try
    /// `ssh` where there is none.
    pub(in crate::app) fn linked(&self, mut folder: Folder) -> Folder {
        if let crate::project_notes::store::Place::Host(host) = &mut folder.place {
            host.direct = self.ssh.remote_hosts.direct_host(&host.target);
        }
        folder
    }

    /// Put note pane `note` on screen: split off `from` on a desktop, a tab of its own in the
    /// touch layout (Back returns to the tab it was opened from).
    fn show_note_pane(&mut self, ctx: &egui::Context, from: PaneId, mut note: NotePane) {
        note.origin = Some(from);
        let new = self.add_pane(Pane::Note(note), None);
        if self.cfg.sidebar() {
            let tab = self.with_sticky(Tab::new(new, new));
            let i = self.tabs.push(tab);
            self.show_tab(i);
        } else {
            self.attach_split(ctx, from, Axis::Horizontal, new);
        }
        self.mark_session_dirty();
    }

    /// The note (folder, file) a note pane of the tab on screen shows, the focused pane's
    /// first: the Agents pane highlights its row.
    pub(in crate::app) fn shown_note(&self) -> Option<(Folder, String)> {
        let tab = self.cur_tab()?;
        let note = |id: PaneId| self.panes.note(id).map(|n| (n.folder().clone(), n.file().to_string()));
        note(tab.focused).or_else(|| tab.root.panes().into_iter().find_map(note))
    }

    /// Keep the agents' folders' notes listed, once per process poll: every folder an agent
    /// works in, on this machine or another (a pipeline has none of its own, a sub-agent
    /// shares its parent's), each once.
    pub(in crate::app) fn watch_project_notes(&mut self, ctx: &egui::Context) {
        let mut dirs: Vec<Folder> = Vec::new();
        for agent in self.agents.tracker.agents().iter() {
            if agent.kind == AgentKind::Pipeline {
                continue;
            }
            if let Some(cwd) = &agent.cwd {
                let folder = match &agent.source {
                    Source::Local => Folder::local(cwd.clone()),
                    Source::Remote { target, .. } => {
                        let direct = self.ssh.remote_hosts.direct_host(target);
                        Folder::remote(Host { target: target.clone(), direct }, cwd.clone())
                    }
                    _ => continue,
                };
                if !dirs.contains(&folder) {
                    dirs.push(folder);
                }
            }
        }
        self.project_notes.watch(ctx, dirs);
        self.poll_project_notes(ctx);
    }

    /// What lands every frame, with nothing but `Job::poll`s: a listing that finished, and
    /// each note pane's loads and saves. A save goes into the library at once; a note
    /// renamed by its new title (or made just now) is a change to the session.
    pub(in crate::app) fn poll_project_notes(&mut self, ctx: &egui::Context) {
        if self.project_notes.poll() {
            ctx.request_repaint();
        }
        let mut renamed = false;
        let mut puts = Vec::new();
        for (_, pane) in self.panes.notes_mut() {
            if let Some(target) = pane.folder().host().map(|h| h.target.clone()) {
                pane.relink(self.ssh.remote_hosts.direct_host(&target));
            }
            let file = pane.file().to_string();
            if let Some((old, note)) = pane.poll(ctx) {
                puts.push((pane.folder().clone(), old, note));
            }
            renamed |= pane.file() != file;
        }
        for (dir, old, note) in puts {
            self.project_notes.put(&dir, &old, note);
        }
        if renamed {
            self.mark_session_dirty();
            ctx.request_repaint();
        }
        // A closed note pane whose text couldn't be saved kept a copy here: say where.
        for report in crate::project_notes::pane::take_close_reports() {
            self.toast_long(ctx, report);
        }
        // Copies an earlier run kept (it quit before a host took the text): said once a start.
        static LEFTOVERS: std::sync::Once = std::sync::Once::new();
        LEFTOVERS.call_once(|| {
            if let Some(line) = crate::project_notes::pane::leftover_copies() {
                self.toast_long(ctx, line);
            }
        });
    }

    /// On quit: close every note pane (each writes what's unsaved, on a thread of its own),
    /// then wait for those writes, up to 10 s, so a remote note's last save isn't cut off.
    pub(in crate::app) fn finish_notes_on_exit(&mut self) {
        let ids: Vec<PaneId> = self.panes.notes().map(|(id, _)| id).collect();
        for id in ids {
            self.forget_pane(id);
        }
        crate::project_notes::pane::finish_closes(std::time::Duration::from_secs(10));
    }
}
