//! The Changes pane's background reads: the status when it's due, then the selected file's
//! diff (first what's in view colored, the rest a chunk at a time), and picking up what
//! they send.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::git_diff::git::diff::{FileDiff, content_hash};
use crate::git_diff::git::status::{Status, StatusLoad};
use crate::git_diff::{GitDiff, Request, Sel, find, syntax};
use crate::jobs::Sender;

/// What a diff job sends, tagged with its file.
pub(super) type DiffResult = (Sel, DiffMsg);

/// A diff job's messages: the diff first, then its syntax colors a chunk at a time.
#[derive(Debug)]
pub(super) enum DiffMsg {
    /// The diff, and its [`content_hash`] (taken before any colors, off the UI thread).
    Diff(Result<FileDiff, String>, u64),
    /// Colors for lines `start..` of hunk `hunk`; `done` when that was the hunk's last line.
    Colors { hunk: usize, start: usize, lines: Vec<syntax::Tokens>, done: bool },
}

/// Lines colored between two messages (a few tens of milliseconds of work).
const COLOR_CHUNK: usize = 200;
/// How long a job may color the hunks in view before sending the diff: most diffs are done
/// by then and arrive colored in one piece; bigger ones show plain and fill in.
const FIRST_PAINT_BUDGET: Duration = Duration::from_millis(40);

impl GitDiff {
    /// Re-read the status if it's due (called every poll while the pane is on screen).
    pub fn refresh_if_stale(&mut self) {
        // Not while a diff is still being colored: a re-read would start it over.
        // First take what finished: a read that found nothing new ends without sending.
        self.poll();
        let interval = self.backend.machine().refresh_interval();
        // From when the last read ended, so a slow `git status` doesn't run back to back.
        let since = self.status_ended.lock().ok().and_then(|t| *t).or(self.last_status);
        if !self.status_job.running() && !self.diff_job.running() && since.is_none_or(|t| t.elapsed() >= interval) {
            // A diff that failed (git timed out, the index was locked) is tried again: a full read
            // reloads it even when the repository looks the same.
            let failed = self.diff.as_ref().is_some_and(|(_, d)| d.is_err());
            self.start_status(if failed { None } else { self.status_fp });
        }
    }

    /// Re-read the status now (and then the selected file's diff).
    pub fn refresh(&mut self) {
        self.start_status(None);
    }

    /// Read the status in the background; when it still has the fingerprint `known` nothing is sent, so the UI
    /// isn't even woken.
    fn start_status(&mut self, known: Option<u64>) {
        self.last_status = Some(Instant::now());
        let dir = self.dir.clone();
        let backend = self.backend.clone();
        let cache = Arc::clone(&self.status_cache);
        // A read that finds nothing new sends nothing, so it notes its end here instead.
        let ended = Arc::clone(&self.status_ended);
        self.status_job.stream("nex-git-status", self.ctx.clone(), move |tx: &Sender<(Status, Option<u64>)>| {
            let load = backend.load_status_cached(&dir, &cache, known);
            if let Ok(mut t) = ended.lock() {
                *t = Some(Instant::now());
            }
            if let StatusLoad::Changed { status, fingerprint } = load {
                tx.send((status, fingerprint));
            }
        });
    }

    /// Load the selected file's diff in the background.
    pub(super) fn load_diff(&mut self) {
        let (Some(sel), Some(Status::Ready(snap))) = (self.selected.clone(), self.status.as_deref()) else {
            self.diff = None;
            return;
        };
        let Some(file) = find(snap, &sel).cloned() else { return };
        let root = snap.root.clone();
        let backend = self.backend.clone();
        // The diff on screen, when it's this file's: its colors are reused where it's unchanged.
        let prev = self.diff.as_ref().filter(|(s, _)| *s == sel).map(|(_, d)| Arc::clone(d));
        if prev.is_none() {
            // A new file opens at the top.
            self.color_focus.store(0, Ordering::Relaxed);
        }
        let focus = Arc::clone(&self.color_focus);
        self.diff_job.stream("nex-git-diff", self.ctx.clone(), move |tx: &Sender<DiffResult>| {
            // Stops early once nobody listens (another file was picked, or a re-read began).
            let send = |msg: DiffMsg| tx.send((sel.clone(), msg));
            let result = backend.load_diff(&root, &file);
            let hash = content_hash(&result);
            let mut d = match result {
                Ok(d) if !d.binary => d,
                other => {
                    send(DiffMsg::Diff(other, hash));
                    return;
                }
            };
            if let Some(Ok(p)) = prev.as_deref() {
                syntax::reuse(&mut d, p);
            }
            // Let go of it: holding it would make the pane copy the whole diff to color it.
            drop(prev);
            let Some(mut colorer) = syntax::Colorer::new(&d, &file.path) else {
                send(DiffMsg::Diff(Ok(d), hash));
                return;
            };
            let focus = || focus.load(Ordering::Relaxed);
            // What's in view first, briefly, so most diffs arrive colored in one piece.
            let started = Instant::now();
            while started.elapsed() < FIRST_PAINT_BUDGET
                && let Some(h) = syntax::next(&d, focus())
            {
                colorer.step(&mut d, h, COLOR_CHUNK);
            }
            if syntax::next(&d, 0).is_none() {
                send(DiffMsg::Diff(Ok(d), hash));
                return;
            }
            if !send(DiffMsg::Diff(Ok(d.clone()), hash)) {
                return;
            }
            // Then the rest a chunk at a time, always from wherever the view is now.
            while let Some(h) = syntax::next(&d, focus()) {
                let range = colorer.step(&mut d, h, COLOR_CHUNK);
                let hunk = &d.hunks[h];
                let lines = hunk.lines[range.clone()].iter().map(|l| l.syntax.clone()).collect();
                if !send(DiffMsg::Colors { hunk: h, start: range.start, lines, done: hunk.colored }) {
                    return;
                }
            }
        });
    }

