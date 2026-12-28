//! Getting a note's text in: the first read, the looks at the file for changes made outside
//! nex, and the input that came before the text did.

use egui::{Key, Modifiers};
use nex_host::notes::UNTITLED;

use crate::project_notes::editor::Editor;
use crate::project_notes::pane::save::RETRY_AFTER;
use std::io;
use std::time::{Duration, Instant};

use crate::project_notes::Note;
use crate::project_notes::pane::NotePane;
use crate::project_notes::store::{self, Folder};

/// How often the file is looked at for changes made outside nex.
const REREAD_EVERY: Duration = Duration::from_secs(2);

/// What a re-read found.
pub(super) enum Reread {
    Text(String, Option<Note>),
    Moved(String, Note),
    Gone,
}

/// Input that came before a note's text was in.
pub(super) enum Early {
    Key(Key, Modifiers),
    Text(String),
    Paste(String),
}

impl NotePane {
    /// Start the first read, or the making of the new note: also how a failed one is tried again.
    pub(super) fn start_load(&mut self) {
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
    pub(super) fn retry_now(&mut self) {
        let now = Instant::now();
        if !self.loaded {
            self.load_retry_at = self.load_retry_at.map(|_| now);
        } else if self.error.is_some() && self.due_at.is_some() {
            self.due_at = Some(now);
        }
    }

    /// Look at the file again if it's due (every 2 s, but not while a save runs or
    /// waits to be tried again): a change made outside nex is taken in.
    pub fn refresh_if_stale(&mut self) {
        if self.held.is_some()
            || !self.loaded
            || self.save.running()
            || self.emptied.is_some()
            || (self.error.is_some() && self.due_at.is_some())
            || self.load.running()
            || self.reread.running()
            || self.read_at.elapsed() < REREAD_EVERY
        {
            return;
        }
        self.start_reread();
    }

    /// Read the file in the background, for [`read_again`](Self::read_again).
    pub(super) fn start_reread(&mut self) {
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

    /// A re-read that is still current: what the file holds now.
    pub(super) fn read_again(&mut self, found: Reread) -> Option<(String, Note)> {
        match found {
            Reread::Text(text, note) => {
                let listed = note.is_some();
                if listed {
                    self.note = note;
                }
                if self.wait_if_emptied(&text) {
                    return None;
                }
                if text != self.saved_text {
                    self.take_theirs(text);
                } else {
                    // No failed save is in the file.
                    self.tried.clear();
                    if listed {
                        self.show_fresh();
                    }
                }
                None
            }
            Reread::Moved(text, note) => {
                let old = std::mem::replace(&mut self.file, note.file.clone());
                self.note = Some(note.clone());
                if !self.wait_if_emptied(&text) {
                    if text != self.saved_text {
                        self.take_theirs(text);
                    } else {
                        self.tried.clear();
                        self.show_fresh();
                    }
                }
                Some((old, note))
            }
            // Kept as it is: the next save makes it again.
            Reread::Gone => {
                self.emptied = None;
                None
            }
        }
    }

    /// The text typed (or pasted) before the note's own was in. `None` when nothing was
    /// (keys alone don't count).
    pub(super) fn early_text(&self) -> Option<String> {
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

    /// The first read or the new note's file is in.
    pub(super) fn loaded_from(&mut self, result: io::Result<(String, Option<Note>)>) -> Option<(String, Note)> {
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
    pub(super) fn take_loaded(&mut self, result: io::Result<(String, Option<Note>)>) -> Option<(String, Note)> {
        self.read_at = Instant::now();
        match &result {
            // A note whose file is gone shows empty; typing in it makes the note (see `save_job`).
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            // A file on this machine that will stay unreadable (not UTF-8, a bad name, a folder,
            // or not ours to read)
            // opens empty as for a missing file, the notice row saying why: waiting would hold the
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
        self.saved_at = self.editor.edit_count();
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
        self.show_fresh();
        self.note.clone().filter(|_| creating).map(|n| (old, n))
    }
}

/// Where note `old` went after its file was renamed outside nex, and its text.
pub(super) fn moved(dir: &Folder, old: Option<&Note>) -> Option<(String, Note)> {
    let (note, text) = store::find_moved(dir, old?).ok()??;
    Some((text, note))
}
