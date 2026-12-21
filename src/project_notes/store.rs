//! Where a folder's notes are, and reading and writing them there: on this machine's disk
//! (`nex_host::notes` itself), or on an ssh host, through that host's `nex-host` daemon
//! (`proto::Request::NoteList`, `NoteRead`, `NoteMake`, `NoteSave`, over
//! `remote::host::ask`). The library and the note pane go through here, never through
//! `nex_host::notes` directly, so a remote agent's notes behave as a local one's.
//!
//! Every function blocks (a remote one for a round trip): call them from a job, never on the
//! UI thread. Remote errors are `io::Error`s: a missing note is `NotFound` (as on disk), a
//! host whose nex-host is too old for notes `InvalidInput` (its `bad request`), a lost
//! connection `NotConnected`, saying so.

// TEMPORARY for the build's parts; the lead removes it when the parts are in.
#![allow(dead_code)]

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use nex_host::notes::{self, Saved};
use nex_host::util::now_ms;

use crate::project_notes::{Author, Note};
use crate::remote::SshTarget;
use crate::remote::ssh::host::RemoteHost;

/// An ssh host whose notes nex reaches through its `nex-host`: the host's name as the Agents
/// pane has it ([`SshTarget`]), and the window's own connection when that host is the one the
/// window is connected to (Android, `--remote`), which is how nex reaches it there.
/// Two are the same host when their targets are: `direct` is only how to get there.
#[derive(Clone)]
pub struct Host {
    pub target: SshTarget,
    pub direct: Option<Arc<RemoteHost>>,
}

impl Host {
    /// The host `target`, reached by running `ssh`.
    pub fn ssh(target: SshTarget) -> Host {
        Host { target, direct: None }
    }

    /// How [`remote::host::ask`](crate::remote::host::ask) reaches it.
    pub fn reach(&self) -> crate::remote::host::Reach<'_> {
        match &self.direct {
            Some(h) => crate::remote::host::Reach::Direct(h),
            None => crate::remote::host::Reach::Ssh(&self.target),
        }
    }
}

impl PartialEq for Host {
    fn eq(&self, other: &Host) -> bool {
        self.target == other.target
    }
}

impl Eq for Host {}

impl std::hash::Hash for Host {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.target.hash(state);
    }
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("target", &self.target).field("direct", &self.direct.is_some()).finish()
    }
}

/// Which machine a folder is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// This one.
    Local,
    /// An ssh host.
    Host(Host),
}

/// A folder whose notes nex shows: where it is, and its path there. What the library keys
/// folders by, what a note pane edits in, and what the Agents pane's notes rows name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Folder {
    pub place: Place,
    /// Its path on that machine.
    pub dir: PathBuf,
}

impl Folder {
    /// Folder `dir` on this machine.
    pub fn local(dir: PathBuf) -> Folder {
        Folder { place: Place::Local, dir }
    }

    /// Folder `dir` on `host`.
    pub fn remote(host: Host, dir: PathBuf) -> Folder {
        Folder { place: Place::Host(host), dir }
    }

    /// The host it's on; `None` on this machine.
    pub fn host(&self) -> Option<&Host> {
        match &self.place {
            Place::Local => None,
            Place::Host(h) => Some(h),
        }
    }

    /// Whether it's on this machine.
    pub fn is_local(&self) -> bool {
        self.place == Place::Local
    }

    /// The folder, as the note pane's header shows it: `~/work/demo`, with `on <host>` after
    /// it when it's on an ssh host (`~/work/demo on devbox`).
    pub fn label(&self) -> String {
        let dir = crate::uri::tilde(&self.dir);
        match &self.place {
            Place::Local => dir,
            Place::Host(h) => format!("{dir} on {}", h.target.host()),
        }
    }
}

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
    // Part B (the build) writes this.
    let _ = (host, dirs);
    Err(not_yet())
}

/// Note `file`'s text, and its metadata (`None` when it isn't listed).
pub fn read(folder: &Folder, file: &str) -> io::Result<(String, Option<Note>)> {
    match &folder.place {
        Place::Local => {
            let text = notes::read(&folder.dir, file)?;
            Ok((text, notes::find(&folder.dir, file)?))
        }
        Place::Host(_) => Err(not_yet()),
    }
}

/// Make a note titled `title` with `body` in `folder` by you (`notes::create`): the note, and
/// the text its file holds.
pub fn create(folder: &Folder, title: &str, body: &str) -> io::Result<(Note, String)> {
    match &folder.place {
        Place::Local => {
            let note = notes::create(&folder.dir, title, body, &Author::You, now_ms())?;
            let text = notes::read(&folder.dir, &note.file)?;
            Ok((note, text))
        }
        Place::Host(_) => Err(not_yet()),
    }
}

/// Make a note holding exactly `text` in `folder` by you (`notes::remake`): the note, and the
/// text its file holds.
pub fn remake(folder: &Folder, text: &str) -> io::Result<(Note, String)> {
    match &folder.place {
        Place::Local => {
            let note = notes::remake(&folder.dir, text, &Author::You, now_ms())?;
            let disk = notes::read(&folder.dir, &note.file).unwrap_or_else(|_| text.to_string());
            Ok((note, disk))
        }
        Place::Host(_) => Err(not_yet()),
    }
}

/// Write `text` as note `file`'s text by you, only while the file still holds `base`
/// (`notes::save_over`). A missing file is `NotFound`.
pub fn save_over(folder: &Folder, file: &str, base: &str, text: &str) -> io::Result<Saved> {
    match &folder.place {
        Place::Local => notes::save_over(&folder.dir, file, base, text, &Author::You, now_ms()),
        Place::Host(_) => Err(not_yet()),
    }
}

/// Where note `old` is now that its file is gone (`notes::find_moved`), with its text.
pub fn find_moved(folder: &Folder, old: &Note) -> io::Result<Option<(Note, String)>> {
    let Some(note) = (match &folder.place {
        Place::Local => notes::find_moved(&folder.dir, old)?,
        Place::Host(_) => return Err(not_yet()),
    }) else {
        return Ok(None);
    };
    let (text, _) = read(folder, &note.file)?;
    Ok(Some((note, text)))
}

/// Part B replaces every use of this.
fn not_yet() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "remote notes aren't written yet")
}
