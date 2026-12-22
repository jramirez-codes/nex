//! Each watched folder's notes, as [`store::list`](crate::project_notes::store::list) last
//! read them, re-read in the background so the Agents pane only reads what's here. Folders
//! are [`Folder`]s: on this machine, or on an ssh host (listed through its nex-host). The app
//! watches the folders its agents work in; a note pane puts its own saves in at once.
//!
//! Listing jobs run at once: one lists the local folders one by one, and each host has one of
//! its own that lists its folders in one request, so a slow host holds up no local folder and
//! no other host. A host's folders are listed less often than local ones (each listing is a
//! round trip). A host whose nex-host is too old
//! for notes has no notes to show, and isn't asked again for a while (the user may update it
//! by hand meanwhile); one that can't be reached keeps the notes shown last.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::jobs::{Job, Jobs};
use crate::project_notes::Note;
use crate::project_notes::pane::{self, Doomed};
use crate::project_notes::store::{self, Folder, Host, Identity};

/// How long after a folder's listing finished it is listed again.
const RELIST_AFTER: Duration = Duration::from_secs(3);

/// How long after a folder on an ssh host was listed it is listed again: each listing is a
/// round trip to the host.
const REMOTE_RELIST_AFTER: Duration = Duration::from_secs(10);

/// How long a host whose nex-host is too old for notes is left alone before it is asked again.
const OLD_HOST_RECHECK: Duration = Duration::from_secs(60);

/// How long a delete waits for closed panes' last writes into its folder.
const CLOSES_WAIT: Duration = Duration::from_secs(60);

/// What one listing job brings back: each folder it listed and what it found.
type Listing = Vec<(Folder, io::Result<Vec<Note>>)>;

/// What is kept about a delete under way: the folder, the file asked for, which note, and the
/// copies of unsaved text to remove once it worked.
type Deleting = (Folder, String, Identity, Vec<PathBuf>);

/// A note being deleted, left out of every listing until that is done.
struct Going {
    folder: Folder,
    /// The file name the delete was asked under.
    file: String,
    identity: Identity,
    /// Its row as last listed: shown again if the delete fails.
    row: Option<Note>,
}

impl Going {
    /// Whether `note`, listed in its folder, is the one going: by identity, so another note
    /// that takes its name still shows. One nothing recorded is its name and file time.
    fn is(&self, note: &Note) -> bool {
        self.identity.is(note) && (self.identity.started_by.is_some() || note.file == self.file)
    }
}

/// How one delete went.
pub struct Deleted {
    pub folder: Folder,
    /// The name the note had when it was deleted (a save it waited for may have renamed it).
    pub file: String,
    /// `NotFound` when it was gone already.
    pub result: io::Result<()>,
    /// The copies of its panes' unsaved text still on disk: none when it was deleted.
    pub copies: Vec<PathBuf>,
}

/// Each watched folder's notes (see the module docs).
#[derive(Default)]
pub struct Library {
    /// Bumped whenever any folder's notes change: the Agents pane makes its rows again.
    generation: u64,
    by_dir: HashMap<Folder, Vec<Note>>,
    /// The folders `watch` was last given.
    requested: Vec<Folder>,
    /// The folders listed so far, and when each one's last listing finished.
    watched: HashMap<Folder, Instant>,
    /// The listing of local folders under way, one job for every folder it was started for,
    /// and when it started.
    listing: Job<Listing>,
    listing_since: Option<Instant>,
    /// The same for each host's folders, a job of their own per host and when it started: a
    /// host that is slow to answer holds up no local folder and no other host.
    host_listings: HashMap<Host, (Job<Listing>, Instant)>,
    /// When a note pane last [`put`](Library::put) a save into each folder: a listing that
    /// started before it may not have seen that save, and is dropped for that folder.
    put_at: HashMap<Folder, Instant>,
    /// The hosts whose nex-host is too old for notes, and when that was found out: their
    /// folders have no notes, and aren't listed again until [`OLD_HOST_RECHECK`] has passed.
    old_hosts: HashMap<Host, Instant>,
    /// The deletes under way, each with the folder and file it deletes.
    deleting: Jobs<(String, io::Result<()>), Deleting>,
    /// The notes those deletes are for.
    going: Vec<Going>,
}

