//! The note pane: one note of one folder in the live-preview editor, from the top of the page
//! (no header: the note's own first heading is its title), saving to the file as you type.
//! A notice row takes the top of the page only while there is something to say (a conflict, a
//! failed save) and, on a phone, for the back chevron.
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
//! writes only over the text it read (`store::save_over`), else the pane offers the two
//! texts (`Use theirs` / `Keep mine`). A file that was renamed or removed under the pane is
//! found again by its start time and author, or made anew from the editor's text.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::{Align2, FontId, Id, Key, Modifiers, Painter, Pos2, Rect, Sense, Ui, Vec2};
use nex_host::notes::{self, Saved, UNTITLED};
use nex_host::util::now_ms;

use crate::jobs::Job;
use crate::pane::PaneId;
use crate::project_notes::Note;
use crate::project_notes::editor::{Editor, EditorArgs, reading};
use crate::project_notes::store::{self, Folder, Identity};
use crate::ui::icons;
use crate::ui::theme::Theme;

/// How long after the last change the note is saved.
const SAVE_AFTER: Duration = Duration::from_millis(600);
/// The wait before a failed save is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// How long the notice row says a note's file was gone.
const NOTICE_FOR: Duration = Duration::from_secs(5);
/// The longest a closing pane waits for a save that's running.
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// How much longer a closed pane's last write waits for a slow save, off the UI thread.
const CLOSE_WAIT_MORE: Duration = Duration::from_secs(60);
/// How often the file is looked at for changes made outside nex.
const REREAD_EVERY: Duration = Duration::from_secs(2);
/// The widest the page's column gets.
const COLUMN_MAX: f32 = 680.0;
/// What the column leaves free at the sides of a wide pane.
const COLUMN_MARGIN: f32 = 56.0;
/// The least free space at a side of the page.
const COLUMN_MIN_SIDE: f32 = 18.0;
/// The notice row's distance from the top of the page, and its height (when it shows).
const NOTICE_TOP: f32 = 10.0;
const NOTICE_HEIGHT: f32 = 22.0;
/// The space between the notice row and the editor.
const NOTICE_GAP: f32 = 6.0;
/// The back button's width on a phone.
const BACK_WIDTH: f32 = 44.0;

/// What closes that couldn't write their text said, for the app to show.
static CLOSE_REPORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The threads that finish closing panes (`nex-note-close`), for the app to wait for on quit.
static CLOSES: Mutex<Vec<(Folder, JoinHandle<()>)>> = Mutex::new(Vec::new());

