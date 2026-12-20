//! The Changes pane: a read-only `git diff` viewer that lives in the split tree beside
//! terminals. A list of changed files (staged and not) on the left, the selected file's
//! unified diff on the right. It follows the pane it was opened from: focusing another
//! terminal shows that terminal's repository. Opened from a terminal in an `ssh` session, it
//! shows the repository there (git runs on the host).
//!
//! `git/` (running git here or on an ssh host: `status`, `diff`, `emphasis`, `remote`, and
//! `backend`, which picks between them),
//! `syntax` (syntax colors), `view/` (drawing and the mouse), `tests` (a real repository,
//! syntax colors), and here: the state, background loading and keys.
//!
//! The status is re-read every couple of seconds in the background; the read remembers the repository's root and
//! the line counts of untracked files, and when `git status` and the listed files' sizes and times are as they
//! were it sends nothing, so an unchanged repository costs one `git status` and wakes no one. The diff on screen
//! is compared by a hash computed on the loading thread.

pub mod git;
pub mod syntax;
#[cfg(test)]
mod tests;
mod view;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};

use crate::jobs::{Job, Sender};
use crate::pane::PaneId;
use crate::remote::exec::Transport;
use crate::remote::machine::{Location, LoginLatch};
use crate::ui::nav::NavKey;
use crate::ui::scroll::ScrollView;

use crate::git_diff::git::backend::GitBackend;
use crate::git_diff::git::diff::{FileDiff, content_hash};
use crate::git_diff::git::status::{FileChange, Status, StatusCache, StatusLoad};

/// What a diff job sends, tagged with its file.
type DiffResult = (Sel, DiffMsg);

/// A diff job's messages: the diff first, then its syntax colors a chunk at a time.
#[derive(Debug)]
enum DiffMsg {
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

/// What the pane asks the app for (it can't open panes itself).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Show this file in a Files pane split off this one (on the pane's host, if it's on one).
    Reveal(PathBuf),
    /// The ssh host wants a password nex's own connections can't type (its name).
    NeedsLogin(String),
}

/// Which changes the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Unstaged,
    Staged,
}

/// Which column the keyboard drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    List,
    Diff,
}

/// A file in the list: its path, and whether it's the staged or the work-tree side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sel {
    pub path: String,
    pub staged: bool,
}

impl Sel {
    fn of(f: &FileChange) -> Sel {
        Sel { path: f.path.clone(), staged: f.staged }
    }
}

pub struct GitDiff {
    /// The folder whose repository is shown (the followed pane's working directory).
    pub dir: PathBuf,
    /// The pane this was opened from; closing returns focus there.
    pub origin: Option<PaneId>,
    /// The machine `dir` is on, and where git runs.
    backend: GitBackend,
    /// Tells the app once that the host refused a login.
    login: LoginLatch,
    ctx: egui::Context,
    status: Option<Arc<Status>>,
    status_job: Job<(Status, Option<u64>)>,
    /// When the last status read started.
    last_status: Option<Instant>,
    /// When the last status read ended (written by the read's thread): the interval runs from there.
    status_ended: Arc<Mutex<Option<Instant>>>,
    /// What the status loads keep between reads of this folder.
    status_cache: Arc<Mutex<StatusCache>>,
    /// The fingerprint of the status shown: a timed re-read that finds the same sends nothing.
    status_fp: Option<u64>,
    /// [`content_hash`] of the diff on screen.
    diff_hash: u64,
    selected: Option<Sel>,
    /// The diff on screen and the file it belongs to.
    diff: Option<(Sel, Arc<Result<FileDiff, String>>)>,
    /// Bumped each time a new diff is stored, not when its colors come in; what the Changes
    /// pane's line cache is keyed on.
    diff_gen: u64,
    diff_job: Job<DiffResult>,
    /// The topmost hunk on screen, written by the view each frame: the diff job colors from
    /// there down first.
    color_focus: Arc<AtomicUsize>,
    pub filter: Filter,
    /// Collapsed list sections: staged, unstaged.
    collapsed: [bool; 2],
    focus: Column,
    list_scroll: ScrollView,
    diff_scroll: ScrollView,
    diff_scroll_x: f32,
    /// Scroll the selected row into view on the next frame.
    reveal: bool,
    /// Narrow panes show one column at a time: the diff instead of the list.
    show_detail: bool,
    /// View state kept between frames (animations, last layout).
    view: view::ViewState,
    pub requests: Vec<Request>,
}

impl GitDiff {
    pub fn new(ctx: &egui::Context, dir: PathBuf) -> GitDiff {
        Self::new_at(ctx, Location::local(dir))
    }