impl Library {
    pub fn new() -> Library {
        Library::default()
    }

    /// Changes whenever any folder's notes do.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Folder `folder`'s notes, the latest edited first, or `None` when it has no notes for
    /// nex to show: a folder on a host that hasn't been listed yet, or whose nex-host is too
    /// old for notes. A local folder always has some (none before it's listed). The Agents
    /// pane shows a Notes group exactly when this is `Some`.
    pub fn notes(&self, folder: &Folder) -> Option<&[Note]> {
        if folder.host().is_some_and(|h| self.old_hosts.contains_key(h)) {
            return None;
        }
        match self.by_dir.get(folder) {
            Some(notes) => Some(notes.as_slice()),
            None if folder.is_local() => Some(&[]),
            None => None,
        }
    }

    /// Set folder `dir`'s notes to `notes` (sorted here, latest edited first), bumping the
    /// generation if they differ. A note being deleted stays out, whatever lists it.
    pub fn set(&mut self, dir: Folder, mut notes: Vec<Note>) {
        for going in self.going.iter_mut().filter(|g| g.folder == dir) {
            if let Some(at) = notes.iter().position(|n| going.is(n)) {
                going.row = Some(notes.remove(at));
            }
        }
        notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
        if self.by_dir.get(&dir) != Some(&notes) {
            self.by_dir.insert(dir, notes);
            self.generation += 1;
        }
    }

    /// A note pane saved `note` in `dir` (it was `old_file`, which a new title renames):
    /// it replaces that entry now, without waiting for the next listing.
    pub fn put(&mut self, dir: &Folder, old_file: &str, note: Note) {
        let mut notes: Vec<Note> =
            self.notes(dir).unwrap_or_default().iter().filter(|n| n.file != old_file && n.file != note.file).cloned().collect();
        notes.push(note);
        self.put_at.insert(dir.clone(), Instant::now());
        self.set(dir.clone(), notes);
    }

    /// Note `file` of `dir` was deleted: its entry goes now, and a listing that began before
    /// this (and still has it) doesn't bring it back; the next listing is the truth.
    pub fn remove(&mut self, dir: &Folder, file: &str) {
        let Some(listed) = self.notes(dir) else { return };
        let notes: Vec<Note> = listed.iter().filter(|n| n.file != file).cloned().collect();
        self.put_at.insert(dir.clone(), Instant::now());
        self.set(dir.clone(), notes);
    }

    /// Delete the note `identity` of `dir`, last seen as `file` (its file and index entry,
    /// [`store::delete`]), in the background, and take it out of the list now, and of every
    /// listing until it's done. Another note that has taken the name is left alone. Closed panes' writes into `dir` and
    /// `saves`, the saves its panes had running, are waited for first, and the name they left the note under is what is
    /// deleted. `copies` of unsaved text are removed once it's gone. What happens to it is
    /// told by [`poll_deleted`](Self::poll_deleted).
    pub fn delete(&mut self, ctx: &egui::Context, dir: Folder, file: String, identity: Identity, mut saves: Vec<Doomed>, copies: Vec<PathBuf>) {
        self.going.push(Going { folder: dir.clone(), file: file.clone(), identity: identity.clone(), row: None });
        if let Some(listed) = self.notes(&dir).map(<[Note]>::to_vec) {
            self.set(dir.clone(), listed);
        }
        let (folder, mut name, made) = (dir.clone(), file.clone(), copies.clone());
        self.deleting.push("nex-note-delete", ctx.clone(), (dir, file, identity.clone(), copies), move || {
            let result = delete_after(&folder, &mut name, identity, &mut saves);
            if result.is_ok() {
                made.iter().for_each(|path| _ = std::fs::remove_file(path));
            }
            (name, result)
        });
    }