/// What closing panes said since the last call: each a line for a toast.
pub fn take_close_reports() -> Vec<String> {
    std::mem::take(&mut *CLOSE_REPORTS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Wait until every close thread has finished, or `limit` has passed: for the app's quit,
/// after it dropped its note panes.
pub fn finish_closes(limit: Duration) {
    let end = Instant::now() + limit;
    loop {
        let (done, left) = {
            let mut closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
            let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *closes).into_iter().partition(|(_, h)| h.is_finished());
            *closes = rest;
            (done, closes.len())
        };
        for (_, handle) in done {
            let _ = handle.join();
        }
        if left == 0 || Instant::now() >= end {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Wait until no closed pane is still writing into `folder`, or `limit` has passed (`false`):
/// for a delete there, which such a write would undo by making the note again. Off the UI
/// thread.
pub fn wait_closes(folder: &Folder, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    loop {
        let writing = CLOSES.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(f, h)| f == folder && !h.is_finished());
        if !writing || Instant::now() >= end {
            return !writing;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Run `work` on a `nex-note-close` thread that [`finish_closes`] waits for.
fn spawn_close(folder: Folder, work: impl FnOnce() + Send + 'static) {
    let Ok(handle) = std::thread::Builder::new().name("nex-note-close".into()).spawn(work) else { return };
    let mut closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
    closes.retain(|(_, h)| !h.is_finished());
    closes.push((folder, handle));
}

/// What a note pane's paint needs besides where.
pub struct NotePaint<'a> {
    pub pane: PaneId,
    pub focused: bool,
    pub theme: &'a Theme,
    /// A back chevron at the top left (the phone layout, where the note has a tab of its own).
    pub back: bool,
    /// How big the text is drawn: 1.0 is the normal size (the pane's own zoom).
    pub zoom: f32,
    /// Where the phone's round button is, when it plays and pauses a reading here: the
    /// reading's bar leaves that to it and keeps clear of it.
    pub round: Option<Rect>,
}

/// What painting a note pane asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteAction {
    /// The back chevron was tapped.
    Back,
    /// Selecting ended: show the edit menu over the selection, in this style.
    Menu(crate::ui::edit_menu::MenuStyle),
}

/// What a save job did.
enum Done {
    /// Written: the note, under its file name now, and the text the file holds (the store may
    /// add a heading when a new title renames the file).
    Written(Note, String),
    /// Not written: the file holds `text` now, not what the save was based on.
    Changed { text: String, note: Note },
    /// The file was renamed outside nex: it is `note`, holding `text`. Not written.
    Moved { text: String, note: Note },
    /// The file was gone: the text is a new note, `note`.
    Recreated(Note, String),
}

/// What a re-read found.
enum Reread {
    Text(String, Option<Note>),
    Moved(String, Note),
    Gone,
}

/// Input that came before a note's text was in.
enum Early {
    Key(Key, Modifiers),
    Text(String),
    Paste(String),
}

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
    /// When the next save is due: 600 ms after the last change, or later after an error.
    due_at: Option<Instant>,
    /// When the file was last looked at.
    read_at: Instant,
    /// Bumped by every save that starts: a re-read that began before one is stale.
    writes: u64,
    /// The file's text as someone else changed it, while ours is unsaved: nothing is saved
    /// until one of the two is chosen.
    conflict: Option<String>,
    /// Why the last save failed, or the first read (the pane is not loaded then), shown in
    /// the byline until one works.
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
            due_at: None,
            read_at: Instant::now(),
            writes: 0,
            conflict: None,
            error: None,
            load_retry_at: None,
            recreated_at: None,
            make_key: store::make_key(),
            remake_key: store::make_key(),
            origin: None,
            load: Job::new(),
            save: Job::new(),
            reread: Job::new(),
            early: Vec::new(),
        }
    }

    /// Open note `file` of folder `folder`: its text is read in the background.
    pub fn open(ctx: &egui::Context, folder: Folder, file: String) -> NotePane {
        let mut pane = NotePane::blank(ctx, folder, file);
        pane.start_load();
        pane
    }

    /// Start the first read, or the making of the new note: also how a failed one is tried again.
    fn start_load(&mut self) {
        self.load_retry_at = None;
        let (folder, file, key) = (self.folder.clone(), self.file.clone(), self.make_key.clone());
        if self.creating {
            self.load.start("nex-note-new", self.ctx.clone(), move || {
                let (note, text) = store::create(&folder, UNTITLED, "", &key)?;
                Ok((text, Some(note)))
            });
        } else {
            self.load.start("nex-note-open", self.ctx.clone(), move || store::read(&folder, &file));
        }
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

    /// How its host is reached now: the window's own connection to it (`Some`), or `ssh`
    /// (`None`). The app passes it in every poll, since that connection can come and go
    /// (`App::poll_project_notes`). Nothing for a local note.
    pub fn relink(&mut self, direct: Option<std::sync::Arc<crate::remote::ssh::host::RemoteHost>>) {
        if let store::Place::Host(host) = &mut self.folder.place {
            let new_link = match (&host.direct, &direct) {
                (_, None) => false,
                (Some(old), Some(new)) => !std::sync::Arc::ptr_eq(old, new),
                (None, Some(_)) => true,
            };
            host.direct = direct;
            if new_link {
                self.retry_now();
            }
        }
    }

    /// Whatever waits to be tried again (a failed first read, a save after an error) is tried
    /// at once: the host may be reachable now.
    fn retry_now(&mut self) {
        let now = Instant::now();
        if !self.loaded {
            self.load_retry_at = self.load_retry_at.map(|_| now);
        } else if self.error.is_some() && self.due_at.is_some() {
            self.due_at = Some(now);
        }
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
        self.due_at.is_some() || self.save.running() || self.conflict.is_some()
    }

    /// The note was deleted: forget everything unsaved and anything still to write, so
    /// dropping the pane (which writes what's unsaved) writes nothing, not even a copy.
    pub fn discard(&mut self) {
        self.early.clear();
        self.due_at = None;
        self.conflict = None;
        self.saving_text.clear();
        self.saved_text.clear();
        self.file.clear();
        self.creating = false;
        // An unloaded pane's close writes only what was typed early, which is cleared.
        self.loaded = false;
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

    /// The note is about to be deleted: keep what isn't in its file yet in a copy on this
    /// machine, in case the delete fails. `None` when there is nothing to keep.
    pub fn keep_unsaved(&self) -> io::Result<Option<PathBuf>> {
        let text = if !self.loaded {
            self.early_text()
        } else {
            let text = self.editor.text();
            (self.conflict.is_some() || text != as_edited(&self.saved_text)).then_some(text)
        };
        let Some(text) = text else { return Ok(None) };
        let dir = copies_dir().ok_or_else(|| io::Error::other("no folder for copies"))?;
        write_copy(&dir, &text).map(Some)
    }

    /// The note is being deleted: [`discard`](Self::discard) the pane and hand over its
    /// running save, which the delete has to wait for. The save's result never reaches the
    /// pane, and no other save starts.
    pub fn doom(&mut self) -> Doomed {
        let save = std::mem::take(&mut self.save);
        self.discard();
        Doomed { save }
    }

    /// Take the jobs that finished and start the save once the last change is 600 ms old. A
    /// finished save (or a new note's file, once made) returns `(old file, note)` for the
    /// library, the file's name now being the note's.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<(String, Note)> {
        let before = self.file.clone();
        let put = self.poll_jobs(ctx);
        if self.file != before && !before.is_empty() && !self.former.contains(&before) {
            self.former.push(before);
        }
        put
    }

    /// [`poll`](Self::poll), before a new file name is remembered.
    fn poll_jobs(&mut self, ctx: &egui::Context) -> Option<(String, Note)> {
        let mut put = None;
        if let Some(result) = self.load.poll() {
            put = self.loaded_from(result);
        }
        // A first read that couldn't be done is tried again.
        if !self.loaded
            && !self.load.running()
            && let Some(at) = self.load_retry_at
        {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.start_load();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if let Some(result) = self.save.poll() {
            put = self.saved(result);
        }
        if let Some((writes, found)) = self.reread.poll() {
            // A read that began before a save may hold older text than the save wrote; and
            // text typed since wins over the file's.
            if writes == self.writes && self.loaded && !self.unsaved() {
                put = put.or(self.read_again(found));
            }
        }
        self.note_changes();
        if self.loaded
            && self.conflict.is_none()
            && let Some(due) = self.due_at
        {
            let left = due.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
            } else if !self.save.running() {
                self.start_save(ctx);
            }
        }
        put
    }

    /// Look at the file again if it's due (every 2 s while nothing is unsaved): a change made
    /// outside nex replaces the text.
    pub fn refresh_if_stale(&mut self) {
        if !self.loaded || self.unsaved() || self.load.running() || self.reread.running() || self.read_at.elapsed() < REREAD_EVERY {
            return;
        }
        self.read_at = Instant::now();
        let (dir, file, note, writes) = (self.folder.clone(), self.file.clone(), self.note.clone(), self.writes);
        self.reread.start("nex-note-read", self.ctx.clone(), move || {
            let found = match store::read(&dir, &file) {
                Ok((text, note)) => Reread::Text(text, note),
                Err(e) if e.kind() == io::ErrorKind::NotFound => match moved(&dir, note.as_ref()) {
                    Some((text, note)) => Reread::Moved(text, note),
                    None => Reread::Gone,
                },
                // Looked at again in a couple of seconds.
                Err(_) => Reread::Gone,
            };
            (writes, found)
        });
    }

    /// A re-read that is still current, with nothing unsaved: what the file holds now.
    fn read_again(&mut self, found: Reread) -> Option<(String, Note)> {
        match found {
            Reread::Text(text, note) => {
                if text != self.saved_text {
                    self.editor.set_text(&text);
                    self.saved_text = text;
                }
                if note.is_some() {
                    self.note = note;
                }
                None
            }
            Reread::Moved(text, note) => {
                self.editor.set_text(&text);
                self.saved_text = text;
                let old = std::mem::replace(&mut self.file, note.file.clone());
                self.note = Some(note.clone());
                Some((old, note))
            }
            // Kept as it is: the next save makes it again.
            Reread::Gone => None,
        }
    }

    /// The text typed (or pasted) before the note's own was in. `None` when nothing was
    /// (keys alone don't count).
    fn early_text(&self) -> Option<String> {
        if !self.early.iter().any(|e| matches!(e, Early::Text(_) | Early::Paste(_))) {
            return None;
        }
        let mut editor = Editor::new("");
        for e in &self.early {
            match e {
                Early::Key(key, modifiers) => {
                    editor.key(*key, *modifiers);
                }
                Early::Text(text) => editor.insert_text(text),
                Early::Paste(text) => editor.paste(text),
            }
        }
        Some(editor.text()).filter(|t| !t.is_empty())
    }

    /// What a pane that never loaded still has to write: [`early_text`](Self::early_text),
    /// as a note of its own.
    fn early_close(&mut self) -> Option<Close> {
        let text = self.early_text();
        self.early.clear();
        text.map(|text| Close {
            dir: self.folder.clone(),
            file: String::new(),
            saved_text: String::new(),
            saving_text: String::new(),
            text,
            conflict: true,
            copy: None,
            make_key: store::make_key(),
        })
    }

    /// The first read or the new note's file is in.
    fn loaded_from(&mut self, result: io::Result<(String, Option<Note>)>) -> Option<(String, Note)> {
        let put = self.take_loaded(result);
        if !self.loaded {
            // Still waiting for the text: what came early stays until it's in.
            return put;
        }
        for early in std::mem::take(&mut self.early) {
            match early {
                Early::Key(key, modifiers) => {
                    self.editor.key(key, modifiers);
                }
                Early::Text(text) => self.editor.insert_text(&text),
                Early::Paste(text) => self.editor.paste(&text),
            }
        }
        self.note_changes();
        put
    }

    /// [`loaded_from`](Self::loaded_from), before what came early is played in.
    fn take_loaded(&mut self, result: io::Result<(String, Option<Note>)>) -> Option<(String, Note)> {
        self.read_at = Instant::now();
        match &result {
            // A note whose file is gone shows empty; typing in it makes the note (see `save_job`).
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            // A file on this machine that will stay unreadable (not UTF-8, a bad name, a folder,
            // or not ours to read)
            // opens empty as for a missing file, the byline saying why: waiting would hold the
            // keys forever.
            Err(e)
                if self.folder.is_local()
                    && matches!(
                        e.kind(),
                        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::PermissionDenied | io::ErrorKind::IsADirectory
                    ) =>
            {
                self.error = Some(e.to_string());
            }
            // Any other failure (a host that can't be reached, a passing local error): not
            // loaded, say why, try again; what's typed meanwhile is kept for when it's in.
            Err(e) => {
                self.error = Some(e.to_string());
                self.load_retry_at = Some(Instant::now() + RETRY_AFTER);
                return None;
            }
            Ok(_) => self.error = None,
        }
        let creating = std::mem::take(&mut self.creating);
        self.loaded = true;
        let Ok((text, note)) = result else { return None };
        self.editor.set_text(&text);
        self.saved_text = text;
        if creating {
            self.editor.caret_to_title();
        }
        let old = std::mem::take(&mut self.file);
        if let Some(note) = &note {
            self.file = note.file.clone();
        } else if !creating {
            self.file = old.clone();
        }
        self.note = note;
        self.note.clone().filter(|_| creating).map(|n| (old, n))
    }

    /// A save finished.
    fn saved(&mut self, result: io::Result<Done>) -> Option<(String, Note)> {
        let done = match result {
            Ok(done) => done,
            Err(e) => {
                // Not again before a few seconds, then after the next change at the latest.
                self.error = Some(e.to_string());
                self.due_at = Some(Instant::now() + RETRY_AFTER);
                return None;
            }
        };
        self.error = None;
        self.remake_key = store::make_key();
        let saving = std::mem::take(&mut self.saving_text);
        match done {
            Done::Written(note, disk) => {
                self.written(&saving, disk);
                Some(self.follow(note))
            }
            Done::Recreated(note, disk) => {
                self.recreated_at = Some(Instant::now());
                self.written(&saving, disk);
                Some(self.follow(note))
            }
            Done::Changed { text, note } => {
                self.note = Some(note);
                self.differs(text, &saving);
                None
            }
            Done::Moved { text, note } => {
                let put = self.follow(note);
                self.differs(text, &saving);
                Some(put)
            }
        }
    }

    /// The file holds `disk` after a save of `saving`: that is what the next save is based
    /// on, and what the editor shows if nothing was typed meanwhile.
    fn written(&mut self, saving: &str, disk: String) {
        if disk != saving && self.editor.text() == saving {
            self.editor.set_text(&disk);
        }
        self.saved_text = disk;
    }

    /// Now the note is `note`, under its file name: `(old file, note)` for the library.
    fn follow(&mut self, note: Note) -> (String, Note) {
        let old = std::mem::replace(&mut self.file, note.file.clone());
        self.note = Some(note.clone());
        (old, note)
    }

    /// The file holds `theirs`, and the save wrote `ours`: the same, or a conflict.
    fn differs(&mut self, theirs: String, ours: &str) {
        if as_edited(&theirs) == ours {
            self.saved_text = theirs;
        } else {
            self.conflict = Some(theirs);
            self.due_at = None;
        }
    }

    /// Conflict: take the file's text over ours.
    pub fn use_theirs(&mut self) {
        if let Some(theirs) = self.conflict.take() {
            self.editor.set_text(&theirs);
            self.saved_text = theirs;
            self.due_at = None;
        }
    }

    /// Conflict: write ours over the file's text.
    pub fn keep_mine(&mut self, ctx: &egui::Context) {
        if let Some(theirs) = self.conflict.take() {
            self.saved_text = theirs;
            self.start_save(ctx);
        }
    }

    fn start_save(&mut self, ctx: &egui::Context) {
        self.due_at = None;
        let text = self.editor.text();
        if text == as_edited(&self.saved_text) {
            return;
        }
        self.writes += 1;
        self.saving_text = text.clone();
        let (dir, file, note, base, key) =
            (self.folder.clone(), self.file.clone(), self.note.clone(), self.saved_text.clone(), self.remake_key.clone());
        let started = self.save.start("nex-note-save", ctx.clone(), move || save_job(&dir, &file, note.as_ref(), &base, &text, &key));
        if !started {
            self.due_at = Some(Instant::now() + SAVE_AFTER);
        }
    }

    /// Note a change the editor made (typing, a key, a click on a checkbox).
    fn note_changes(&mut self) {
        if self.editor.take_changed() {
            self.due_at = Some(Instant::now() + SAVE_AFTER);
        }
    }

    /// Start the Reading aid on the selection; false when it has nothing to read.
    pub fn start_reading(&mut self) -> bool {
        self.editor.start_reading()
    }

    /// The reading under way, if any. The note takes no typing meanwhile.
    pub fn reading(&self) -> Option<reading::ReadingState> {
        self.editor.reading()
    }

    /// A key for the editor, or for the reading under way; whether it used it. Escape is used
    /// only by a reading.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if let Some(used) = self.editor.reading_key(key, modifiers) {
            return used;
        }
        if key == Key::Escape {
            return false;
        }
        if !self.loaded {
            // Kept for when the text is in, rather than lost to it.
            let wanted = Editor::wants(key, modifiers);
            if wanted {
                self.early.push(Early::Key(key, modifiers));
            }
            return wanted;
        }
        let used = self.editor.key(key, modifiers);
        self.note_changes();
        used
    }

    /// Typed text, at the caret.
    pub fn insert_text(&mut self, text: &str) {
        if !self.loaded {
            self.early.push(Early::Text(text.to_string()));
            return;
        }
        if self.reading().is_some() {
            return;
        }
        self.editor.insert_text(text);
        self.note_changes();
    }

    /// Pasted text, at the caret.
    pub fn paste(&mut self, text: &str) {
        if !self.loaded {
            self.early.push(Early::Paste(text.to_string()));
            return;
        }
        if self.reading().is_some() {
            return;
        }
        self.editor.paste(text);
        self.note_changes();
    }

    /// The selected text, if any.
    pub fn copy(&self) -> Option<String> {
        self.editor.copy()
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        if self.reading().is_some() {
            return None;
        }
        let text = self.editor.cut();
        self.note_changes();
        text
    }

    /// The selected text, if any (for the edit menu's Copy).
    pub fn selection_text(&self) -> Option<String> {
        self.editor.copy()
    }

    /// Cut the selection out: the text taken, if anything was selected.
    pub fn cut_selection(&mut self) -> Option<String> {
        self.cut()
    }

    /// Whether something is selected.
    pub fn has_selection(&self) -> bool {
        self.editor.has_selection()
    }

    /// Select the caret's line.
    pub fn select_line(&mut self) {
        self.editor.select_line();
    }

    /// Select the whole note.
    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    /// Select nothing.
    pub fn clear_selection(&mut self) {
        self.editor.clear_selection();
    }

    /// Where the selection is on screen, as last painted.
    pub fn selection_rect(&self) -> Option<Rect> {
        self.editor.selection_rect()
    }

    /// Draw the editor in `rect`, from the top, with the notice row above it only while there
    /// is something to say or a back chevron (see [`notice`](Self::notice)); `Some` when the
    /// back chevron was tapped or the edit menu is asked for. The pane's card is already drawn,
    /// and nothing goes under the editor.
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: NotePaint) -> Option<NoteAction> {
        if !self.loaded && self.error.is_none() {
            return None;
        }
        let NotePaint { pane, focused, theme, back, zoom, round } = args;
        let (left, right) = column(rect);
        let row = Rect::from_min_max(Pos2::new(left, rect.top() + NOTICE_TOP), Pos2::new(right, rect.top() + NOTICE_TOP + NOTICE_HEIGHT));
        if !self.loaded {
            // The first read failed: only the notice row, saying why.
            return self.paint_notice(ui, painter, row, theme, back, pane).0;
        }
        // No header: the editor starts at the top, unless there's a notice or a back chevron.
        let body =
            if back || self.notice().is_some() { Rect::from_min_max(Pos2::new(rect.left(), row.bottom() + NOTICE_GAP), rect.max) } else { rect };
        let (action, choice) = self.paint_notice(ui, painter, row, theme, back, pane);
        let animate = crate::ui::glide::animations(ui.ctx());
        let out = self.editor.show(ui, painter, body, EditorArgs { id: Id::new(("note-editor", pane)), theme, focused, animate, zoom, touch: back });
        self.note_changes();
        if let Some(state) = self.editor.reading()
            && let Some(cmd) = reading::bar::show(ui, painter, body, Id::new(("note-reading", pane)), state, round)
        {
            self.editor.reading_command(cmd);
            ui.ctx().request_repaint();
        }
        if out.blinks {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        // A save that's due once the running one is done: its end wakes the pane (a job's
        // end repaints), so no repaint every frame meanwhile.
        if let Some(due) = self.due_at.filter(|_| self.conflict.is_none() && !self.save.running()) {
            ui.ctx().request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        // The "made again" notice shows for a while, then goes: one repaint when it's over.
        if self.recreated_at.is_some_and(|at| at.elapsed() >= NOTICE_FOR) {
            self.recreated_at = None;
        }
        if let Some(at) = self.recreated_at {
            ui.ctx().request_repaint_after(NOTICE_FOR.saturating_sub(at.elapsed()));
        }
        if let Some(choice) = choice {
            match choice {
                Choice::Theirs => self.use_theirs(),
                Choice::Mine => self.keep_mine(ui.ctx()),
            }
        }
        action.or(out.menu.map(NoteAction::Menu))
    }

    /// What the notice row has to say now, if anything: a conflict (with its two choices), a
    /// failed save or first read, or that the note's file was gone and was made again.
    fn notice(&self) -> Option<Notice> {
        if self.conflict.is_some() {
            Some(Notice::Conflict)
        } else if let Some(error) = &self.error {
            Some(Notice::Error(if self.loaded { format!("Couldn't save: {error}") } else { error.clone() }))
        } else if self.recreated_at.is_some_and(|at| at.elapsed() < NOTICE_FOR) {
            Some(Notice::Recreated)
        } else {
            None
        }
    }

    /// The notice row: the back chevron on a phone, then what [`notice`](Self::notice) says (a
    /// conflict with its two choices against the right edge, a failed save, a note made again).
    /// Returns a tapped back chevron and a tapped conflict choice.
    fn paint_notice(&self, ui: &Ui, painter: &Painter, row: Rect, theme: &Theme, back: bool, pane: PaneId) -> (Option<NoteAction>, Option<Choice>) {
        let mut action = None;
        let mut choice = None;
        let mut x = row.left();
        if back {
            let hit = Rect::from_center_size(Pos2::new(x + BACK_WIDTH / 2.0, row.center().y), Vec2::new(BACK_WIDTH, BACK_WIDTH));
            let resp = ui.interact(hit, Id::new(("note-back", pane)), Sense::click());
            let color = if resp.hovered() { theme.text_bright } else { theme.text_dim };
            icons::icon_chevron_left(painter, Rect::from_center_size(hit.center(), Vec2::splat(16.0)), color);
            if resp.clicked() {
                action = Some(NoteAction::Back);
            }
            x += BACK_WIDTH;
        }
        let font = FontId::proportional(12.5);
        let at = Pos2::new(x, row.center().y);
        let width = |t: &str| painter.layout_no_wrap(t.to_owned(), font.clone(), theme.text_dim).size().x;
        match self.notice() {
            None => {}
            Some(Notice::Conflict) => {
                // `Changed outside nex ·  Use theirs  Keep mine`: the two choices at the right
                // edge, always whole; the label before them only where it fits.
                let (label, words) = ("Changed outside nex \u{b7}", [("Use theirs", Choice::Theirs), ("Keep mine", Choice::Mine)]);
                let slots = conflict_slots(x, row.right(), width(label), [width(words[0].0), width(words[1].0)]);
                if let Some(left) = slots.label {
                    painter.text(Pos2::new(left, row.center().y), Align2::LEFT_CENTER, label, font.clone(), theme.yellow);
                }
                for ((word, pick), (left, right)) in words.into_iter().zip(slots.choices) {
                    painter.text(Pos2::new(left, row.center().y), Align2::LEFT_CENTER, word, font.clone(), theme.accent);
                    let r = Rect::from_min_max(Pos2::new(left, row.top()), Pos2::new(right, row.bottom()));
                    let resp = ui.interact(r, Id::new(("note-conflict", pane, word)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        choice = Some(pick);
                    }
                }
            }
            Some(Notice::Error(text)) => {
                painter.text(at, Align2::LEFT_CENTER, text, font, theme.red);
            }
            Some(Notice::Recreated) => {
                painter.text(at, Align2::LEFT_CENTER, "The note's file was gone: saved as a new note", font, theme.text_dim);
            }
        }
        (action, choice)
    }
}

/// What a tap in a conflicted byline chose.
#[derive(Clone, Copy)]
enum Choice {
    Theirs,
    Mine,
}

/// What the notice row says (see [`NotePane::notice`]).
enum Notice {
    /// Changed outside nex while ours is unsaved: `Use theirs` / `Keep mine`.
    Conflict,
    /// A failed save (`Couldn't save: …`), or why the first read failed.
    Error(String),
    /// The note's file was gone, so the save made it again.
    Recreated,
}

impl Drop for NotePane {
    /// Closing a pane with unsaved changes writes them now: a small local write, and the
    /// only one a frame waits for. A save still running is waited for (2 s) so the text goes
    /// to the file name that save gave the note. A note on another machine never writes on
    /// the frame (that is a round trip): its close goes to a thread of its own, which waits for
    /// a running save and then writes. Whatever can't be written over the file (it
    /// changed, or it's gone) is written as a note of its own: typed text is never dropped.
    /// Text typed into a pane whose note never loaded is written the same way (as a copy,
    /// on a thread of its own, local or not). A note on another machine with anything unsaved
    /// is first kept on this machine (`unsaved-notes` in nex's state folder; a small local
    /// write), and that copy is removed once the host has the text: quitting while the host
    /// doesn't answer loses nothing.
    fn drop(&mut self) {
        if !self.loaded {
            if let Some(mut close) = self.early_close() {
                close.copy_first(copies_dir().as_deref());
                spawn_close(self.folder.clone(), move || close.write(None));
            }
            return;
        }
        self.note_changes();
        let close = Close {
            dir: self.folder.clone(),
            file: std::mem::take(&mut self.file),
            saved_text: std::mem::take(&mut self.saved_text),
            saving_text: std::mem::take(&mut self.saving_text),
            text: self.editor.text(),
            conflict: self.conflict.take().is_some(),
            copy: None,
            make_key: store::make_key(),
        };
        let remote = !self.folder.is_local();
        let mut close = close;
        close.copy_first(copies_dir().as_deref());
        if !remote && !self.save.running() {
            close.write(None);
            return;
        }
        if !remote && let Some(done) = self.save.wait(CLOSE_WAIT) {
            close.write(Some(done));
            return;
        }
        // The save is slow (a locked folder, a slow disk): the last write waits for it on a
        // thread of its own rather than racing it with the file and base it began with.
        let mut save = std::mem::take(&mut self.save);
        spawn_close(self.folder.clone(), move || {
            // (Nothing to wait for when no save runs.)
            let done = save.wait(CLOSE_WAIT_MORE);
            close.write(done);
        });
    }
}

/// The save a pane of a note being deleted had running (see [`NotePane::doom`]).
pub struct Doomed {
    save: Job<io::Result<Done>>,
}

impl Doomed {
    /// Wait for that save, off the UI thread, as long as a closed pane's last write does:
    /// the note as it left it, under its name now (`None`: no save ran, or it wrote nothing).
    /// The outer error: it is still running, so nothing may be deleted yet (it could make
    /// the note again). The inner one: it failed.
    pub fn settle(&mut self) -> io::Result<io::Result<Option<Note>>> {
        if !self.save.running() {
            return Ok(Ok(None));
        }
        let done = self.save.wait(CLOSE_WAIT_MORE).ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "the note is still being saved"))?;
        Ok(done.map(|done| match done {
            Done::Written(note, _) | Done::Recreated(note, _) | Done::Moved { note, .. } => Some(note),
            Done::Changed { .. } => None,
        }))
    }
}

