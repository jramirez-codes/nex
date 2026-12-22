//! Where a folder's notes are, and reading and writing them there: on this machine's disk
//! (`nex_host::notes` itself), or on an ssh host, through that host's `nex-host` daemon
//! (`proto::Request::NoteList`, `NoteRead`, `NoteMake`, `NoteSave`, over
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

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use nex_host::notes::{self, Saved};
use nex_host::proto::{self, Request, Response};
use nex_host::util::now_ms;

use crate::project_notes::{Author, Note};
use crate::remote::ssh::host::RemoteHost;
use crate::remote::{self, SshTarget};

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

pub use nex_host::notes::Identity;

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
    let asked: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect();
    let response = ask(host, Request::NoteList { dirs: asked })?;
    folders_of(dirs, response)
}

/// Note `file`'s text, and its metadata (`None` when it isn't listed).
pub fn read(folder: &Folder, file: &str) -> io::Result<(String, Option<Note>)> {
    match &folder.place {
        Place::Local => {
            let text = notes::read(&folder.dir, file)?;
            Ok((text, notes::find(&folder.dir, file)?))
        }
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

/// Send `request` to `host`'s nex-host. A host that can't be reached is `NotConnected`; a
/// failed answer is its error (see `note_error`). One that doesn't answer in [`ASK_TIMEOUT`]
/// is `TimedOut`, and until that call ends on its own (its ssh gives up) the host is asked
/// nothing more: every request meanwhile is `TimedOut` at once, so a hung host never piles up
/// threads and ssh processes, one per listing and save retry.
fn ask(host: &Host, request: Request) -> io::Result<Response> {
    let name = host.target.host();
    let waiting = || io::Error::new(io::ErrorKind::TimedOut, format!("Not connected to {name}: no answer in {} s", ASK_TIMEOUT.as_secs()));
    if is_stuck(&host.target) {
        return Err(waiting());
    }
    let reach = host.clone();
    let answer = with_timeout(host.target.clone(), move || remote::host::ask(reach.reach(), &request), ASK_TIMEOUT).ok_or_else(waiting)?;
    let response = answer.map_err(|e| io::Error::new(io::ErrorKind::NotConnected, format!("Not connected to {name}: {e}")))?;
    checked(response)
}

/// The longest nex waits for a host's answer to one request. A host whose ssh hangs would
/// otherwise hold its listing job (and a note pane's save) until ssh gave up, if ever.
const ASK_TIMEOUT: Duration = Duration::from_secs(20);

/// The requests that outlived [`ASK_TIMEOUT`] and still run, each as (its call's number, its
/// host, when it was given up on). A host with one is asked nothing more until it ends, or
/// for [`STUCK_FOR`] at most: a call that never returns (an ssh with no timeout of its own)
/// then leaves at most one more thread behind per host every [`STUCK_FOR`], rather than
/// shutting the host's notes out for the rest of the session.
static STUCK: Mutex<Vec<(u64, SshTarget, Instant)>> = Mutex::new(Vec::new());

/// How long a host with a call given up on is left alone (see [`STUCK`]).
const STUCK_FOR: Duration = Duration::from_secs(120);

/// The number of the next call [`with_timeout`] makes (to tell its entry in [`STUCK`] apart).
static CALLS: AtomicU64 = AtomicU64::new(0);

/// Whether `target` has a request still running past its time (see [`STUCK`]). Entries past
/// [`STUCK_FOR`] are dropped.
fn is_stuck(target: &SshTarget) -> bool {
    let mut stuck = STUCK.lock().unwrap_or_else(PoisonError::into_inner);
    stuck.retain(|(_, _, since)| since.elapsed() < STUCK_FOR);
    stuck.iter().any(|(_, t, _)| t == target)
}

/// How a call [`with_timeout`] runs stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Running,
    /// Its caller gave up waiting: its host is in [`STUCK`] until it ends.
    Abandoned,
    Done,
}

/// What `f` (a request to host `target`) returns, run on a thread of its own, or `None` when
/// it hasn't returned within `limit`. Then `target` is [`STUCK`] until `f` returns, when its
/// thread takes it out again.
fn with_timeout<T: Send + 'static>(target: SshTarget, f: impl FnOnce() -> T + Send + 'static, limit: Duration) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    let call = Arc::new(Mutex::new(Call::Running));
    let theirs = Arc::clone(&call);
    let number = CALLS.fetch_add(1, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("nex-notes-ask".into())
        .spawn(move || {
            let answer = f();
            let mut call = theirs.lock().unwrap_or_else(PoisonError::into_inner);
            if *call == Call::Abandoned {
                STUCK.lock().unwrap_or_else(PoisonError::into_inner).retain(|(n, _, _)| *n != number);
            }
            *call = Call::Done;
            let _ = tx.send(answer);
        })
        .ok()?;
    if let Ok(answer) = rx.recv_timeout(limit) {
        return Some(answer);
    }
    // Under the call's lock, so its thread, if it ends now, either was in time or sees this.
    let mut state = call.lock().unwrap_or_else(PoisonError::into_inner);
    if *state == Call::Done {
        drop(state);
        return rx.recv().ok();
    }
    *state = Call::Abandoned;
    STUCK.lock().unwrap_or_else(PoisonError::into_inner).push((number, target, Instant::now()));
    None
}

/// `response` when it's ok, else its error as an `io::Error` (`failed` when it gave no text).
fn checked(response: Response) -> io::Result<Response> {
    if response.ok { Ok(response) } else { Err(proto::note_error(response.error.as_deref().unwrap_or("failed"))) }
}

/// What a `NoteList` answer holds, for each of `dirs` in the order asked.
fn folders_of(dirs: &[PathBuf], response: Response) -> io::Result<Vec<(PathBuf, io::Result<Vec<Note>>)>> {
    let folders = response.folders.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "nex-host sent no folders: it is too old for notes"))?;
    let mut folders = folders.into_iter();
    Ok(dirs
        .iter()
        .map(|dir| {
            let notes = match folders.next() {
                Some(folder) => match folder.error {
                    Some(e) => Err(io::Error::other(e)),
                    None => Ok(folder.notes),
                },
                None => Err(io::Error::other("nex-host didn't list this folder")),
            };
            (dir.clone(), notes)
        })
        .collect())
}

/// What a `NoteMake` answer holds: the note, and the text its file holds (`sent` when the
/// answer has none).
fn made_of(response: Response, sent: Option<&str>) -> io::Result<(Note, String)> {
    let note = response.note.ok_or_else(|| io::Error::other("nex-host sent no note"))?;
    let text = match (response.text, sent) {
        (Some(text), _) => text,
        (None, Some(sent)) => sent.to_string(),
        (None, None) => return Err(io::Error::other("nex-host sent no text")),
    };
    Ok((note, text))
}

/// What a `NoteSave` answer says happened.
fn saved_of(response: Response) -> io::Result<Saved> {
    let note = response.note.ok_or_else(|| io::Error::other("nex-host sent no note"))?;
    if response.changed {
        let text = response.text.ok_or_else(|| io::Error::other("nex-host sent no text"))?;
        Ok(Saved::Changed { text, note })
    } else {
        Ok(Saved::Written(note))
    }
}

#[cfg(test)]
mod tests;