    /// A Changes pane for the repository holding `at`'s folder, on its machine.
    pub fn new_at(ctx: &egui::Context, at: Location) -> GitDiff {
        let mut d = GitDiff {
            dir: at.dir,
            origin: None,
            backend: GitBackend::new(at.machine),
            login: LoginLatch::default(),
            ctx: ctx.clone(),
            status: None,
            status_job: Job::new(),
            last_status: None,
            status_ended: Arc::default(),
            status_cache: Arc::default(),
            status_fp: None,
            diff_hash: 0,
            selected: None,
            diff: None,
            diff_gen: 0,
            diff_job: Job::new(),
            color_focus: Arc::new(AtomicUsize::new(0)),
            filter: Filter::All,
            collapsed: [false; 2],
            focus: Column::List,
            list_scroll: ScrollView::default(),
            diff_scroll: ScrollView::default(),
            diff_scroll_x: 0.0,
            reveal: false,
            show_detail: false,
            view: view::ViewState::new(),
            requests: Vec::new(),
        };
        d.refresh();
        d
    }

    /// The pane's title: the repository's folder name.
    pub fn title(&self) -> String {
        let root = match self.status.as_deref() {
            Some(Status::Ready(s)) => s.root.as_path(),
            _ => self.dir.as_path(),
        };
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string());
        match self.transport() {
            Some(t) => format!("{name} · Changes on {}", t.label()),
            None => format!("{name} · Changes"),
        }
    }

    /// Where this pane is: its folder, on its machine.
    pub fn location(&self) -> Location {
        Location { machine: self.backend.machine().clone(), dir: self.dir.clone() }
    }

    /// The ssh host `dir` is on (`None`: this machine).
    pub fn transport(&self) -> Option<&Arc<Transport>> {
        self.backend.machine().transport()
    }

    /// Show the repository holding `dir` instead (the followed pane moved, or another pane
    /// was focused). The current view stays up until the new status arrives.
    pub fn follow(&mut self, at: Location) {
        let Location { machine, dir } = at;
        let backend = GitBackend::new(machine);
        if dir != self.dir || backend != self.backend {
            self.dir = dir;
            self.backend = backend;
            self.status_cache = Arc::default();
            self.status_ended = Arc::default();
            self.status_fp = None;
            self.refresh();
        }
    }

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

    pub fn loading(&self) -> bool {
        self.status_job.running() || self.diff_job.running()
    }

    /// Load the selected file's diff in the background.
    fn load_diff(&mut self) {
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
    fn poll(&mut self) {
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

    fn set_status(&mut self, status: Status) {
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

    /// The snapshot, if the folder is a repository.
    fn snapshot(&self) -> Option<&git::status::Snapshot> {
        match self.status.as_deref() {
            Some(Status::Ready(s)) => Some(s),
            _ => None,
        }
    }

    /// Sections the filter shows, in order: `(staged, files)`.
    fn sections(&self) -> Vec<(bool, &[FileChange])> {
        let Some(s) = self.snapshot() else { return Vec::new() };
        let mut out = Vec::new();
        if self.filter != Filter::Unstaged && !s.staged.is_empty() {
            out.push((true, s.staged.as_slice()));
        }
        if self.filter != Filter::Staged && !s.unstaged.is_empty() {
            out.push((false, s.unstaged.as_slice()));
        }
        out
    }

    /// The files the keyboard can step through: those in open sections, in list order.
    fn visible_files(&self) -> Vec<Sel> {
        self.sections()
            .into_iter()
            .filter(|(staged, _)| !self.collapsed[if *staged { 0 } else { 1 }])
            .flat_map(|(_, files)| files.iter().map(Sel::of))
            .collect()
    }

    fn select(&mut self, sel: Sel) {
        if self.selected.as_ref() != Some(&sel) {
            self.selected = Some(sel);
            self.reveal = true;
            self.load_diff();
        }
    }

    fn step_selection(&mut self, delta: isize) {
        let files = self.visible_files();
        if files.is_empty() {
            return;
        }
        let at = self.selected.as_ref().and_then(|s| files.iter().position(|f| f == s));
        let next = match at {
            Some(i) => (i as isize + delta).clamp(0, files.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(files[next].clone());
    }

    fn set_filter(&mut self, filter: Filter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.list_scroll.set(0.0);
        let files = self.visible_files();
        if !self.selected.as_ref().is_some_and(|s| files.contains(s)) {
            self.selected = None;
            self.diff = None;
            if let Some(first) = files.first().cloned() {
                self.select(first);
            }
        }
    }

    fn toggle_section(&mut self, staged: bool) {
        let i = if staged { 0 } else { 1 };
        self.collapsed[i] = !self.collapsed[i];
    }

    /// The selected file's full path.
    fn selected_path(&self) -> Option<PathBuf> {
        let (snap, sel) = (self.snapshot()?, self.selected.as_ref()?);
        Some(snap.root.join(Path::new(&sel.path)))
    }

    /// The selected file, for the clipboard (its repository-relative path).
    pub fn copy_text(&self) -> Option<String> {
        self.selected.as_ref().map(|s| s.path.clone())
    }

    fn reveal_selected(&mut self) {
        // A file on a host can't be checked from here; the explorer says if it's gone.
        if let Some(path) = self.selected_path().filter(|p| self.backend.machine().is_remote() || p.exists()) {
            self.requests.push(Request::Reveal(path));
        }
    }

    /// Scroll the diff to the next (or previous) hunk.
    fn jump_hunk(&mut self, forward: bool) {
        let at = self.diff_scroll.target;
        let tops = &self.view.hunk_tops;
        let next = if forward { tops.iter().copied().find(|&t| t > at + 1.0) } else { tops.iter().rev().copied().find(|&t| t < at - 1.0) };
        if let Some(t) = next.or(if forward { None } else { Some(0.0) }) {
            self.diff_scroll.ease_to(t);
            self.focus = Column::Diff;
        }
    }

    /// Whether Escape would close something here: on a narrow screen, the diff shown in
    /// place of the file list (Escape goes back to the list). The phone's Back does the same.
    pub fn escape_closes(&self) -> bool {
        self.view.narrow && self.show_detail
    }

    /// A key for this pane; returns whether it was used.
    pub fn key(&mut self, key: Key, mods: Modifiers) -> bool {
        if mods.ctrl || mods.alt || mods.mac_cmd || mods.command {
            return false;
        }
        let line = self.view.line_height.max(1.0);
        let page = (self.view.diff_view_height - line * 2.0).max(line);
        let narrow = self.view.narrow;
        if let Some(nav) = NavKey::from(key, mods) {
            match nav {
                NavKey::Down if self.focus == Column::List => self.step_selection(1),
                NavKey::Up if self.focus == Column::List => self.step_selection(-1),
                NavKey::Down => self.diff_scroll.ease_to(self.diff_scroll.target + line * 3.0),
                NavKey::Up => self.diff_scroll.ease_to(self.diff_scroll.target - line * 3.0),
                NavKey::PageDown => self.diff_scroll.ease_to(self.diff_scroll.target + page),
                NavKey::PageUp => self.diff_scroll.ease_to(self.diff_scroll.target - page),
                NavKey::Home => self.diff_scroll.ease_to(0.0),
                NavKey::End => self.diff_scroll.ease_to(f32::MAX),
                NavKey::Right => {
                    if self.focus == Column::Diff {
                        self.diff_scroll_x += 40.0;
                    }
                    self.focus = Column::Diff;
                    self.show_detail = true;
                }
                NavKey::Left => {
                    if self.focus == Column::Diff && self.diff_scroll_x > 0.0 {
                        self.diff_scroll_x = (self.diff_scroll_x - 40.0).max(0.0);
                    } else {
                        self.focus = Column::List;
                        self.show_detail = false;
                    }
                }
                NavKey::Activate if narrow && !self.show_detail => {
                    self.show_detail = true;
                    self.focus = Column::Diff;
                }
                NavKey::Activate => self.reveal_selected(),
                NavKey::Back if narrow && self.show_detail => {
                    self.show_detail = false;
                    self.focus = Column::List;
                }
                NavKey::Back => return false,
            }
            return true;
        }
        match key {
            Key::Space => self.diff_scroll.ease_to(self.diff_scroll.target + page),
            Key::G if mods.shift => self.diff_scroll.ease_to(f32::MAX),
            Key::G => self.diff_scroll.ease_to(0.0),
            Key::N if mods.shift => self.jump_hunk(false),
            Key::N => self.jump_hunk(true),
            Key::P => self.jump_hunk(false),
            Key::R => self.refresh(),
            Key::Num1 => self.set_filter(Filter::All),
            Key::Num2 => self.set_filter(Filter::Unstaged),
            Key::Num3 => self.set_filter(Filter::Staged),
            Key::Tab => {
                self.focus = if self.focus == Column::List { Column::Diff } else { Column::List };
                if narrow {
                    self.show_detail = self.focus == Column::Diff;
                }
            }
            Key::O => self.reveal_selected(),
            _ => return false,
        }
        true
    }
}

/// Give `shown` the colors `new` (the same diff, by its hash) has that it lacks: a re-read diff arrives
/// colored where it was in view, and dropping it whole would leave those hunks plain.
fn take_colors(shown: &mut FileDiff, new: FileDiff) {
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

/// `sel`'s entry in the snapshot.
fn find<'a>(snap: &'a git::status::Snapshot, sel: &Sel) -> Option<&'a FileChange> {
    let list = if sel.staged { &snap.staged } else { &snap.unstaged };
    list.iter().find(|f| f.path == sel.path)
}