/// What a closing note pane still has to write, once its running save (if any) is done.
struct Close {
    dir: Folder,
    file: String,
    saved_text: String,
    saving_text: String,
    /// The editor's text.
    text: String,
    conflict: bool,
    /// A copy of `text` already kept on this machine (see [`Close::copy_first`]): removed once
    /// the text is written where it belongs, else the copy the report names.
    copy: Option<PathBuf>,
    /// The key of the make that writes `text` as a note of its own, the same on every try.
    make_key: String,
}

impl Close {
    /// Write what's unsaved, given how the running save ended (`None`: none ran, or its end
    /// never came). Ours goes over the file's text only where that is still what was read;
    /// else into a new note, a copy, so nothing typed is lost.
    fn write(self, done: Option<io::Result<Done>>) {
        self.write_in(done, copies_dir().as_deref());
    }

    /// For a note on another machine, before its last write goes to a thread: keep the text
    /// on this machine first (in `copies`), when it has anything unsaved, so quitting while the
    /// host doesn't answer (that thread is waited for only so long) loses nothing. The copy is
    /// removed once the text is written on the host. A small local write.
    fn copy_first(&mut self, copies: Option<&Path>) {
        if self.dir.is_local() || self.text == as_edited(&self.saved_text) {
            return;
        }
        self.copy = copies.and_then(|dir| write_copy(dir, &self.text).ok());
    }

