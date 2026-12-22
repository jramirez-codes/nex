//! The Changes pane: a read-only `git diff` viewer that lives in the split tree beside
//! terminals. A list of changed files (staged and not) on the left, the selected file's
//! unified diff on the right. It follows the pane it was opened from: focusing another
//! terminal shows that terminal's repository. Opened from a terminal in an `ssh` session, it
//! shows the repository there (git runs on the host).
//!
//! Start here: the pane's state, what it is and where it looks. The rest:
//!
//! - `git/`: running git here or on an ssh host (`status`, `diff`, `emphasis`, `remote`, and
//!   `backend`, which picks between them)
//! - `loading`: the background reads of the status and the selected file's diff
//! - `selection`: which file is selected, and the keys
//! - `syntax`: syntax colors
//! - `view/`: drawing and the mouse
//! - `tests`: a real repository, syntax colors
//!
//! The status is re-read every couple of seconds in the background; the read remembers the repository's root and
//! the line counts of untracked files, and when `git status` and the listed files' sizes and times are as they
//! were it sends nothing, so an unchanged repository costs one `git status` and wakes no one. The diff on screen
//! is compared by a hash computed on the loading thread.

pub mod git;
mod loading;
mod selection;
pub mod syntax;
#[cfg(test)]
mod tests;
pub(crate) mod view;

pub use view::PaintArgs;

use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::jobs::Job;
use crate::pane::PaneId;
use crate::remote::exec::Transport;
use crate::remote::machine::{Location, LoginLatch};
use crate::ui::motion::scroll::ScrollView;

use crate::git_diff::git::backend::GitBackend;
use crate::git_diff::git::diff::FileDiff;
use crate::git_diff::git::status::{FileChange, Status, StatusCache};
use loading::DiffResult;
#[cfg(test)]
use loading::take_colors;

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
    /// [`git::diff::content_hash`] of the diff on screen.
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

    pub fn loading(&self) -> bool {
        self.status_job.running() || self.diff_job.running()
    }

    /// The snapshot, if the folder is a repository.
    fn snapshot(&self) -> Option<&git::status::Snapshot> {
        match self.status.as_deref() {
            Some(Status::Ready(s)) => Some(s),
            _ => None,
        }
    }

    /// The selected file, for the clipboard (its repository-relative path).
    pub fn copy_text(&self) -> Option<String> {
        self.selected.as_ref().map(|s| s.path.clone())
    }

    /// Whether Escape would close something here: on a narrow screen, the diff shown in
    /// place of the file list (Escape goes back to the list). The phone's Back does the same.
    pub fn escape_closes(&self) -> bool {
        self.view.narrow && self.show_detail
    }
}

/// `sel`'s entry in the snapshot.
fn find<'a>(snap: &'a git::status::Snapshot, sel: &Sel) -> Option<&'a FileChange> {
    let list = if sel.staged { &snap.staged } else { &snap.unstaged };
    list.iter().find(|f| f.path == sel.path)
}
