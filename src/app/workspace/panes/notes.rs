//! Project notes in the window: opening a note pane from the Agents pane (focusing the one
//! already showing that note), making a new note, deleting one (its panes close unwritten),
//! which note the tab on screen shows, and keeping the agents' folders' notes listed
//! (`App::project_notes`).

use crate::agents::model::{AgentKind, Source};
use crate::app::App;
use crate::app::workspace::agents::opens::Opens;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;
use crate::pane::PaneId;
use crate::project_notes::Folder;
use crate::project_notes::pane::NotePane;
use crate::project_notes::store::{Host, Identity};

impl App {
    /// Open note `file` of folder `folder` in a tab of its own, or, when a pane already shows
    /// it, show that pane's tab and focus it (see [`note_pane_for`](Self::note_pane_for)). Or,
    /// as `opens` says, do either in the tab on screen.
    pub(in crate::app) fn open_note(&mut self, ctx: &egui::Context, from: PaneId, folder: Folder, file: String, opens: Opens) {
        if let Some(id) = self.note_pane_for(&folder, &file) {
            self.show_open_pane(ctx, id, opens);
            return;
        }
        let folder = self.linked(folder);
        // A pane on it would write it back once it's gone.
        if self.project_notes.is_deleting(&folder, &file) {
            self.toast_long(ctx, "That note is being deleted.");
            return;
        }
        if self.refuse_opening(&folder, &file) {
            ctx.request_repaint();
            return;
        }
        self.show_note_pane(ctx, from, NotePane::open(ctx, folder, file), opens);
    }

    /// The pane showing note `file` of folder `folder`: one whose file it is now, else one
    /// whose file it was before (a row listed under its old name), but only while the folder
    /// lists no note by that name: nex-host gives a free name to the next note made
    /// (`untitled.md` again), which is that note's and not the renamed one's. Of several
    /// panes, the one opened first.
    fn note_pane_for(&self, folder: &Folder, file: &str) -> Option<PaneId> {
        let first = |hit: &dyn Fn(&NotePane) -> bool| self.panes.notes().filter(|(_, n)| hit(n)).map(|(id, _)| id).min();
        first(&|n| n.shows(folder, file)).or_else(|| {
            let listed = self.project_notes.notes(folder).is_some_and(|notes| notes.iter().any(|n| n.file == file));
            if listed { None } else { first(&|n| n.showed(folder, file)) }
        })
    }

    /// Delete note `file` of folder `folder` (asked for already): every pane showing it closes
    /// without writing its text back (unsaved text is kept in a copy until the delete
    /// worked), the note leaves the list at once, and its file and index entry go in the
    /// background, after any save running ([`poll_project_notes`](Self::poll_project_notes)
    /// says how it went). `file` is the name it was asked for by: a save may have renamed
    /// it since.
    pub(in crate::app) fn delete_note(&mut self, ctx: &egui::Context, folder: Folder, file: String, identity: Identity) {
        if self.refuse_moving(&folder, &file, &identity) {
            ctx.request_repaint();
            return;
        }
        // The panes showing that note, whatever its file is called by now: not one showing
        // another note that has taken the name since.
        let ids: Vec<PaneId> = self.panes.notes().filter(|(_, n)| n.folder() == &folder && n.is_note(&identity, &file)).map(|(id, _)| id).collect();
        let first = ids.iter().min().and_then(|id| self.panes.note(*id));
        let file = first.map(|p| p.file().to_string()).filter(|f| !f.is_empty()).unwrap_or(file);
        let mut copies = Vec::new();
        let mut failed = None;
        for (_, pane) in self.panes.notes().filter(|(id, _)| ids.contains(id)) {
            match pane.keep_unsaved() {
                Ok(copy) => copies.extend(copy),
                Err(e) => failed = Some(e),
            }
        }
        if let Some(e) = failed {
            copies.iter().for_each(|path| _ = std::fs::remove_file(path));
            self.toast_long(ctx, format!("Didn't delete the note: its unsaved text couldn't be kept: {e}"));
            return;
        }
        let mut saves = Vec::new();
        for id in ids {
            if let Some((_, pane)) = self.panes.notes_mut().find(|(i, _)| *i == id) {
                saves.push(pane.doom());
            }
            self.close_pane(ctx, id);
        }
        let folder = self.linked(folder);
        self.project_notes.delete(ctx, folder, file, identity, saves, copies);
        ctx.request_repaint();
    }