    /// The text is where it belongs: the copy kept first isn't needed.
    fn drop_copy(&mut self) {
        if let Some(path) = self.copy.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// [`write`](Self::write), with the folder where a copy goes when nothing else can take
    /// the text.
    fn write_in(mut self, done: Option<io::Result<Done>>, copies: Option<&Path>) {
        match done {
            Some(Ok(Done::Written(note, disk) | Done::Recreated(note, disk))) => {
                self.file = note.file;
                self.saved_text = disk;
            }
            Some(Ok(Done::Moved { text, note })) => {
                self.file = note.file;
                self.conflict |= as_edited(&text) != self.saving_text;
                self.saved_text = text;
            }
            Some(Ok(Done::Changed { text, .. })) => {
                self.conflict |= as_edited(&text) != self.saving_text;
                self.saved_text = text;
            }
            _ => {}
        }
        if self.text == as_edited(&self.saved_text) {
            self.drop_copy();
            return;
        }
        if !self.conflict && !self.file.is_empty() {
            match store::save_over(&self.dir, &self.file, &self.saved_text, &self.text) {
                Ok(Saved::Written(_)) => {
                    self.drop_copy();
                    return;
                }
                Ok(Saved::Changed { .. }) => self.conflict = true,
                // The write may have happened all the same (a host whose answer was lost or
                // late): look before making a second note of the same text.
                Err(e) if matches!(e.kind(), io::ErrorKind::NotConnected | io::ErrorKind::TimedOut) => match store::read(&self.dir, &self.file) {
                    Ok((text, _)) if as_edited(&text) == self.text => {
                        self.drop_copy();
                        return;
                    }
                    // Untouched: the write never landed. Once more over it, not a copy beside it.
                    Ok((text, _)) if text == self.saved_text => match store::save_over(&self.dir, &self.file, &self.saved_text, &self.text) {
                        Ok(Saved::Written(_)) => {
                            self.drop_copy();
                            return;
                        }
                        Ok(Saved::Changed { .. }) => self.conflict = true,
                        Err(_) => {
                            self.keep_copy(copies);
                            return;
                        }
                    },
                    Ok(_) => self.conflict = true,
                    Err(_) => {
                        self.keep_copy(copies);
                        return;
                    }
                },
                // Gone, or refused as it is: the text becomes a note of its own.
                Err(_) => {}
            }
        }
        match store::remake(&self.dir, &copy_body(&self.text, self.conflict), &self.make_key) {
            Ok(_) => self.drop_copy(),
            Err(_) => self.keep_copy(copies),
        }
    }

    /// The text couldn't be written to its folder: keep it in a file of its own in `copies`
    /// and say so (see [`take_close_reports`]).
    fn keep_copy(&self, copies: Option<&Path>) {
        let title = new_title(&self.text);
        let label = self.dir.label();
        let kept = match &self.copy {
            Some(path) => Ok(path.clone()),
            None => copies.ok_or_else(|| io::Error::other("no folder for copies")).and_then(|dir| write_copy(dir, &self.text)),
        };
        let report = match kept {
            Ok(path) => format!("Couldn't save \u{201c}{title}\u{201d} to {label}: a copy is in {}", path.display()),
            Err(e) => format!("Couldn't save \u{201c}{title}\u{201d} to {label}: {e}"),
        };
        CLOSE_REPORTS.lock().unwrap_or_else(PoisonError::into_inner).push(report);
    }
}

/// Where a note's text is kept on this machine when it can't be written where it belongs:
/// `<nex's state folder>/unsaved-notes`.
fn copies_dir() -> Option<PathBuf> {
    #[cfg(not(test))]
    let state = crate::platform::state_dir();
    // Tests that drop a pane must not leave copies in the real state folder.
    #[cfg(test)]
    let state = Some(std::env::temp_dir().join(format!("nex-note-pane-state-{}", std::process::id())));
    state.map(|dir| dir.join("unsaved-notes"))
}

/// Keep `text` in folder `dir` as `<slug of its title>-<unix ms>.md`; the file's path.
fn write_copy(dir: &Path, text: &str) -> io::Result<PathBuf> {
    use std::io::Write as _;
    std::fs::create_dir_all(dir)?;
    let stem = format!("{}-{}-{}", notes::slug(&new_title(text)), now_ms(), std::process::id());
    // Never over another copy (two panes of one title closing in the same ms): each its own file.
    for n in 0..1000 {
        let name = if n == 0 { format!("{stem}.md") } else { format!("{stem}-{n}.md") };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "too many copies of one name"))
}

