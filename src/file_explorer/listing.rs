//! Reading the folder shown: on another thread, when to read it again (a watch, a timer, a
//! finished file operation), and what happens once a listing is in.

use std::time::{Duration, Instant};

use crate::file_explorer::fs::transfer::generation;
use crate::file_explorer::{After, Entry, FileExplorer, LOADING_DELAY, Request, WATCHED_REFRESH};

impl FileExplorer {
    /// The folder is still being read. On this machine only while a folder just opened has
    /// no listing yet: a re-read keeps showing what it has.
    pub fn loading(&self) -> bool {
        self.listing.running() && (self.backend.machine().is_remote() || self.awaiting.is_some())
    }

    /// As if the interval had passed since the last read and nothing had changed since (app tests).
    #[cfg(all(test, target_os = "linux"))]
    pub fn age_last_read(&mut self) {
        self.last_refresh = Instant::now() - self.backend.machine().refresh_interval();
        self.seen_generation = generation(&self.dir);
    }

    /// How long until "Loading…" is due, while a folder on this machine is being read and
    /// hasn't been for [`LOADING_DELAY`] yet (`None` once it is, or when nothing is loading).
    pub(in crate::file_explorer) fn loading_text_in(&self) -> Option<Duration> {
        if self.backend.machine().is_remote() || !self.loading() {
            return None;
        }
        LOADING_DELAY.checked_sub(self.awaiting?.elapsed())
    }

    /// Re-read the directory, keeping the same entry selected if it still exists. The read
    /// is on another thread; a folder on this machine is waited for up to `sync_budget`
    /// (someone opened it and is waiting), so a small one is listed when this returns, and a
    /// big one comes in later (see [`poll_listing`](Self::poll_listing)). One on an ssh host
    /// is never waited for.
    pub fn refresh(&mut self) {
        self.last_refresh = Instant::now();
        let local = !self.backend.machine().is_remote();
        if local {
            self.watch_dir();
        }
        self.start_listing();
        if !local {
            return;
        }
        let start = Instant::now();
        while start.elapsed() < self.sync_budget {
            self.poll_listing();
            if !self.listing.running() {
                break;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Re-read the directory without holding up the UI thread, on this machine too: the
    /// listing shown, its selection and scroll position stay until the new one is in. A read
    /// already on its way is let finish rather than started over: files changing all the time
    /// elsewhere would otherwise keep a big folder from ever being listed. What changed while
    /// it ran is read once it lands (its generation was taken when it started). Unless what
    /// waits to be selected (`after`) was set after that read began (an item made or renamed on
    /// an ssh host): the read may not show it, so it is started over once. An `after` set before
    /// the read (Up, Back, opening a folder) waits for it like everything else.
    pub(in crate::file_explorer) fn refresh_in_background(&mut self) {
        if self.listing.running() && !(self.after.is_some() && self.after_outdates_read) {
            return;
        }
        self.last_refresh = Instant::now();
        if !self.backend.machine().is_remote() {
            self.watch_dir();
        }
        self.start_listing();
    }

    /// Watch the folder shown. Asked again at every read: the same folder keeps its watch (the
    /// new one is made before the old one is let go, and they share it), and one deleted and
    /// made again under the same path gets a live watch instead of its dead one.
    fn watch_dir(&mut self) {
        self.watch = crate::platform::DirWatch::new(&self.dir).map(|w| (self.dir.clone(), w));
    }

    /// Read the folder on another thread; [`poll_listing`](Self::poll_listing) takes the
    /// answer. A listing already on its way is forgotten.
    fn start_listing(&mut self) {
        self.after_outdates_read = false;
        #[cfg(test)]
        {
            self.reads_started += 1;
        }
        self.seen_generation = generation(&self.dir);
        let (dir, show_hidden) = (self.dir.clone(), self.show_hidden);
        let backend = self.backend.clone();
        self.listing.start("nex-listing", self.repaint.clone(), move || backend.list(&dir, show_hidden));
    }

    /// Show a listing read in the background once it's there.
    pub(in crate::file_explorer) fn poll_listing(&mut self) {
        let Some(listing) = self.listing.poll() else { return };
        self.awaiting = None;
        let after = self.after.take();
        let entries = match listing {
            Ok(l) => {
                if l.home.is_some() {
                    self.host.home = l.home;
                }
                self.host.login.succeeded();
                // What was asked for may have been `~/…`: the host says where that is.
                self.dir = l.dir;
                let hidden = self.show_hidden;
                Ok(l.entries.into_iter().filter(|e| hidden || !e.name.starts_with('.')).collect())
            }
            Err(e) => {
                if e.needs_login()
                    && let Some(host) = self.host.login.refused(self.backend.machine())
                {
                    self.requests.push(Request::NeedsLogin(host));
                }
                Err(e.to_string())
            }
        };
        self.set_entries(entries);
        if let Some(after) = after {
            match after {
                After::Towards(from) => self.select_towards(&from),
                After::Select(path) => self.select_path(&path),
                After::Rename(path) => self.select_and_name(&path),
            }
            // What was opened or picked comes into view: a paint while the folder was still
            // empty had nothing to scroll to.
            self.reveal = true;
        }
    }

    /// What to do once the listing on its way (or the next one) arrives.
    pub(in crate::file_explorer) fn after_listing(&mut self, after: After) {
        self.after = Some(after);
        self.after_outdates_read = self.listing.running();
    }

    /// Show `entries` (or why the folder couldn't be read), keeping the same entry selected
    /// if it's still there.
    fn set_entries(&mut self, entries: Result<Vec<Entry>, String>) {
        let keep = self.entries.get(self.selected).map(|e| e.name.clone());
        match entries {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(e) => {
                self.entries.clear();
                self.error = Some(e);
            }
        }
        match keep.and_then(|name| self.entries.iter().position(|e| e.name == name)) {
            Some(i) => self.selected = i,
            None => self.selected = self.selected.min(self.entries.len().saturating_sub(1)),
        }
        let entries = &self.entries;
        self.marked.retain(|p| entries.iter().any(|e| &e.path == p));
    }

    /// The folder shown is watched, so it says itself when it changes.
    pub fn watched(&self) -> bool {
        !self.backend.machine().is_remote() && self.watch.as_ref().is_some_and(|(d, _)| *d == self.dir)
    }

    /// The folder is due for a re-read because time passed, whatever else changed. A live
    /// watch says when the folder changes (through `files_changed`), so a watched folder is
    /// re-read on the timer only every [`WATCHED_REFRESH`], for what the watch misses; folders
    /// that can't be watched (ssh hosts, other OSes, out of inotify watches) every
    /// `refresh_interval`.
    pub fn due_by_timer(&self) -> bool {
        let interval = if self.watched() { WATCHED_REFRESH } else { self.backend.machine().refresh_interval() };
        // A slow host or disk: one read at a time, unless files changed meanwhile.
        self.last_refresh.elapsed() >= interval && !self.listing.running()
    }

    /// Refresh, in the background, if the listing hasn't been read for a while or a file
    /// operation finished. Also takes a listing that has arrived.
    pub fn refresh_if_stale(&mut self) {
        self.poll_listing();
        if generation(&self.dir) != self.seen_generation || self.due_by_timer() {
            self.refresh_in_background();
        }
    }
}
