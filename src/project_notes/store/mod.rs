//! Where a folder's notes are, and reading and writing them there: on this machine's disk
//! (`nex_host::notes` itself), or on an ssh host, through that host's `nex-host` daemon
//! (`proto::Request::NoteList`, `NoteRead`, `NoteMake`, `NoteSave`, `NoteSeen`, over
//! `remote::host::ask`). The library and the note pane go through here, never through
//! `nex_host::notes` directly, so a remote agent's notes behave as a local one's. A
//! `NoteMake` carries a client-chosen key ([`make_key`]), the same on every retry of one
//! make, so a retry after a lost answer doesn't make another note.
//!
//! Every function blocks (a remote one for a round trip): call them from a job, never on the
//! UI thread. Remote errors are `io::Error`s: a missing note is `NotFound` (as on disk), a
//! host whose nex-host is too old for notes `InvalidInput` (its `bad request`), a lost
//! connection `NotConnected`, saying so, and one that doesn't answer in 20 s `TimedOut` (to be
//! treated like a lost connection).
//!
//! Start at the functions here, one for each thing done to a folder's notes.
//!
//! - `place`: which machine a folder is on ([`Folder`], [`Host`], [`Place`]).
//! - `ask`: one request to a host's nex-host, with a time limit.
//! - `answers`: what a host's answers hold.

mod answers;
mod ask;
mod place;

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use nex_host::notes::{self, Saved};
use nex_host::proto::Request;
use nex_host::util::now_ms;

use crate::project_notes::store::answers::{folders_of, made_of, saved_of};
use crate::project_notes::store::ask::ask;
use crate::project_notes::{Author, Note};

pub use place::{Folder, Host, Place};

pub use nex_host::notes::Identity;

/// Every note in `folder`, the latest edited first (`notes::list`).
pub fn list(folder: &Folder) -> io::Result<Vec<Note>> {
    match &folder.place {
        Place::Local => notes::list(&folder.dir),
        Place::Host(host) => {
            let mut listed = list_on(host, std::slice::from_ref(&folder.dir))?;
            listed.pop().map_or_else(|| Err(io::Error::other("nex-host listed nothing")), |(_, notes)| notes)
        }
    }
}

/// The notes of each of `dirs` on `host`, in one round trip: each folder with its notes or
/// why they couldn't be listed. The whole call fails when the host can't be asked (or is too
/// old for notes: `InvalidInput`).
pub fn list_on(host: &Host, dirs: &[PathBuf]) -> io::Result<Vec<(PathBuf, io::Result<Vec<Note>>)>> {
    let asked: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect();
    let response = ask(host, Request::NoteList { dirs: asked })?;
    folders_of(dirs, response)
}

/// Note `file`'s text, and its metadata (`None` when it isn't listed), with the lines of that
/// text an agent changed that you haven't read (`notes::read_with_note`).
pub fn read(folder: &Folder, file: &str) -> io::Result<(String, Option<Note>)> {
    match &folder.place {
        Place::Local => notes::read_with_note(&folder.dir, file),
        Place::Host(host) => {
            let request = Request::NoteRead { dir: dir_text(folder), file: file.to_string() };
            let response = ask(host, request)?;
            let text = response.text.ok_or_else(|| io::Error::other("nex-host sent no text"))?;
            Ok((text, response.note))
        }
    }
}

/// A new key for one logical make of a note, unique across processes and calls. Choose one
/// per make and pass the same on every retry of it: the make with a key happens at most once
/// (`notes::create_keyed`), so a retry after a lost answer answers with the note it made.
pub fn make_key() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{:x}-{:x}-{:x}", now_ms(), std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// Make a note titled `title` with `body` in `folder` by you (`notes::create_keyed`): the
/// note, and the text its file holds. `key` (see [`make_key`]) makes a retry of the same make
/// answer the note already made.
pub fn create(folder: &Folder, title: &str, body: &str, key: &str) -> io::Result<(Note, String)> {
    match &folder.place {
        Place::Local => {
            let note = notes::create_keyed(&folder.dir, title, body, &Author::You, now_ms(), Some(key))?;
            let text = notes::read(&folder.dir, &note.file)?;
            Ok((note, text))
        }
        Place::Host(host) => {
            let response = ask(
                host,
                Request::NoteMake { dir: dir_text(folder), title: Some(title.to_string()), text: body.to_string(), key: Some(key.to_string()) },
            )?;
            made_of(response, None)
        }
    }
}