/// The copies left in nex's `unsaved-notes` folder (by an earlier run, or one this run
/// couldn't write where they belonged), as a line to show once at start: `None` when there
/// are none.
pub fn leftover_copies() -> Option<String> {
    let dir = copies_dir()?;
    let count = std::fs::read_dir(&dir).ok()?.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "md")).count();
    match count {
        0 => None,
        1 => Some(format!("A note's text couldn't be saved where it belonged: the copy is in {}", dir.display())),
        n => Some(format!("{n} notes' text couldn't be saved where it belonged: the copies are in {}", dir.display())),
    }
}

/// `text` as the editor holds it once loaded, `\r\n` made `\n` (`Editor::as_loaded`):
/// what the editor's text is compared with. The file's own text (CRLF and all) stays the
/// base a save checks against, so opening and closing a CRLF note writes nothing.
fn as_edited(text: &str) -> String {
    Editor::as_loaded(text)
}

/// The title a note made from `text` gets: its `# ` heading, else `Untitled`.
fn new_title(text: &str) -> String {
    notes::title_of(text).unwrap_or_else(|| UNTITLED.to_string())
}

/// `text` as the body of a new note: itself, or under a heading saying it's a copy.
fn copy_body(text: &str, copy: bool) -> String {
    if copy { format!("# {} (your copy)\n\n{text}", new_title(text)) } else { text.to_string() }
}

/// Where note `old` went after its file was renamed outside nex, and its text.
fn moved(dir: &Folder, old: Option<&Note>) -> Option<(String, Note)> {
    let (note, text) = store::find_moved(dir, old?).ok()??;
    Some((text, note))
}