    /// Pick up finished background work.
    pub(super) fn poll(&mut self) {
        if let Some((status, fp)) = self.status_job.poll() {
            self.status_fp = fp;
            self.set_status(status);
        }
        // A diff job sends the diff, then colors for the rest of it; it's done when it hangs up.
        while let Some((sel, msg)) = self.diff_job.poll() {
            if Some(&sel) != self.selected.as_ref() {
                continue;
            }
            let (diff, hash) = match msg {
                DiffMsg::Diff(diff, hash) => (diff, hash),
                DiffMsg::Colors { hunk, start, lines, done } => {
                    // Usually not shared, so this colors the diff on screen in place.
                    if let Some((s, arc)) = &mut self.diff
                        && *s == sel
                        && let Ok(d) = Arc::make_mut(arc)
                        && let Some(h) = d.hunks.get_mut(hunk)
                    {
                        for (line, tokens) in h.lines.iter_mut().skip(start).zip(lines) {
                            line.syntax = tokens;
                        }
                        h.colored |= done;
                    }
                    continue;
                }
            };
            let same_file = self.diff.as_ref().is_some_and(|(s, _)| *s == sel);
            if !same_file {
                self.diff_scroll.set(0.0);
                self.diff_scroll_x = 0.0;
                self.view.fade_in(&self.ctx);
            }
            let unchanged = self.diff.as_ref().is_some_and(|(s, _)| *s == sel) && self.diff_hash == hash;
            if unchanged {
                // The same diff, but this one may be colored where the one shown isn't yet.
                if let (Some((_, arc)), Ok(new)) = (&mut self.diff, diff)
                    && let Ok(shown) = Arc::make_mut(arc)
                {
                    take_colors(shown, new);
                }
            } else {
                self.diff_hash = hash;
                self.diff = Some((sel, Arc::new(diff)));
                self.diff_gen += 1;
            }
        }
    }

    pub(super) fn set_status(&mut self, status: Status) {
        if status == Status::NeedsLogin {
            if let Some(host) = self.login.refused(self.backend.machine()) {
                self.requests.push(Request::NeedsLogin(host));
            }
        } else {
            self.login.succeeded();
        }
        let new_repo = match (self.status.as_deref(), &status) {
            (Some(Status::Ready(a)), Status::Ready(b)) => a.root != b.root,
            _ => true,
        };
        self.status = Some(Arc::new(status));
        if new_repo {
            self.selected = None;
            self.diff = None;
            self.list_scroll.set(0.0);
            self.show_detail = false;
        }
        let files = self.visible_files();
        if !self.selected.as_ref().is_some_and(|s| files.contains(s)) {
            self.selected = files.first().cloned();
            self.reveal = true;
        }
        // The file may have changed too: its diff is re-read with every status.
        self.load_diff();
    }
}

/// Give `shown` the colors `new` (the same diff, by its hash) has that it lacks: a re-read diff arrives
/// colored where it was in view, and dropping it whole would leave those hunks plain.
pub(super) fn take_colors(shown: &mut FileDiff, new: FileDiff) {
    for (sh, nh) in shown.hunks.iter_mut().zip(new.hunks) {
        if sh.colored {
            continue;
        }
        for (sl, nl) in sh.lines.iter_mut().zip(nh.lines) {
            if sl.syntax.is_empty() && !nl.syntax.is_empty() {
                sl.syntax = nl.syntax;
            }
        }
        sh.colored = nh.colored;
    }
}
