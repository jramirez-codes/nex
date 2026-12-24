//! Answers about notes: list, read, make, delete and save the notes of a folder.

use nex_host::notes::{self, Author, Saved};
use nex_host::paths::expand_home;
use nex_host::proto::{NoteFolder, Response, note_failure};
use nex_host::util::now_ms;

/// You have read the lines `ids`, which an agent changed.
pub(super) fn note_seen(dir: &str, ids: &[u64]) -> Response {
    match notes::seen(&expand_home(dir), ids) {
        Ok(()) => Response::ok(),
        Err(e) => note_failure(&e),
    }
}

/// Each folder's notes, in the order asked; one that can't be listed says why.
pub(super) fn note_list(dirs: Vec<String>) -> Response {
    let folders = dirs
        .into_iter()
        .map(|dir| match notes::list(&expand_home(&dir)) {
            Ok(notes) => NoteFolder { dir, notes, error: None },
            Err(e) => NoteFolder { dir, notes: Vec::new(), error: Some(e.to_string()) },
        })
        .collect();
    Response { ok: true, folders: Some(folders), ..Response::default() }
}

/// Note `file`'s text and metadata.
pub(super) fn note_read(dir: &str, file: &str) -> Response {
    match notes::read_with_note(&expand_home(dir), file) {
        Ok((text, note)) => Response { ok: true, text: Some(text), note, ..Response::default() },
        Err(e) => note_failure(&e),
    }
}

/// A new note by you: titled (`text` is the body), or `text` as the whole note. Answered
/// with the note and the text its file holds (`text` itself when that can't be read back).
pub(super) fn note_make(dir: &str, title: Option<&str>, text: &str, key: Option<&str>) -> Response {
    let dir = expand_home(dir);
    let made = match title {
        Some(title) => notes::create_keyed(&dir, title, text, &Author::You, now_ms(), key),
        None => notes::remake_keyed(&dir, text, &Author::You, now_ms(), key),
    };
    match made {
        Ok(note) => {
            let disk = notes::read(&dir, &note.file).unwrap_or_else(|_| text.to_string());
            Response { ok: true, text: Some(disk), note: Some(note), ..Response::default() }
        }
        Err(e) => note_failure(&e),
    }
}

/// Remove note `file` of folder `dir`; with `identity`, only that note, answering with the
/// file it was in.
pub(super) fn note_delete(dir: &str, file: &str, identity: Option<&notes::Identity>) -> Response {
    let dir = expand_home(dir);
    let deleted = match identity {
        None => notes::delete(&dir, file).map(|()| file.to_string()),
        Some(identity) => notes::delete_if(&dir, file, identity),
    };
    match deleted {
        Ok(name) => Response { text: Some(name), ..Response::ok() },
        Err(e) => note_failure(&e),
    }
}

/// `text` over note `file`, only while it still holds `base`.
pub(super) fn note_save(dir: &str, file: &str, base: &str, text: &str) -> Response {
    match notes::save_over(&expand_home(dir), file, base, text, &Author::You, now_ms()) {
        Ok(Saved::Written(note)) => Response { ok: true, note: Some(note), ..Response::default() },
        Ok(Saved::Changed { text, note }) => Response { ok: true, changed: true, text: Some(text), note: Some(note), ..Response::default() },
        Err(e) => note_failure(&e),
    }
}

/// Move note `identity`, last seen as `file`, into `folder` of `dir`'s notes folder: answered
/// with the note, under its file name now.
pub(super) fn note_move(dir: &str, file: &str, folder: &str, identity: &notes::Identity) -> Response {
    match notes::move_if(&expand_home(dir), file, identity, folder) {
        Ok(note) => Response { ok: true, note: Some(note), ..Response::default() },
        Err(e) => note_failure(&e),
    }
}
