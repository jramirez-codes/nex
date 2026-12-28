//! The note pane: one note of one folder in the live-preview editor, from the top of the page
//! (no header: the note's own first heading is its title), saving to the file as you type.
//! A notice row takes the top of the page only while there is something to say (a failed
//! save) and, on a phone, for the back chevron.
//!
//! The file work all runs in background jobs: reading the note when the pane opens, making
//! a new one, saving 600 ms after the last change, and looking again every 2 s for a change
//! made outside nex (an agent writing to the note). The one disk write on the frame loop is
//! the save when a pane with unsaved changes is closed (which first waits for a save already
//! running, so the text lands under that save's file name); that is for a note on this machine
//! only.
//!
//! The note's folder is a [`Folder`]: on this machine, or on an ssh host, where every read and
//! write goes through that host's nex-host (`store`). Nothing for a remote note runs on the
//! frame, not even its last write when the pane is closed (that goes to a thread of its own). A
//! lost connection keeps the text and the notice row says so; saves are tried again every few
//! seconds. A first read that fails for any reason but the file being gone (the host can't be
//! reached) leaves the pane waiting, showing why, and is tried again; what is typed meanwhile is
//! played in once the text is (a note on this machine that can't be read opens empty, with the
//! reason in the notice row, and is not retried). A new link to the host tries what waits again at
//! once.
//!
//! A close that can't be written anywhere (the host is offline, the disk is full) keeps the text
//! in a file of its own under nex's state folder and reports it ([`take_close_reports`]);
//! [`finish_closes`] lets the app wait for the close threads when it quits.
//!
//! A save never overwrites what someone else wrote since the pane last read the file: it
//! writes only over the text it read (`store::save_over`). A change made outside, seen by a
//! re-read or a refused save, is merged with what was typed here (`merge`) and the result
//! saved the same way; nothing is asked, and closing the pane merges too. A file found emptied
//! is looked at once more first, as a tool may be in the middle of writing it. A file that was
//! renamed or removed under the pane is found again by its start time and author, or made anew
//! from the editor's text.
//!
//! - `load`: the first read, re-reads, and input that came before the text.
//! - `save`: the save cycle, and taking in changes made outside.
//! - `seen`: the lines an agent changed, highlighted until they're read.
//! - `input`: keys, typing, the clipboard, the selection and the Reading aid.
//! - `paint`: drawing the pane.
//! - `notice`: the notice row.
//! - `close`: a closing pane's last write.
//! - `delete`: letting go of a note being deleted.
//! - `copies`: copies kept on this machine of text that couldn't be written, or might not be.
//!
//! Start with [`NotePane`] here, then `load` and `save`: a note's text comes in through one
//! and goes out through the other.

mod close;
mod copies;
mod delete;
mod input;
mod load;
mod moving;
pub use moving::Handover;
mod notice;
mod paint;
mod save;
mod seen;
#[cfg(test)]
mod tests;

pub use close::{finish_closes, take_close_reports, wait_closes};
pub use copies::leftover_copies;
pub use delete::Doomed;
pub use paint::{NoteAction, NotePaint};

use crate::project_notes::pane::load::{Early, Reread};
use crate::project_notes::pane::save::Done;
use crate::project_notes::pane::seen::Seen;
use std::io;
use std::path::Path;
use std::time::Instant;

use nex_host::notes::UNTITLED;

use crate::jobs::Job;
use crate::pane::PaneId;
use crate::project_notes::Note;
use crate::project_notes::editor::Editor;
use crate::project_notes::store::{self, Folder, Identity};

/// A note pane (see the module docs).
pub struct NotePane {
    ctx: egui::Context,
    folder: Folder,
    /// The note's file in its folder; empty while a new note is being made.
    file: String,
    /// The names its file had before (a save that retitled it, a rename outside nex), so a
    /// row listed under an older name still finds this pane ([`showed`](Self::showed)).
    former: Vec<String>,
    /// Its metadata as last listed or saved.
    note: Option<Note>,
    editor: Editor,
    /// The text is in (the pane shows nothing before).
    loaded: bool,
    /// A new note's file is still to be made, and its title selected when it lands.
    creating: bool,
    /// The text as last read from or written to the file: what a save is based on.
    saved_text: String,
    /// What the running save writes, which becomes `saved_text` when it lands.
    saving_text: String,
    /// The editor's [`edit_count`](Editor::edit_count) when its text was last the file's.
    saved_at: u64,
    /// That count when the running save began.
    saving_at: u64,
    /// Texts of saves that failed with an error since the file was last seen: one may have
    /// been written all the same, its answer lost.
    tried: Vec<String>,
    /// How many saves in a row were refused because the file had changed.
    refused: u32,
    /// Set when the file was found emptied: when it's looked at again (see
    /// [`wait_if_emptied`](Self::wait_if_emptied)).
    emptied: Option<Instant>,
    /// When the next save is due: 600 ms after the last change, or later after an error.
    due_at: Option<Instant>,
    /// When the file was last looked at.
    read_at: Instant,
    /// Bumped by every save that starts: a re-read that began before one is stale.
    writes: u64,
    /// Set while the note is being moved: no save or re-read starts (see `moving`).
    held: Option<Handover>,
    /// Why the last save failed, or the first read (the pane is not loaded then), shown in
    /// the notice row until one works.
    error: Option<String>,
    /// When the first read that failed is tried again.
    load_retry_at: Option<Instant>,
    /// When a save made a new note because its file was gone.
    recreated_at: Option<Instant>,
    /// The key of the make of this pane's note, the same on every retry of it.
    make_key: String,
    /// The key of the make a save does when its note is gone: kept while that save fails (its
    /// retry reuses it), renewed once a save worked.
    remake_key: String,
    /// The pane this one was opened from.
    pub origin: Option<PaneId>,
    load: Job<io::Result<(String, Option<Note>)>>,
    save: Job<io::Result<Done>>,
    reread: Job<(u64, Reread)>,
    /// What was read of the lines an agent changed, on its way to the index.
    seen: Seen,
    /// Keys, typing and pastes that came before the text was in, played into it once it is.
    early: Vec<Early>,
}

