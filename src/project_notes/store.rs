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

/// Which note a note is, whatever its file is called now: when it was started, and by whom.
/// A file name alone doesn't say: a retitle renames a note, and the next one made or
/// retitled can take the old name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub started_at: u64,
    /// `None` for a note nothing had recorded: then `started_at` is its file's time, which
    /// another such note can share.
    pub started_by: Option<Author>,
}

impl Identity {
    pub fn of(note: &Note) -> Identity {
        Identity { started_at: note.started_at, started_by: note.started_by.clone() }
    }

    pub fn is(&self, note: &Note) -> bool {
        note.started_at == self.started_at && note.started_by == self.started_by
    }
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

/// Delete note `file` of `folder`: its file and its index entry (`notes::delete`). A missing
/// file is `NotFound`; a host whose nex-host is too old to know the request is `InvalidInput`.
pub fn delete(folder: &Folder, file: &str) -> io::Result<()> {
    match &folder.place {
        Place::Local => notes::delete(&folder.dir, file),
        Place::Host(host) => ask(host, Request::NoteDelete { dir: dir_text(folder), file: file.to_string() }).map(drop),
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
mod tests {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    use nex_host::proto::NoteFolder;

    use super::*;

    fn note(file: &str) -> Note {
        Note { file: file.into(), title: file.into(), started_by: None, started_at: 1, edited_by: None, edited_at: 2, checked: 0, boxes: 0 }
    }

    fn host(name: &str) -> Host {
        Host::ssh(SshTarget { opts: vec![], destination: name.into() })
    }

    fn hash_of(f: &Folder) -> u64 {
        let mut h = DefaultHasher::new();
        f.hash(&mut h);
        h.finish()
    }

    #[test]
    fn a_request_that_gets_no_answer_in_time_gives_up_and_its_host_waits() {
        let target = SshTarget { opts: vec![], destination: "slow-host.invalid".into() };
        let slow = with_timeout(
            target.clone(),
            || {
                std::thread::sleep(Duration::from_millis(400));
                1
            },
            Duration::from_millis(50),
        );
        assert_eq!(slow, None);
        // Asked nothing more while that call runs: no thread or ssh piles up behind it.
        assert!(is_stuck(&target));
        let e = ask(&Host::ssh(target.clone()), Request::NoteList { dirs: vec![] }).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        // Once it ends, the host is asked again.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while is_stuck(&target) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!is_stuck(&target));
        // Two calls given up on for one host: the first to end takes out only its own entry.
        let twice = SshTarget { opts: vec![], destination: "twice-host.invalid".into() };
        let short = || {
            std::thread::sleep(Duration::from_millis(200));
        };
        let long = || {
            std::thread::sleep(Duration::from_millis(1500));
        };
        assert_eq!(with_timeout(twice.clone(), short, Duration::from_millis(20)), None);
        assert_eq!(with_timeout(twice.clone(), long, Duration::from_millis(20)), None);
        std::thread::sleep(Duration::from_millis(500));
        assert!(is_stuck(&twice), "the longer call still runs");
        // An entry past its time is dropped even if its call never ends.
        let never = SshTarget { opts: vec![], destination: "never-host.invalid".into() };
        STUCK.lock().unwrap().push((u64::MAX, never.clone(), Instant::now() - STUCK_FOR));
        assert!(!is_stuck(&never));
        let fast = SshTarget { opts: vec![], destination: "fast-host.invalid".into() };
        assert_eq!(with_timeout(fast.clone(), || 2, Duration::from_secs(5)), Some(2));
        assert!(!is_stuck(&fast));
    }

    #[test]
    fn a_save_that_was_written_or_found_changed() {
        let written = Response { ok: true, note: Some(note("a.md")), ..Response::default() };
        assert_eq!(saved_of(written).unwrap(), Saved::Written(note("a.md")));
        let changed = Response { ok: true, note: Some(note("a.md")), text: Some("new".into()), changed: true, ..Response::default() };
        assert_eq!(saved_of(changed).unwrap(), Saved::Changed { text: "new".into(), note: note("a.md") });
    }

    #[test]
    fn failed_answers_read_as_their_io_errors() {
        let kind = |text: &str| checked(Response::error(text)).unwrap_err().kind();
        assert_eq!(kind("no such note: a.md"), io::ErrorKind::NotFound);
        assert_eq!(kind("bad request: unknown op"), io::ErrorKind::InvalidInput);
        assert_eq!(kind("disk full"), io::ErrorKind::Other);
        assert_eq!(checked(Response { ok: false, ..Response::default() }).unwrap_err().to_string(), "failed");
        assert!(checked(Response::ok()).is_ok());
    }

    #[test]
    fn a_local_delete_removes_the_file_and_a_missing_one_is_not_found() {
        let dir = std::env::temp_dir().join(format!("nex-store-delete-{}", std::process::id()));
        let folder = Folder::local(dir.clone());
        let made = notes::create(&dir, "Plan", "words\n", &Author::You, now_ms()).unwrap();
        assert!(list(&folder).unwrap().iter().any(|n| n.file == made.file));
        delete(&folder, &made.file).unwrap();
        assert!(list(&folder).unwrap().is_empty());
        assert_eq!(delete(&folder, &made.file).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two notes nothing recorded, with equal file times: a host's listing must not take one
    /// for the other renamed. Changes `PATH` (a process of its own under nextest).
    #[test]
    #[cfg(target_os = "linux")]
    fn an_unrecorded_note_is_never_followed_on_a_host() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("nex-store-moved-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let answer = root.join("answer");
        std::fs::write(bin.join("ssh"), "#!/bin/sh\ncat > /dev/null\ncat \"$FAKE_ANSWER\"\n").unwrap();
        std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: the process's own test, before any thread of it reads the environment.
        unsafe {
            std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
            std::env::set_var("FAKE_ANSWER", &answer);
        }
        let folders = vec![NoteFolder { dir: "/home/user/project".into(), notes: vec![note("b.md")], error: None }];
        let listing = Response { ok: true, folders: Some(folders), text: Some("# b\n".into()), ..Response::default() };
        std::fs::write(&answer, format!("{}\n", serde_json::to_string(&listing).unwrap())).unwrap();
        let folder = Folder::remote(host("example-host.invalid"), PathBuf::from("/home/user/project"));
        assert!(find_moved(&folder, &note("a.md")).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A delete over a stand-in `ssh` that records the request it is sent and answers with
    /// what the test says: a `note_delete` goes out, an ok answer is `Ok`, and the `bad request`
    /// an older nex-host answers is `InvalidInput`. Changes `PATH` (every test of nextest
    /// runs in a process of its own).
    #[test]
    #[cfg(target_os = "linux")]
    fn a_delete_on_a_host_sends_note_delete_and_an_old_host_is_invalid_input() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("nex-store-fake-ssh-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let (log, answer) = (root.join("log"), root.join("answer"));
        std::fs::write(bin.join("ssh"), "#!/bin/sh\ncat >> \"$FAKE_LOG\"\ncat \"$FAKE_ANSWER\"\n").unwrap();
        std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: the process's own test, before any thread of it reads the environment.
        unsafe {
            std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
            std::env::set_var("FAKE_LOG", &log);
            std::env::set_var("FAKE_ANSWER", &answer);
        }
        let folder = Folder::remote(host("example-host.invalid"), PathBuf::from("/home/user/project"));

        std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::ok()).unwrap())).unwrap();
        delete(&folder, "plan.md").unwrap();
        let sent = std::fs::read_to_string(&log).unwrap();
        assert!(sent.contains("note_delete") && sent.contains("plan.md") && sent.contains("/home/user/project"), "sent: {sent}");

        std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::error("bad request: unknown op")).unwrap())).unwrap();
        assert_eq!(delete(&folder, "plan.md").unwrap_err().kind(), io::ErrorKind::InvalidInput);

        std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::error("no such note: plan.md")).unwrap())).unwrap();
        assert_eq!(delete(&folder, "plan.md").unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_listing_maps_back_to_the_folders_asked() {
        let dirs = [PathBuf::from("/home/user/a"), PathBuf::from("/home/user/b"), PathBuf::from("/home/user/c")];
        let folders = vec![
            NoteFolder { dir: "/home/user/a".into(), notes: vec![note("a.md")], error: None },
            NoteFolder { dir: "/home/user/b".into(), notes: vec![], error: Some("permission denied".into()) },
        ];
        let listed = folders_of(&dirs, Response { ok: true, folders: Some(folders), ..Response::default() }).unwrap();
        assert_eq!(listed.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>(), dirs);
        assert_eq!(listed[0].1.as_ref().unwrap(), &vec![note("a.md")]);
        assert_eq!(listed[1].1.as_ref().unwrap_err().to_string(), "permission denied");
        assert!(listed[2].1.is_err());
    }

    #[test]
    fn an_answer_without_folders_is_not_a_notes_answer() {
        let e = folders_of(&[PathBuf::from("/home/user/a")], Response::ok()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn make_keys_differ() {
        let keys: std::collections::HashSet<String> = (0..1000).map(|_| make_key()).collect();
        assert_eq!(keys.len(), 1000);
    }

    #[test]
    fn a_local_make_with_one_key_is_made_once() {
        let dir = std::env::temp_dir().join(format!("nex-store-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let folder = Folder::local(dir.clone());
        let key = make_key();
        let (one, _) = create(&folder, "Untitled", "", &key).expect("made");
        let (again, _) = create(&folder, "Untitled", "", &key).expect("made again");
        assert_eq!(one.file, again.file);
        let (other, _) = create(&folder, "Untitled", "", &make_key()).expect("made another");
        assert_ne!(one.file, other.file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_made_note_comes_with_its_text() {
        let made = Response { ok: true, note: Some(note("a.md")), text: Some("# A\n".into()), ..Response::default() };
        assert_eq!(made_of(made, Some("sent")).unwrap(), (note("a.md"), "# A\n".to_string()));
        let bare = Response { ok: true, note: Some(note("a.md")), ..Response::default() };
        assert_eq!(made_of(bare, Some("sent")).unwrap().1, "sent");
    }

    #[test]
    fn folders_on_the_same_host_are_equal_however_it_is_reached() {
        let dir = PathBuf::from("/home/user/project");
        let a = Folder::remote(host("example-host"), dir.clone());
        let b = Folder::remote(host("example-host"), dir.clone());
        assert_eq!((&a, hash_of(&a)), (&b, hash_of(&b)));
        assert_ne!(a, Folder::remote(host("devbox"), dir.clone()));
        assert_ne!(a, Folder::local(dir));
    }
}