    /// Wait until every delete under way has finished, or `limit` has passed: for the app's
    /// quit. How they went is dropped; a failed one's copies stay, and the next run says so.
    pub fn finish_deletes(&mut self, limit: Duration) {
        let deadline = Instant::now() + limit;
        loop {
            self.deleting.poll();
            if self.deleting.is_empty() || Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The deletes that finished (a thread that died is `Other`).
    pub fn poll_deleted(&mut self) -> Vec<Deleted> {
        let done = self.deleting.poll();
        done.into_iter()
            .map(|((folder, asked, identity, mut copies), done)| {
                let (file, result) = done.unwrap_or_else(|| (asked.clone(), Err(io::Error::other("the delete didn't finish"))));
                copies.retain(|path| path.exists());
                self.done_going(&folder, &asked, &identity, &result);
                Deleted { folder, file, result, copies }
            })
            .collect()
    }

    /// Whether `file` of `folder` is a note being deleted: not to be opened. Not once another
    /// note is listed under the name.
    pub fn is_deleting(&self, folder: &Folder, file: &str) -> bool {
        let named = |g: &Going| g.file == file || g.row.as_ref().is_some_and(|n| n.file == file);
        self.going.iter().any(|g| g.folder == *folder && named(g)) && !self.notes(folder).unwrap_or_default().iter().any(|n| n.file == file)
    }

    /// The delete of note `identity` of `dir`, asked as `file`, is done: listings show it
    /// again if it's still there, from now.
    fn done_going(&mut self, dir: &Folder, file: &str, identity: &Identity, result: &io::Result<()>) {
        let Some(at) = self.going.iter().position(|g| g.folder == *dir && g.file == file && g.identity == *identity) else { return };
        let going = self.going.remove(at);
        // A listing begun before now may hold what was deleted.
        self.put_at.insert(dir.clone(), Instant::now());
        let failed = result.as_ref().is_err_and(|e| e.kind() != io::ErrorKind::NotFound);
        let Some(row) = going.row.filter(|_| failed) else { return };
        let mut notes = self.notes(dir).unwrap_or_default().to_vec();
        if !notes.iter().any(|n| n.file == row.file) {
            notes.push(row);
            self.set(dir.clone(), notes);
        }
    }

    /// Keep the folders `dirs` listed (the agents' folders): a new one is listed at once,
    /// every one again every few seconds, in the background; a folder no longer in `dirs` is
    /// dropped. Call it every poll.
    pub fn watch(&mut self, ctx: &egui::Context, dirs: Vec<Folder>) {
        self.watched.retain(|d, _| dirs.contains(d));
        self.put_at.retain(|d, _| dirs.contains(d));
        let mut dropped_notes = false;
        self.by_dir.retain(|d, notes| {
            let keep = dirs.contains(d);
            dropped_notes |= !keep && !notes.is_empty();
            keep
        });
        if dropped_notes {
            self.generation += 1;
        }
        self.old_hosts.retain(|h, _| dirs.iter().any(|d| d.host() == Some(h)));
        self.requested.clone_from(&dirs);
        let now = Instant::now();
        // A host no folder is on any more: its job (if running) is dropped, which doesn't wait.
        self.host_listings.retain(|h, _| dirs.iter().any(|d| d.host() == Some(h)));
        let (remote, local): (Vec<Folder>, Vec<Folder>) = self.due(&dirs, now).into_iter().partition(|d| !d.is_local());
        if !local.is_empty() && !self.listing.running() {
            let listed = local.clone();
            if self.listing.start("nex-notes-list", ctx.clone(), move || list_local(listed)) {
                self.listing_since = Some(now);
            } else {
                // Try again in a few seconds rather than every poll.
                local.into_iter().for_each(|d| _ = self.watched.insert(d, now));
            }
        }
        let mut hosts: Vec<(Host, Vec<Folder>)> = Vec::new();
        for folder in remote {
            let Some(host) = folder.host().cloned() else { continue };
            match hosts.iter_mut().find(|(h, _)| *h == host) {
                Some((_, folders)) => folders.push(folder),
                None => hosts.push((host, vec![folder])),
            }
        }
        for (host, folders) in hosts {
            let (job, since) = self.host_listings.entry(host.clone()).or_insert_with(|| (Job::new(), now));
            if job.running() {
                continue;
            }
            let listed = folders.clone();
            if job.start("nex-notes-list-host", ctx.clone(), move || list_host(&host, listed)) {
                *since = now;
            } else {
                folders.into_iter().for_each(|d| _ = self.watched.insert(d, now));
            }
        }
    }

    /// The folders of `dirs` to list at `now`, each once: those not listed lately (a local
    /// one [`RELIST_AFTER`], one on a host [`REMOTE_RELIST_AFTER`]), except a too-old host's
    /// until [`OLD_HOST_RECHECK`] has passed.
    fn due(&self, dirs: &[Folder], now: Instant) -> Vec<Folder> {
        let mut due = Vec::new();
        for dir in dirs {
            let (after, since) = match dir.host() {
                None => (RELIST_AFTER, self.watched.get(dir)),
                Some(host) => match self.old_hosts.get(host) {
                    Some(found) => (OLD_HOST_RECHECK, Some(found)),
                    None => (REMOTE_RELIST_AFTER, self.watched.get(dir)),
                },
            };
            let fresh = since.is_some_and(|at| now.saturating_duration_since(*at) < after);
            if !fresh && !due.contains(dir) {
                due.push(dir.clone());
            }
        }
        due
    }

    /// Take the listings that finished. Returns whether any folder's notes changed.
    pub fn poll(&mut self) -> bool {
        let before = self.generation;
        let now = Instant::now();
        if let Some(listed) = self.listing.poll() {
            self.take(listed, self.listing_since, now);
        }
        let mut hosts_listed = Vec::new();
        for (job, since) in self.host_listings.values_mut() {
            if let Some(listed) = job.poll() {
                hosts_listed.push((listed, *since));
            }
        }
        for (listed, since) in hosts_listed {
            self.take(listed, Some(since), now);
        }
        self.generation != before
    }

    /// Take what a listing that started at `since` found, at `now`. Returns whether any
    /// folder's notes changed.
    fn take(&mut self, listed: Listing, since: Option<Instant>, now: Instant) -> bool {
        let before = self.generation;
        for (dir, notes) in listed {
            // A folder dropped while its listing ran stays dropped.
            if !self.watching(&dir) {
                continue;
            }
            // A save put in after the listing began: the listing may predate it (a renamed
            // note's old name). Listed again on the next watch.
            if since.zip(self.put_at.get(&dir)).is_some_and(|(since, put)| *put >= since) {
                continue;
            }
            self.watched.insert(dir.clone(), now);
            match notes {
                Ok(notes) => {
                    if let Some(host) = dir.host() {
                        self.old_hosts.remove(host);
                    }
                    self.set(dir, notes);
                }
                // Too old for notes: its folders show none, until it is asked again.
                Err(e) if e.kind() == io::ErrorKind::InvalidInput && !dir.is_local() => self.mark_old(&dir, now),
                // Anything else (a lost connection): what was shown stays. A host known to be
                // too old stays so, and is asked again only after another wait.
                Err(_) => {
                    if let Some(found) = dir.host().and_then(|h| self.old_hosts.get_mut(h)) {
                        *found = now;
                    }
                }
            }
        }
        self.generation != before
    }

    /// The host of `dir` is too old for notes: drop the notes of its folders.
    fn mark_old(&mut self, dir: &Folder, now: Instant) {
        let Some(host) = dir.host() else { return };
        self.old_hosts.insert(host.clone(), now);
        let before = self.by_dir.len();
        self.by_dir.retain(|d, _| d.host() != Some(host));
        if self.by_dir.len() != before {
            self.generation += 1;
        }
    }

    /// Whether `dir` is among the folders kept listed: it was asked for and not dropped since.
    fn watching(&self, dir: &Folder) -> bool {
        self.requested.iter().any(|d| d == dir)
    }
}

/// Wait for closed panes' writes into `dir` and for `saves`, then delete the note
/// `identity`: at `file` when the note there is that one, else where the listing has it
/// now (`file` becomes that name). A write still running stops the delete; after a failed
/// save, a note that isn't found is that save's error, as it may have renamed it.
fn delete_after(dir: &Folder, file: &mut String, mut identity: Identity, saves: &mut [Doomed]) -> io::Result<()> {
    // A closed pane's last write still running would make the note again.
    if !pane::wait_closes(dir, CLOSES_WAIT) {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "the note is still being saved"));
    }
    let mut failed = None;
    for save in saves {
        match save.settle()? {
            // The name it left the note under; and if it had to make the note again, that
            // one is it now.
            Ok(Some(note)) => {
                identity = Identity::of(&note);
                *file = note.file;
            }
            Ok(None) => {}
            Err(e) => failed = Some(e),
        }
    }
    // Only the note that was asked for, wherever it is: the machine that has it checks and
    // removes it under one lock.
    match store::delete(dir, file, &identity) {
        Ok(name) => {
            *file = name;
            Ok(())
        }
        // After a failed save, a note that isn't found is that save's error: it may have
        // renamed it.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(failed.unwrap_or(e)),
        Err(e) => Err(e),
    }
}