impl NotePane {
    fn blank(ctx: &egui::Context, folder: Folder, file: String) -> NotePane {
        NotePane {
            ctx: ctx.clone(),
            folder,
            file,
            former: Vec::new(),
            note: None,
            editor: Editor::new(""),
            loaded: false,
            creating: false,
            saved_text: String::new(),
            saving_text: String::new(),
            saved_at: 0,
            saving_at: 0,
            tried: Vec::new(),
            refused: 0,
            emptied: None,
            due_at: None,
            read_at: Instant::now(),
            writes: 0,
            held: None,
            error: None,
            load_retry_at: None,
            recreated_at: None,
            make_key: store::make_key(),
            remake_key: store::make_key(),
            origin: None,
            load: Job::new(),
            save: Job::new(),
            reread: Job::new(),
            seen: Seen::default(),
            early: Vec::new(),
        }
    }

    /// Open note `file` of folder `folder`: its text is read in the background.
    pub fn open(ctx: &egui::Context, folder: Folder, file: String) -> NotePane {
        let mut pane = NotePane::blank(ctx, folder, file);
        pane.start_load();
        pane
    }

    /// Make a note `Untitled` in folder `folder` and open it: its file is made in the
    /// background, and the caret goes to its title once it's there.
    pub fn create(ctx: &egui::Context, folder: Folder) -> NotePane {
        let mut pane = NotePane::blank(ctx, folder, String::new());
        pane.creating = true;
        pane.start_load();
        pane
    }

    /// The folder whose note this is.
    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    /// The folder's path (on its machine).
    pub fn dir(&self) -> &Path {
        &self.folder.dir
    }

    /// The note's file in its folder (empty while a new note is being made).
    pub fn file(&self) -> &str {
        &self.file
    }

    /// Whether this pane shows note `file` of folder `folder` now: the same folder on the same
    /// machine (a host is the same by its name, however it is reached), and `file` its file.
    /// A note still being made is no file yet.
    pub fn shows(&self, folder: &Folder, file: &str) -> bool {
        !file.is_empty() && self.folder == *folder && self.file == file
    }

    /// Whether `file` of folder `folder` is a name this pane's file had before (a save that
    /// retitled it, a rename outside nex). Such a name can be taken again by another note:
    /// the app asks this only when no pane [`shows`](Self::shows) `file` and the folder lists
    /// no note by that name, and [`forget_names`](Self::forget_names) drops one once it does.
    pub fn showed(&self, folder: &Folder, file: &str) -> bool {
        !file.is_empty() && self.folder == *folder && self.former.iter().any(|f| f == file)
    }

    /// Forget the former names that are another note's now (`listed`: whether the folder's
    /// listing has a note by that name).
    pub fn forget_names(&mut self, listed: impl Fn(&str) -> bool) {
        self.former.retain(|f| !listed(f));
    }

    /// The note's title; `Untitled` while it loads.
    pub fn title(&self) -> String {
        match &self.note {
            Some(n) if !n.title.is_empty() => n.title.clone(),
            _ => UNTITLED.to_string(),
        }
    }

    /// The editor's text, as it is now (maybe not saved yet).
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.editor.text()
    }

    /// The note's folder, with `~` for home (and its host, when it's on one): what the
    /// header shows after the title.
    pub fn subtitle(&self) -> String {
        self.folder.label()
    }

    /// Whether the text has changes not yet in the file.
    pub fn unsaved(&self) -> bool {
        self.due_at.is_some() || self.save.running()
    }

    /// Whether this pane's note is note `identity`, asked for as `file`: by its metadata,
    /// under any name, or by the name while no metadata is in. A note nothing recorded has
    /// only its file time, which a write changes: any pane on that file with such a note is
    /// taken for it, so none is left to write a deleted note back.
    pub fn is_note(&self, identity: &Identity, file: &str) -> bool {
        let named = self.file == file || self.former.iter().any(|f| f == file);
        match &self.note {
            Some(note) if identity.started_by.is_none() => note.started_by.is_none() && named,
            Some(note) => identity.is(note),
            None => self.file == file,
        }
    }
}