/// The save, off the frame: write `text` over `base` in `file`; when the file is gone, look
/// for where it went, else make `text` a note again.
fn save_job(dir: &Folder, file: &str, note: Option<&Note>, base: &str, text: &str, key: &str) -> io::Result<Done> {
    if !file.is_empty() {
        match store::save_over(dir, file, base, text) {
            // What it wrote, as written: a read now, outside the folder's lock, could take in
            // an agent's write since and make it the next save's base, overwriting it unseen.
            Ok(Saved::Written(note)) => return Ok(Done::Written(note, text.to_string())),
            Ok(Saved::Changed { text, note }) => return Ok(Done::Changed { text, note }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if let Some((text, note)) = moved(dir, note) {
        return Ok(Done::Moved { text, note });
    }
    let (note, disk) = store::remake(dir, text, key)?;
    Ok(Done::Recreated(note, disk))
}

/// The page's column in `rect`: as wide as the editor's, centred.
fn column(rect: Rect) -> (f32, f32) {
    let width = (rect.width() - COLUMN_MARGIN).clamp(0.0, COLUMN_MAX);
    let left = (rect.center().x - width / 2.0).max(rect.left() + COLUMN_MIN_SIDE.min(rect.width() / 2.0));
    (left, (left + width).min(rect.right() - COLUMN_MIN_SIDE.min(rect.width() / 2.0)))
}

/// Where a conflict's words go in a notice row from `left` to `right` (see [`conflict_slots`]).
#[derive(Debug, PartialEq)]
struct ConflictSlots {
    /// The label's left edge; `None` when there's no room for it.
    label: Option<f32>,
    /// `Use theirs` and `Keep mine`: each one's left and right edge.
    choices: [(f32, f32); 2],
}

/// The space between a conflict's words.
const CONFLICT_GAP: f32 = 10.0;

/// Lay a conflict's words out in a row from `left` to `right`: the two choices (`widths`)
/// against the right edge, whole whatever the width (neither may be cut off: each keeps
/// someone's text), and the label (`label_w` wide) just before them only when it fits.
fn conflict_slots(left: f32, right: f32, label_w: f32, widths: [f32; 2]) -> ConflictSlots {
    let mine = (right - widths[1], right);
    let theirs = (mine.0 - CONFLICT_GAP - widths[0], mine.0 - CONFLICT_GAP);
    let label_left = theirs.0 - CONFLICT_GAP - label_w;
    ConflictSlots { label: (label_left >= left).then_some(label_left), choices: [theirs, mine] }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::project_notes::Author;

    #[test]
    fn a_narrow_conflict_row_keeps_both_choices_whole() {
        // Wide: the label, then both choices against the right edge.
        let wide = conflict_slots(0.0, 600.0, 140.0, [70.0, 65.0]);
        assert_eq!(wide.choices, [(455.0, 525.0), (535.0, 600.0)]);
        assert_eq!(wide.label, Some(305.0));
        // Too narrow for the label: it goes, and both choices are still whole and inside.
        let narrow = conflict_slots(44.0, 260.0, 140.0, [70.0, 65.0]);
        assert_eq!(narrow.label, None);
        assert_eq!(narrow.choices, [(115.0, 185.0), (195.0, 260.0)]);
        assert!(narrow.choices.iter().all(|&(l, r)| l >= 44.0 && r <= 260.0 && r - l > 60.0));
    }

    #[test]
    fn the_column_is_centred_and_never_wider_than_the_page() {
        let wide = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)));
        assert_eq!(wide, (160.0, 840.0));
        let narrow = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 600.0)));
        assert_eq!(narrow, (28.0, 272.0));
    }

    /// Poll `pane` until `done` holds, sleeping a little between polls.
    fn wait(ctx: &egui::Context, pane: &mut NotePane, done: impl Fn(&NotePane) -> bool) -> Vec<(String, Note)> {
        let mut puts = Vec::new();
        for _ in 0..500 {
            puts.extend(pane.poll(ctx));
            if done(pane) {
                return puts;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the note pane never got there");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nex-note-pane-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp folder");
        dir
    }

    #[test]
    fn opens_a_note_and_saves_what_is_typed() {
        let ctx = egui::Context::default();
        let dir = temp_dir("open");
        let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
        assert!(!pane.loaded);
        assert_eq!(pane.title(), "Untitled");
        wait(&ctx, &mut pane, |p| p.loaded);
        assert_eq!(pane.title(), "Plan");
        assert_eq!(pane.editor.text(), notes::read(&dir, &made.file).expect("the file"));

        pane.insert_text("more ");
        assert!(pane.unsaved());
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        let puts = wait(&ctx, &mut pane, |p| !p.unsaved());
        assert_eq!(puts.len(), 1);
        let text = notes::read(&dir, &puts[0].1.file).expect("the saved file");
        assert!(text.contains("more "), "{text}");
        assert_eq!(pane.saved_text, text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_saves_unsaved_text() {
        let ctx = egui::Context::default();
        let dir = temp_dir("close");
        let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
        wait(&ctx, &mut pane, |p| p.loaded);
        pane.insert_text("written at the end");
        drop(pane);
        let text = notes::read(&dir, &made.file).expect("the file");
        assert!(text.contains("written at the end"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_note_is_made_in_the_folder() {
        let ctx = egui::Context::default();
        let dir = temp_dir("new");
        let mut pane = NotePane::create(&ctx, Folder::local(dir.clone()));
        let puts = wait(&ctx, &mut pane, |p| p.loaded);
        assert_eq!(pane.file(), "untitled.md");
        assert_eq!(puts.len(), 1);
        assert_eq!(puts[0].0, "");
        assert!(notes::notes_dir(&dir).join("untitled.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn agent() -> Author {
        Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
    }

    /// An open, loaded pane over a note "Plan" in a fresh folder.
    fn open_plan(name: &str) -> (egui::Context, PathBuf, NotePane) {
        let ctx = egui::Context::default();
        let dir = temp_dir(name);
        let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
        wait(&ctx, &mut pane, |p| p.loaded);
        (ctx, dir, pane)
    }

    fn md_files(dir: &Path) -> Vec<String> {
        let mut files: Vec<String> = std::fs::read_dir(notes::notes_dir(dir))
            .expect("the notes folder")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|f| f.ends_with(".md"))
            .collect();
        files.sort();
        files
    }

    #[test]
    fn a_note_renamed_under_the_pane_is_followed_and_nothing_typed_is_lost() {
        let (ctx, dir, mut pane) = open_plan("renamed");
        let old = pane.file().to_string();
        // An agent gives it a new title: its file is renamed.
        notes::save(&dir, &old, "# Plan B\n\nfirst words\nagent line\n", &agent(), now_ms()).expect("the agent's edit");
        pane.insert_text("mine ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        wait(&ctx, &mut pane, |p| p.conflict.is_some());
        assert_eq!(pane.file(), "plan-b.md");
        assert!(pane.text().contains("mine "), "typed text stays in the editor");
        // No save is started again and again.
        let writes = pane.writes;
        for _ in 0..20 {
            pane.poll(&ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(pane.writes, writes);
        // Keeping mine writes it over the new file.
        pane.keep_mine(&ctx);
        wait(&ctx, &mut pane, |p| !p.unsaved());
        let text = notes::read(&dir, "plan-b.md").expect("the renamed file");
        assert!(text.contains("mine "), "{text}");
        assert_eq!(md_files(&dir), ["plan-b.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_deleted_note_is_made_again_from_the_editor() {
        let (ctx, dir, mut pane) = open_plan("deleted");
        let old = pane.file().to_string();
        std::fs::remove_file(notes::notes_dir(&dir).join(&old)).expect("the file goes");
        pane.insert_text("typed after ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        let puts = wait(&ctx, &mut pane, |p| p.recreated_at.is_some());
        assert_eq!(puts.len(), 1);
        assert_eq!(puts[0].0, old);
        let files = md_files(&dir);
        assert_eq!(files, [pane.file().to_string()]);
        let text = notes::read(&dir, pane.file()).expect("the new note");
        assert!(text.contains("typed after "), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_made_outside_is_not_overwritten_until_chosen() {
        let (ctx, dir, mut pane) = open_plan("conflict");
        let file = pane.file().to_string();
        let theirs = "# Plan\n\nfirst words\nagent line\n";
        notes::save(&dir, &file, theirs, &agent(), now_ms()).expect("the agent's edit");
        pane.insert_text("mine ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        wait(&ctx, &mut pane, |p| p.conflict.is_some());
        assert_eq!(notes::read(&dir, &file).expect("the file"), theirs, "nothing was written");

        // Use theirs: the editor has the agent's text.
        pane.use_theirs();
        assert_eq!(pane.text(), theirs);
        assert!(!pane.unsaved());

        // Again, and keep mine.
        pane.insert_text("mine ");
        notes::save(&dir, &file, "# Plan\n\nsecond agent edit\n", &agent(), now_ms()).expect("another edit");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        wait(&ctx, &mut pane, |p| p.conflict.is_some());
        pane.keep_mine(&ctx);
        wait(&ctx, &mut pane, |p| !p.unsaved());
        // Mine may have changed the title (the caret can be on its line), renaming the file:
        // read whatever the pane's file is now.
        assert!(notes::read(&dir, pane.file()).expect("the file").contains("mine "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_while_a_save_runs_saves_under_that_saves_file() {
        let (ctx, dir, mut pane) = open_plan("close-saving");
        pane.insert_text("first ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        pane.poll(&ctx);
        assert!(pane.save.running() || !pane.unsaved(), "the save started");
        pane.insert_text("and later ");
        drop(pane);
        let files = md_files(&dir);
        assert_eq!(files.len(), 1, "{files:?}");
        let text = notes::read(&dir, &files[0]).expect("the file");
        assert!(text.contains("first ") && text.contains("and later "), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_re_read_that_began_before_a_save_is_ignored() {
        let (ctx, dir, mut pane) = open_plan("stale");
        let before = pane.text();
        pane.writes = 3;
        pane.reread.start("test-reread", ctx.clone(), || (2, Reread::Text("older text\n".into(), None)));
        for _ in 0..200 {
            pane.poll(&ctx);
            if !pane.reread.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!pane.reread.running());
        assert_eq!(pane.text(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crlf_note_opened_and_closed_is_not_written() {
        let ctx = egui::Context::default();
        let dir = temp_dir("crlf");
        let made = notes::create(&dir, "Plan", "", &agent(), now_ms()).expect("the note is made");
        let path = notes::notes_dir(&dir).join(&made.file);
        std::fs::write(&path, "# Plan\r\n\r\n- [ ] one\r\n").expect("crlf text");
        let before = std::fs::metadata(&path).and_then(|m| m.modified()).expect("mtime");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
        wait(&ctx, &mut pane, |p| p.loaded);
        assert!(!pane.unsaved());
        pane.start_save(&ctx);
        assert!(!pane.save.running(), "nothing to save");
        drop(pane);
        assert_eq!(std::fs::read_to_string(&path).expect("the file"), "# Plan\r\n\r\n- [ ] one\r\n");
        assert_eq!(std::fs::metadata(&path).and_then(|m| m.modified()).expect("mtime"), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_next_save_is_based_on_what_this_one_wrote() {
        let (ctx, dir, mut pane) = open_plan("base");
        pane.insert_text("mine ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        wait(&ctx, &mut pane, |p| !p.unsaved());
        let written = notes::read(&dir, pane.file()).expect("the file");
        assert_eq!(pane.saved_text, written);
        // An agent writes in the gap after that save: the next save doesn't overwrite it.
        notes::save(&dir, pane.file(), "# Plan\n\nthe agent's\n", &agent(), now_ms()).expect("the agent's edit");
        pane.insert_text("more ");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        wait(&ctx, &mut pane, |p| p.conflict.is_some());
        assert!(notes::read(&dir, pane.file()).expect("the file").contains("the agent's"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn remote_folder() -> Folder {
        let target = crate::remote::SshTarget { opts: vec![], destination: "example-host.invalid".into() };
        Folder::remote(store::Host::ssh(target), PathBuf::from("/home/user/project"))
    }

    #[test]
    fn a_remote_note_that_cant_be_reached_keeps_waiting_and_says_why() {
        let ctx = egui::Context::default();
        let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        wait(&ctx, &mut pane, |p| !p.load.running());
        assert!(!pane.loaded);
        assert!(pane.error.is_some());
        assert!(pane.load_retry_at.is_some());
        pane.insert_text("typed ");
        assert_eq!(pane.early.len(), 1);
        assert!(!pane.unsaved());
        // The text comes in (a later try): what was typed is played into it.
        pane.loaded_from(Ok(("# Plan\n".into(), None)));
        assert!(pane.loaded);
        assert!(pane.error.is_none());
        assert!(pane.early.is_empty());
        assert!(pane.text().contains("typed "), "{:?}", pane.text());
        assert!(pane.unsaved());
    }

    #[test]
    fn text_typed_into_a_pane_that_never_loaded_is_kept_on_close() {
        let ctx = egui::Context::default();
        let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        pane.insert_text("lost? ");
        let close = pane.early_close().expect("something to write");
        assert_eq!(close.text, "lost? ");
        assert!(close.conflict && close.file.is_empty());
        // Keys alone are nothing to keep.
        let mut other = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        assert!(other.key(Key::Enter, Modifiers::NONE));
        assert!(other.early_close().is_none());
        drop(pane);
    }

    #[test]
    fn a_new_link_tries_what_waits_at_once() {
        let ctx = egui::Context::default();
        let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        wait(&ctx, &mut pane, |p| !p.load.running());
        let later = pane.load_retry_at.expect("a retry is waiting");
        assert!(later > Instant::now());
        pane.retry_now();
        assert!(pane.load_retry_at.expect("still due") <= Instant::now());
        // A save waiting after an error.
        pane.loaded_from(Ok(("# Plan\n".into(), None)));
        pane.error = Some("Not connected to example-host: gone".into());
        pane.due_at = Some(Instant::now() + RETRY_AFTER);
        pane.retry_now();
        assert!(pane.due_at.expect("due") <= Instant::now());
    }

    #[test]
    fn copies_of_one_title_never_share_a_file() {
        let dir = temp_dir("same-title");
        let paths: Vec<_> = (0..5).map(|_| write_copy(&dir, "# Plan\nwords\n").expect("a copy")).collect();
        let mut unique = paths.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 5, "{paths:?}");
        // Taking one away leaves the others.
        std::fs::remove_file(&paths[0]).expect("removed");
        assert!(paths[1..].iter().all(|p| p.exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_kept_first_goes_once_the_text_is_written() {
        let (folder, copies) = (temp_dir("copy-done"), temp_dir("copy-done-copies"));
        let made = notes::create(&folder, "Plan", "", &Author::You, now_ms()).expect("the note is made");
        let base = notes::read(&folder, &made.file).expect("the file");
        let mut close = Close {
            dir: Folder::local(folder.clone()),
            file: made.file.clone(),
            saved_text: base.clone(),
            saving_text: String::new(),
            text: format!("{base}more\n"),
            conflict: false,
            copy: None,
            make_key: store::make_key(),
        };
        // A local note keeps no copy first: its write is quick and on the frame.
        close.copy_first(Some(&copies));
        assert!(close.copy.is_none());
        // One that has a copy (as a remote one would) loses it once written.
        close.copy = Some(write_copy(&copies, &close.text).expect("a copy"));
        let copy = close.copy.clone().expect("a copy");
        close.write_in(None, Some(&copies));
        assert!(!copy.exists(), "the copy went");
        assert!(notes::read(&folder, &made.file).expect("the file").ends_with("more\n"));
        assert!(take_close_reports().is_empty());
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&copies);
    }

    #[test]
    fn a_close_that_cant_write_keeps_a_local_copy_and_says_so() {
        let dir = temp_dir("copies");
        let mut close = Close {
            dir: remote_folder(),
            file: String::new(),
            saved_text: String::new(),
            saving_text: String::new(),
            text: "# Plan\nwords\n".into(),
            conflict: true,
            copy: None,
            make_key: store::make_key(),
        };
        // The copy is kept before the host is tried (quitting may not wait for it)...
        close.copy_first(Some(&dir));
        let listed = || std::fs::read_dir(&dir).expect("the copies folder").map(|e| e.expect("entry").path()).collect::<Vec<_>>();
        assert_eq!(listed().len(), 1, "kept first");
        // ...and stays, the only one, when the host can't take the text.
        close.write_in(None, Some(&dir));
        let files = listed();
        assert_eq!(files.len(), 1);
        assert!(files[0].file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("plan-") && n.ends_with(".md")));
        assert_eq!(std::fs::read_to_string(&files[0]).expect("the copy"), "# Plan\nwords\n");
        let reports = take_close_reports();
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("\u{201c}Plan\u{201d}") && reports[0].contains(&files[0].display().to_string()), "{reports:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_local_note_that_cant_be_read_opens_empty_and_says_why() {
        let ctx = egui::Context::default();
        let dir = temp_dir("unreadable");
        let made = notes::create(&dir, "Plan", "body\n", &Author::You, now_ms()).expect("the note is made");
        std::fs::write(notes::notes_dir(&dir).join(&made.file), [0xff, 0xfe, 0xfd]).expect("bad bytes");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
        wait(&ctx, &mut pane, |p| p.loaded);
        assert!(pane.text().is_empty());
        assert!(pane.error.is_some());
        assert!(pane.load_retry_at.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_passing_local_read_error_is_tried_again() {
        let ctx = egui::Context::default();
        let dir = temp_dir("passing");
        let mut pane = NotePane::blank(&ctx, Folder::local(dir.clone()), "plan.md".into());
        pane.take_loaded(Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted")));
        assert!(!pane.loaded, "not opened empty for good");
        assert!(pane.error.is_some() && pane.load_retry_at.is_some());
        pane.insert_text("kept ");
        pane.loaded_from(Ok(("# Plan\n".into(), None)));
        assert!(pane.loaded && pane.error.is_none());
        assert!(pane.text().contains("kept "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finish_closes_waits_for_the_threads_but_not_forever() {
        spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_millis(100)));
        let start = Instant::now();
        finish_closes(Duration::from_secs(2));
        assert!(start.elapsed() >= Duration::from_millis(90) && start.elapsed() < Duration::from_secs(2));
        assert!(CLOSES.lock().unwrap().is_empty());
        spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_secs(5)));
        let start = Instant::now();
        finish_closes(Duration::from_millis(100));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_missing_note_still_opens_empty() {
        let ctx = egui::Context::default();
        let dir = temp_dir("missing");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), "nothing.md".into());
        wait(&ctx, &mut pane, |p| p.loaded);
        assert!(pane.error.is_none());
        assert!(pane.text().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_loses_the_connection_keeps_the_text() {
        let (ctx, dir, mut pane) = open_plan("lost-connection");
        wait(&ctx, &mut pane, |p| p.loaded);
        pane.insert_text("kept ");
        let before = pane.text();
        let files = md_files(&dir);
        let gone = io::Error::new(io::ErrorKind::NotConnected, "Not connected to example-host: gone");
        assert!(pane.saved(Err(gone)).is_none());
        assert_eq!(pane.text(), before);
        assert_eq!(pane.error.as_deref(), Some("Not connected to example-host: gone"));
        let due = pane.due_at.expect("a retry is due").saturating_duration_since(Instant::now());
        assert!(due > RETRY_AFTER - Duration::from_secs(1) && due <= RETRY_AFTER, "{due:?}");
        assert_eq!(md_files(&dir), files);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_a_remote_note_doesnt_wait_on_the_frame() {
        let ctx = egui::Context::default();
        let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        pane.loaded_from(Ok(("# Plan\n".into(), None)));
        pane.insert_text("typed ");
        let start = Instant::now();
        drop(pane);
        assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
    }

    #[test]
    fn typing_before_the_text_is_in_is_kept() {
        let ctx = egui::Context::default();
        let dir = temp_dir("early");
        let made = notes::create(&dir, "Plan", "body\n", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
        pane.insert_text("early ");
        assert!(pane.key(Key::Enter, Modifiers::NONE));
        wait(&ctx, &mut pane, |p| p.loaded);
        let text = pane.text();
        assert!(text.contains("early ") && text.contains("# Plan") && text.contains("body"), "{text:?}");
        assert!(pane.unsaved());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_close_after_a_renaming_save_writes_to_the_new_name() {
        let dir = temp_dir("close-chain");
        let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
        let read = notes::read(&dir, &made.file).expect("the file");
        // The running save renamed the note; the close's write comes after it.
        let saving = "# Better plan\n".to_string();
        let Saved::Written(renamed) = notes::save_over(&dir, &made.file, &read, &saving, &Author::You, now_ms()).expect("saved") else {
            panic!("a conflict")
        };
        let close = Close {
            dir: Folder::local(dir.clone()),
            file: made.file.clone(),
            saved_text: read,
            saving_text: saving.clone(),
            text: "# Better plan\nmore\n".into(),
            conflict: false,
            copy: None,
            make_key: store::make_key(),
        };
        close.write(Some(Ok(Done::Written(renamed.clone(), saving))));
        assert_eq!(md_files(&dir), [renamed.file.clone()], "no copy, no second note");
        assert_eq!(notes::read(&dir, &renamed.file).expect("the file"), "# Better plan\nmore\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pane_is_its_note_under_every_name_its_file_had() {
        let (ctx, dir, mut pane) = open_plan("is-note");
        let folder = Folder::local(dir.clone());
        let first = pane.file().to_string();
        assert!(pane.shows(&folder, &first) && !pane.showed(&folder, &first));
        assert!(!pane.shows(&folder, "other.md") && !pane.showed(&folder, "other.md"));
        assert!(!pane.shows(&folder, ""), "a note being made is no file");
        assert!(!pane.shows(&Folder::local(dir.join("elsewhere")), &first), "another folder");
        assert!(!pane.shows(&remote_folder(), &first), "another machine");

        // A save under a new title renames the file: the old name is a former one.
        pane.editor.set_text("# Better plan\nfirst words\n");
        pane.note_changes();
        pane.due_at = Some(Instant::now());
        wait(&ctx, &mut pane, |p| p.file() != first && !p.save.running());
        let renamed = pane.file().to_string();
        assert!(pane.shows(&folder, &renamed));
        assert!(!pane.shows(&folder, &first) && pane.showed(&folder, &first), "the old name still finds it");
        assert!(!pane.showed(&Folder::local(dir.join("elsewhere")), &first));

        // Once another note has that name, it's that note's.
        pane.forget_names(|f| f == first);
        assert!(!pane.showed(&folder, &first));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_remote_pane_is_its_note_however_its_host_is_reached() {
        let ctx = egui::Context::default();
        let pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
        let mut other = remote_folder();
        if let crate::project_notes::store::Place::Host(h) = &mut other.place {
            h.direct = None;
        }
        assert!(pane.shows(&other, "plan.md"));
        let elsewhere = crate::remote::SshTarget { opts: vec![], destination: "other-host.invalid".into() };
        assert!(!pane.shows(&Folder::remote(store::Host::ssh(elsewhere), PathBuf::from("/home/user/project")), "plan.md"));
    }

    #[test]
    fn a_note_made_again_has_its_heading_once() {
        let dir = temp_dir("remade");
        let text = "intro\n\n# Plan\nbody\n";
        let Done::Recreated(note, _) = save_job(&Folder::local(dir.clone()), "", None, "", text, &store::make_key()).expect("made") else {
            panic!("not made")
        };
        assert_eq!(notes::read(&dir, &note.file).expect("the file"), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pane closed just before the delete is still writing: the delete waits for it. Done
    /// first, that write would find the file gone and make the note again.
    #[test]
    fn a_delete_waits_for_a_closed_panes_last_write() {
        let (ctx, dir, pane) = open_plan("delete-closing");
        let folder = Folder::local(dir.clone());
        let file = pane.file.clone();
        let close = Close {
            dir: folder.clone(),
            file: file.clone(),
            saved_text: pane.saved_text.clone(),
            saving_text: String::new(),
            text: "# Plan\ntyped before closing\n".into(),
            conflict: false,
            copy: None,
            make_key: store::make_key(),
        };
        drop(pane);
        spawn_close(folder.clone(), move || {
            std::thread::sleep(Duration::from_millis(300));
            close.write(None);
        });
        let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
        let mut library = crate::project_notes::library::Library::new();
        library.delete(&ctx, folder, file, which, Vec::new(), Vec::new());
        let deadline = Instant::now() + Duration::from_secs(10);
        let done = loop {
            if let Some(done) = library.poll_deleted().pop() {
                break done;
            }
            assert!(Instant::now() < deadline, "never deleted");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(done.result.is_ok(), "{:?}", done.result);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(md_files(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The save is running and hasn't written when the delete comes: the delete waits for
    /// it. Done first, the save would find the file gone and make the note again.
    #[test]
    fn a_delete_waits_for_the_running_save() {
        let (ctx, dir, mut pane) = open_plan("delete-slow-save");
        let folder = Folder::local(dir.clone());
        let (file, base, at) = (pane.file.clone(), pane.saved_text.clone(), folder.clone());
        pane.save.start("nex-test-save", ctx.clone(), move || {
            std::thread::sleep(Duration::from_millis(300));
            save_job(&at, &file, None, &base, "# Plan\nmore\n", &store::make_key())
        });
        let file = pane.file.clone();
        let mut library = crate::project_notes::library::Library::new();
        let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
        library.delete(&ctx, folder, file, which, vec![pane.doom()], Vec::new());
        drop(pane);
        let deadline = Instant::now() + Duration::from_secs(10);
        let done = loop {
            if let Some(done) = library.poll_deleted().pop() {
                break done;
            }
            assert!(Instant::now() < deadline, "never deleted");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(done.result.is_ok(), "{:?}", done.result);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(md_files(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
