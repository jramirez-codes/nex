//! Listing the watched folders in the background: which are due, the jobs that list them
//! and taking what they found.

use std::io;
use std::time::{Duration, Instant};

use crate::jobs::Job;
use crate::project_notes::Note;
use crate::project_notes::library::Library;
use crate::project_notes::store::{self, Folder, Host};

/// How long after a folder's listing finished it is listed again.
const RELIST_AFTER: Duration = Duration::from_secs(3);

/// How long after a folder on an ssh host was listed it is listed again: each listing is a
/// round trip to the host.
const REMOTE_RELIST_AFTER: Duration = Duration::from_secs(10);

/// How long a host whose nex-host is too old for notes is left alone before it is asked again.
const OLD_HOST_RECHECK: Duration = Duration::from_secs(60);

/// What one listing job brings back: each folder it listed and what it found.
pub(super) type Listing = Vec<(Folder, io::Result<Vec<Note>>)>;

impl Library {
    /// Keep the folders `dirs` listed (the agents' folders): a new one is listed at once,
    /// every one again every few seconds, in the background; a folder no longer in `dirs` is
    /// dropped. Call it every poll.
    pub fn watch(&mut self, ctx: &egui::Context, dirs: Vec<Folder>) {
        self.forget_dropped(&dirs);
        let now = Instant::now();
        let (remote, local): (Vec<Folder>, Vec<Folder>) = self.due(&dirs, now).into_iter().partition(|d| !d.is_local());
        self.start_local_listing(ctx, local, now);
        self.start_host_listings(ctx, remote, now);
    }

    /// Drop what is kept for folders and hosts that are not in `dirs`, and note `dirs` as
    /// the folders asked for.
    fn forget_dropped(&mut self, dirs: &[Folder]) {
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
        dirs.clone_into(&mut self.requested);
        // A host no folder is on any more: its job (if running) is dropped, which doesn't wait.
        self.host_listings.retain(|h, _| dirs.iter().any(|d| d.host() == Some(h)));
    }

    /// Start listing the local folders `local`, unless their job is still running.
    fn start_local_listing(&mut self, ctx: &egui::Context, local: Vec<Folder>, now: Instant) {
        if !local.is_empty() && !self.listing.running() {
            let listed = local.clone();
            if self.listing.start("nex-notes-list", ctx.clone(), move || list_local(listed)) {
                self.listing_since = Some(now);
            } else {
                // Try again in a few seconds rather than every poll.
                local.into_iter().for_each(|d| _ = self.watched.insert(d, now));
            }
        }
    }

    /// Start listing the folders `remote`, one job per host, skipping a host whose job is
    /// still running.
    fn start_host_listings(&mut self, ctx: &egui::Context, remote: Vec<Folder>, now: Instant) {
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
    pub(super) fn due(&self, dirs: &[Folder], now: Instant) -> Vec<Folder> {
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
    pub(super) fn take(&mut self, listed: Listing, since: Option<Instant>, now: Instant) -> bool {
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