/// List the local folders `due`, one by one.
fn list_local(due: Vec<Folder>) -> Listing {
    due.into_iter()
        .map(|folder| {
            let notes = store::list(&folder);
            (folder, notes)
        })
        .collect()
}

/// List `folders`, all on `host`, in one request. A host that can't list as a whole gives each
/// of its folders that error.
fn list_host(host: &Host, folders: Vec<Folder>) -> Listing {
    let dirs: Vec<_> = folders.iter().map(|f| f.dir.clone()).collect();
    match store::list_on(host, &dirs) {
        Ok(per_dir) => {
            let mut per_dir = per_dir.into_iter();
            folders
                .into_iter()
                .map(|folder| {
                    // Each folder's answer is by position; one missing is an error.
                    let notes = per_dir.next().map_or_else(|| Err(io::Error::other("nex-host didn't list this folder")), |(_, notes)| notes);
                    (folder, notes)
                })
                .collect()
        }
        Err(e) => folders.into_iter().map(|f| (f, Err(io::Error::new(e.kind(), e.to_string())))).collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn note(file: &str, edited_at: u64) -> Note {
        Note { file: file.into(), title: file.into(), started_by: None, started_at: 0, edited_by: None, edited_at, checked: 0, boxes: 0 }
    }

    #[test]
    fn an_unknown_folder_has_no_notes() {
        let library = Library::new();
        assert!(library.notes(&Folder::local(PathBuf::from("/tmp/nowhere"))).is_some_and(<[Note]>::is_empty));
        assert_eq!(library.generation(), 0);
    }

    #[test]
    fn set_sorts_the_latest_first_and_bumps_the_generation_on_change() {
        let mut library = Library::new();
        let dir = Folder::local(PathBuf::from("/tmp/demo"));
        library.set(dir.clone(), vec![note("a.md", 1), note("b.md", 5), note("c.md", 3)]);
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["b.md", "c.md", "a.md"]);
        assert_eq!(library.generation(), 1);
        // The same notes again change nothing.
        library.set(dir.clone(), vec![note("c.md", 3), note("a.md", 1), note("b.md", 5)]);
        assert_eq!(library.generation(), 1);
    }

    #[test]
    fn put_replaces_a_renamed_note() {
        let mut library = Library::new();
        let dir = Folder::local(PathBuf::from("/tmp/demo"));
        library.set(dir.clone(), vec![note("untitled.md", 1), note("other.md", 2)]);
        library.put(&dir, "untitled.md", note("plan.md", 9));
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["plan.md", "other.md"]);
        assert_eq!(library.generation(), 2);
    }

    #[test]
    fn remove_drops_the_entry_at_once_and_only_when_listed() {
        let mut library = Library::new();
        let dir = Folder::local(PathBuf::from("/tmp/demo"));
        library.set(dir.clone(), vec![note("a.md", 1), note("b.md", 2)]);
        let before = library.generation();
        library.remove(&dir, "a.md");
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["b.md"]);
        assert_eq!(library.generation(), before + 1);
        // A folder not listed (a host's) has nothing to take it out of.
        let far = remote("example-host", "/home/user/project");
        library.remove(&far, "a.md");
        assert!(library.notes(&far).is_none());
    }

    #[test]
    fn a_listing_that_began_before_a_remove_doesnt_bring_the_note_back() {
        let path = std::env::temp_dir().join(format!("nex-library-remove-{}", std::process::id()));
        let notes_dir = nex_host::notes::notes_dir(&path);
        let dir = Folder::local(path.clone());
        std::fs::create_dir_all(&notes_dir).unwrap();
        std::fs::write(notes_dir.join("untitled.md"), "# Untitled\n").unwrap();
        let ctx = egui::Context::default();
        let mut library = Library::new();
        library.watch(&ctx, vec![dir.clone()]);
        // The note is deleted while that listing (which found it) runs.
        library.remove(&dir, "untitled.md");
        for _ in 0..200 {
            if library.listing.thread_ended() && !library.listing.running() {
                break;
            }
            library.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        library.poll();
        assert!(library.notes(&dir).unwrap_or_default().is_empty());
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn a_dropped_folder_loses_its_notes() {
        let mut library = Library::new();
        let (keep, drop) = (Folder::local(PathBuf::from("/tmp/keep")), Folder::local(PathBuf::from("/tmp/drop")));
        library.set(keep.clone(), vec![note("a.md", 1)]);
        library.set(drop.clone(), vec![note("b.md", 1)]);
        let before = library.generation();
        library.watch(&egui::Context::default(), vec![keep.clone()]);
        assert!(library.notes(&drop).unwrap_or_default().is_empty());
        assert_eq!(library.notes(&keep).unwrap_or_default().len(), 1);
        assert_eq!(library.generation(), before + 1);
    }

    #[test]
    fn watching_lists_a_folder_in_the_background() {
        let ctx = egui::Context::default();
        let path = std::env::temp_dir().join(format!("nex-library-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a temp folder");
        let dir = Folder::local(path.clone());
        let mut library = Library::new();
        library.watch(&ctx, vec![dir.clone()]);
        assert!(library.listing.running());
        for _ in 0..500 {
            library.poll();
            if !library.listing.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!library.listing.running());
        assert!(library.watched.contains_key(&dir));
        // Just listed: another watch starts nothing.
        library.watch(&ctx, vec![dir.clone()]);
        assert!(!library.listing.running());
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn a_listing_that_began_before_a_put_doesnt_undo_it() {
        let path = std::env::temp_dir().join(format!("nex-library-put-{}", std::process::id()));
        let notes_dir = nex_host::notes::notes_dir(&path);
        let dir = Folder::local(path.clone());
        std::fs::create_dir_all(&notes_dir).unwrap();
        std::fs::write(notes_dir.join("untitled.md"), "# Untitled\n").unwrap();
        let ctx = egui::Context::default();
        let mut library = Library::new();
        library.watch(&ctx, vec![dir.clone()]);
        // A save renames the note while that listing (of the old name) runs.
        library.put(&dir, "untitled.md", note("plan.md", 9));
        for _ in 0..200 {
            if library.listing.thread_ended() && !library.listing.running() {
                break;
            }
            library.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        library.poll();
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["plan.md"]);
        let _ = std::fs::remove_dir_all(&path);
    }

    fn host(name: &str) -> Host {
        Host::ssh(crate::remote::SshTarget { opts: vec![], destination: name.into() })
    }

    fn remote(name: &str, dir: &str) -> Folder {
        Folder::remote(host(name), PathBuf::from(dir))
    }

    fn failed(kind: io::ErrorKind) -> io::Result<Vec<Note>> {
        Err(io::Error::new(kind, "nope"))
    }

    #[test]
    fn the_same_dir_on_two_hosts_and_here_are_three_folders() {
        let mut library = Library::new();
        let (a, b, here) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"), Folder::local(PathBuf::from("/home/user/p")));
        library.take(
            vec![(a.clone(), Ok(vec![note("a.md", 1)])), (b.clone(), Ok(vec![note("b.md", 1), note("c.md", 2)])), (here.clone(), Ok(vec![]))],
            None,
            Instant::now(),
        );
        // `take` only keeps folders being watched.
        assert!(library.notes(&a).is_none_or(<[Note]>::is_empty));
        library.requested = vec![a.clone(), b.clone(), here.clone()];
        library.take(
            vec![(a.clone(), Ok(vec![note("a.md", 1)])), (b.clone(), Ok(vec![note("b.md", 1), note("c.md", 2)])), (here.clone(), Ok(vec![]))],
            None,
            Instant::now(),
        );
        assert_eq!(library.notes(&a).map(<[Note]>::len), Some(1));
        assert_eq!(library.notes(&b).map(<[Note]>::len), Some(2));
        assert_eq!(library.notes(&here).map(<[Note]>::len), Some(0));
    }

    #[test]
    fn a_remote_folder_has_no_notes_until_listed() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.requested = vec![folder.clone()];
        assert!(library.notes(&folder).is_none());
        library.take(vec![(folder.clone(), Ok(vec![]))], None, Instant::now());
        assert_eq!(library.notes(&folder), Some(&[][..]));
    }

    #[test]
    fn a_host_too_old_for_notes_shows_none_and_is_left_alone_for_a_while() {
        let mut library = Library::new();
        let (old, fine) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"));
        library.requested = vec![old.clone(), fine.clone()];
        let t0 = Instant::now();
        library.take(vec![(old.clone(), Ok(vec![note("a.md", 1)])), (fine.clone(), Ok(vec![note("b.md", 1)]))], None, t0);
        let before = library.generation();
        let t1 = t0 + Duration::from_secs(10);
        assert!(library.take(vec![(old.clone(), failed(io::ErrorKind::InvalidInput)), (fine.clone(), Ok(vec![note("b.md", 1)]))], None, t1));
        assert_eq!(library.generation(), before + 1);
        assert!(library.notes(&old).is_none());
        assert_eq!(library.notes(&fine).map(<[Note]>::len), Some(1));
        let dirs = [old.clone(), fine.clone()];
        // The other host is listed on schedule; the old one not for a minute.
        assert_eq!(library.due(&dirs, t1 + Duration::from_secs(10)), vec![fine.clone()]);
        assert_eq!(library.due(&dirs, t1 + Duration::from_secs(59)), vec![fine.clone()]);
        assert_eq!(library.due(&dirs, t1 + Duration::from_secs(60)), vec![old.clone(), fine.clone()]);
        // Updated meanwhile: a listing that works clears the mark.
        library.take(vec![(old.clone(), Ok(vec![]))], None, t1 + Duration::from_secs(61));
        assert_eq!(library.notes(&old), Some(&[][..]));
    }

    #[test]
    fn a_host_never_shown_notes_for_bumps_nothing_when_found_old() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.requested = vec![folder.clone()];
        library.take(vec![(folder.clone(), failed(io::ErrorKind::InvalidInput))], None, Instant::now());
        assert_eq!(library.generation(), 0);
        assert!(library.notes(&folder).is_none());
    }

    #[test]
    fn a_lost_connection_keeps_the_notes_shown() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.requested = vec![folder.clone()];
        library.take(vec![(folder.clone(), Ok(vec![note("a.md", 1)]))], None, Instant::now());
        let before = library.generation();
        assert!(!library.take(vec![(folder.clone(), failed(io::ErrorKind::NotConnected))], None, Instant::now()));
        assert_eq!(library.generation(), before);
        assert_eq!(library.notes(&folder).map(<[Note]>::len), Some(1));
    }

    #[test]
    fn remote_folders_are_listed_again_after_ten_seconds_and_local_after_three() {
        let mut library = Library::new();
        let (far, here) = (remote("example-host", "/home/user/p"), Folder::local(PathBuf::from("/home/user/p")));
        library.requested = vec![far.clone(), here.clone()];
        let t0 = Instant::now();
        library.take(vec![(far.clone(), Ok(vec![])), (here.clone(), Ok(vec![]))], None, t0);
        let dirs = [far.clone(), here.clone()];
        assert!(library.due(&dirs, t0 + Duration::from_secs(2)).is_empty());
        assert_eq!(library.due(&dirs, t0 + Duration::from_secs(3)), vec![here.clone()]);
        assert_eq!(library.due(&dirs, t0 + Duration::from_secs(9)), vec![here.clone()]);
        assert_eq!(library.due(&dirs, t0 + Duration::from_secs(10)), vec![far, here]);
    }

    #[test]
    fn a_put_into_a_remote_folder_shows_at_once() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.put(&folder, "untitled.md", note("plan.md", 9));
        library.requested = vec![folder.clone()];
        assert_eq!(library.notes(&folder).map(<[Note]>::len), Some(1));
    }

    #[test]
    fn dropping_a_host_forgets_that_it_was_old() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.requested = vec![folder.clone()];
        library.take(vec![(folder, failed(io::ErrorKind::InvalidInput))], None, Instant::now());
        assert_eq!(library.old_hosts.len(), 1);
        library.watch(&egui::Context::default(), vec![Folder::local(PathBuf::from("/tmp/nowhere-nex-test"))]);
        assert!(library.old_hosts.is_empty());
    }

    /// A job that ends after `ms` with nothing listed, standing for a host whose ssh hangs.
    fn slow_job(ctx: &egui::Context, ms: u64) -> Job<Listing> {
        let mut job = Job::new();
        assert!(job.start("slow-host", ctx.clone(), move || {
            std::thread::sleep(Duration::from_millis(ms));
            Listing::new()
        }));
        job
    }

    #[test]
    fn local_folders_are_listed_while_a_host_is_still_answering() {
        let ctx = egui::Context::default();
        let path = std::env::temp_dir().join(format!("nex-library-slow-host-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a temp folder");
        let (here, far) = (Folder::local(path.clone()), remote("example-host", "/home/user/p"));
        let mut library = Library::new();
        library.host_listings.insert(host("example-host"), (slow_job(&ctx, 300), Instant::now()));
        library.watch(&ctx, vec![here.clone(), far]);
        assert!(library.listing.running());
        for _ in 0..200 {
            library.poll();
            if library.watched.contains_key(&here) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(library.watched.contains_key(&here));
        assert!(library.host_listings[&host("example-host")].0.running(), "the host job is still going");
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn one_slow_host_doesnt_stop_another_from_being_listed() {
        let ctx = egui::Context::default();
        let (slow, other) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"));
        let mut library = Library::new();
        library.host_listings.insert(host("example-host"), (slow_job(&ctx, 300), Instant::now()));
        library.watch(&ctx, vec![slow.clone(), other.clone()]);
        assert!(library.host_listings[&host("devbox")].0.running());
        // The other host's job is taken (its ssh isn't there: a failed listing counts) while the
        // slow host's is still going.
        for _ in 0..400 {
            library.poll();
            if library.watched.contains_key(&other) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(library.watched.contains_key(&other));
        assert!(library.host_listings[&host("example-host")].0.running(), "the slow host's job is still going");
        assert!(!library.watched.contains_key(&slow));
    }

    #[test]
    fn an_old_host_that_fails_its_recheck_waits_another_minute() {
        let mut library = Library::new();
        let folder = remote("example-host", "/home/user/p");
        library.requested = vec![folder.clone()];
        let dirs = [folder.clone()];
        let t0 = Instant::now();
        library.take(vec![(folder.clone(), failed(io::ErrorKind::InvalidInput))], None, t0);
        assert!(library.due(&dirs, t0 + Duration::from_secs(59)).is_empty());
        // The recheck can't connect: it stays old, and isn't asked again at once.
        library.take(vec![(folder.clone(), failed(io::ErrorKind::NotConnected))], None, t0 + Duration::from_secs(61));
        assert!(library.notes(&folder).is_none());
        assert!(library.due(&dirs, t0 + Duration::from_secs(62)).is_empty());
        assert_eq!(library.due(&dirs, t0 + Duration::from_secs(122)), vec![folder]);
    }
}