/// Make a note holding exactly `text` in `folder` by you (`notes::remake_keyed`): the note,
/// and the text its file holds. `key` as for [`create`].
pub fn remake(folder: &Folder, text: &str, key: &str) -> io::Result<(Note, String)> {
    match &folder.place {
        Place::Local => {
            let note = notes::remake_keyed(&folder.dir, text, &Author::You, now_ms(), Some(key))?;
            let disk = notes::read(&folder.dir, &note.file).unwrap_or_else(|_| text.to_string());
            Ok((note, disk))
        }
        Place::Host(host) => {
            let response = ask(host, Request::NoteMake { dir: dir_text(folder), title: None, text: text.to_string(), key: Some(key.to_string()) })?;
            made_of(response, Some(text))
        }
    }
}

/// Write `text` as note `file`'s text by you, only while the file still holds `base`
/// (`notes::save_over`). A missing file is `NotFound`.
pub fn save_over(folder: &Folder, file: &str, base: &str, text: &str) -> io::Result<Saved> {
    match &folder.place {
        Place::Local => notes::save_over(&folder.dir, file, base, text, &Author::You, now_ms()),
        Place::Host(host) => {
            let request = Request::NoteSave { dir: dir_text(folder), file: file.to_string(), base: base.to_string(), text: text.to_string() };
            saved_of(ask(host, request)?)
        }
    }
}

/// Delete the note `identity` of `folder`, last seen as `file`, and say what its file was
/// called: checked and removed under the folder's lock, on the machine it's on
/// (`notes::delete_if`). `NotFound` when it isn't there; a host whose nex-host is too old to
/// know the request is `InvalidInput`.
pub fn delete(folder: &Folder, file: &str, identity: &Identity) -> io::Result<String> {
    match &folder.place {
        Place::Local => notes::delete_if(&folder.dir, file, identity),
        Place::Host(host) => {
            let request = Request::NoteDelete { dir: dir_text(folder), file: file.to_string(), identity: Some(identity.clone()) };
            Ok(ask(host, request)?.text.unwrap_or_else(|| file.to_string()))
        }
    }
}

/// Move the note `identity` of `folder`, last seen as `file`, into `to`, a folder inside the
/// notes folder (empty: its top), on the machine it's on (`notes::move_if`): the note, under its
/// file name now. Errors as [`delete`]'s, and `InvalidInput` for a name that can't be a folder's.
pub fn move_to(folder: &Folder, file: &str, identity: &Identity, to: &str) -> io::Result<Note> {
    match &folder.place {
        Place::Local => notes::move_if(&folder.dir, file, identity, to),
        Place::Host(host) => {
            let request = Request::NoteMove { dir: dir_text(folder), file: file.to_string(), folder: to.to_string(), identity: identity.clone() };
            ask(host, request)?.note.ok_or_else(|| io::Error::other("the host's answer has no note"))
        }
    }
}

/// You have read the lines `ids` (`FreshLine::id`) of notes in `folder`, which an agent changed:
/// they are highlighted no more (`notes::seen`). A host whose nex-host is too old to know the request is `InvalidInput`.
pub fn seen(folder: &Folder, ids: &[u64]) -> io::Result<()> {
    match &folder.place {
        Place::Local => notes::seen(&folder.dir, ids),
        Place::Host(host) => {
            ask(host, Request::NoteSeen { dir: dir_text(folder), ids: ids.to_vec() })?;
            Ok(())
        }
    }
}

/// Where note `old` is now that its file is gone (`notes::find_moved`), with its text.
pub fn find_moved(folder: &Folder, old: &Note) -> io::Result<Option<(Note, String)>> {
    let Some(note) = (match &folder.place {
        Place::Local => notes::find_moved(&folder.dir, old)?,
        Place::Host(_) => notes::moved_from(old, list(folder)?),
    }) else {
        return Ok(None);
    };
    let (text, _) = read(folder, &note.file)?;
    Ok(Some((note, text)))
}

/// `folder`'s path as the request names it.
fn dir_text(folder: &Folder) -> String {
    folder.dir.to_string_lossy().into_owned()
}

#[cfg(all(test, unix))]
pub mod fake_ssh;
#[cfg(test)]
mod tests;