    /// Make a note `Untitled` in folder `folder`, then open it in a tab
    /// of its own, as [`open_note`](Self::open_note) does, with the caret in its title.
    pub(in crate::app) fn new_note(&mut self, ctx: &egui::Context, from: PaneId, folder: Folder, opens: Opens) {
        let folder = self.linked(folder);
        self.show_note_pane(ctx, from, NotePane::create(ctx, folder), opens);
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

    /// Put note pane `note` on screen in a new tab of its own, shown (Back returns to the tab
    /// it was opened from), or split into the tab on screen.
    fn show_note_pane(&mut self, ctx: &egui::Context, from: PaneId, mut note: NotePane, opens: Opens) {
        note.origin = Some(from);
        let new = self.add_pane(Pane::Note(note), None);
        match self.cur_tab().filter(|_| opens == Opens::ThisTab).map(|t| self.work_spot(t)) {
            Some((target, axis)) => self.attach_split(ctx, target, axis, new),
            None => {
                let tab = self.with_sticky(Tab::new(new, new));
                let i = self.tabs.push(tab);
                self.show_tab(i);
            }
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
                    Source::Local | Source::Daemon { .. } => Folder::local(cwd.clone()),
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
        let mut listed = self.project_notes.poll();
        if listed {
            ctx.request_repaint();
        }
        for deleted in self.project_notes.poll_deleted() {
            let (folder, file, result, copies) = (deleted.folder, deleted.file, deleted.result, deleted.copies);
            // A failure leaves the note, which the next listing shows again.
            let Err(e) = result else {
                // Under the name a save gave it, a listing may have put it back meanwhile.
                self.project_notes.remove(&folder, &file);
                continue;
            };
            let host = folder.host().map(|h| h.target.host().to_string());
            let mut said = match (e.kind(), host) {
                (std::io::ErrorKind::InvalidInput, Some(host)) => {
                    format!("Couldn't delete the note: the nex-host on {host} is too old for that. Update it.")
                }
                (std::io::ErrorKind::NotFound, _) => "Couldn't find the note to delete: it was renamed or is already gone.".to_string(),
                _ => format!("Couldn't delete the note: {e}"),
            };
            for copy in copies {
                said.push_str(&format!(" Its unsaved text is in {}", copy.display()));
            }
            self.toast_long(ctx, said);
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
            listed = true;
        }
        // A name a pane's file had before that a note of the folder has now is that note's.
        if listed {
            for (_, pane) in self.panes.notes_mut() {
                if let Some(notes) = self.project_notes.notes(pane.folder()) {
                    pane.forget_names(|f| notes.iter().any(|n| n.file == f));
                }
            }
        }
        // After the panes' own jobs, so a save that just finished is seen.
        self.advance_note_moves(ctx);
        self.finish_note_moves(ctx);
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

    /// The quit, for notes: `save` saves the session, the moves under way are waited for and
    /// their panes follow them, the session is saved again if there were any, and the note
    /// panes close ([`finish_notes_on_exit`](Self::finish_notes_on_exit)), 10 s in all.
    pub(in crate::app) fn quit_notes(&mut self, mut save: impl FnMut(&mut App)) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        save(self);
        if let Some(ctx) = self.note_move.ctx()
            && self.note_move.busy()
        {
            while self.note_move.busy() && std::time::Instant::now() < end {
                self.poll_project_notes(&ctx);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            save(self);
        }
        self.finish_notes_on_exit(end.saturating_duration_since(std::time::Instant::now()));
    }

    /// On quit: close every note pane (each writes what's unsaved, on a thread of its own),
    /// then wait for those writes and for deletes and moves under way, up to `limit` in all,
    /// so a remote note's last save or a confirmed delete isn't cut off.
    pub(in crate::app) fn finish_notes_on_exit(&mut self, limit: std::time::Duration) {
        let ids: Vec<PaneId> = self.panes.notes().map(|(id, _)| id).collect();
        for id in ids {
            self.forget_pane(id);
        }
        let start = std::time::Instant::now();
        crate::project_notes::pane::finish_closes(limit);
        self.project_notes.finish_deletes(limit.saturating_sub(start.elapsed()));
    }
}
