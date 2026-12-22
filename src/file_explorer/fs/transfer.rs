//! The file clipboard (copy / cut / paste between explorer panes) and copy / move / delete
//! jobs running on background threads, with the progress they report.
//!
//! What changed on disk is told per folder: a job (or a rename, or a new item) says what it
//! changed ([`Touched`]): the folders whose contents changed ([`files_changed_in`]), and the
//! items that moved or went away, which changes them and everything inside them
//! ([`items_changed`]). An explorer re-reads when the [`generation`] of its folder differs from
//! the one it saw at its last read. [`files_changed`] bumps every folder at once, for changes
//! nobody can place.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::Pos2;

use crate::file_explorer::fs::ops::{count, human_size};
use crate::file_explorer::{After, FileExplorer, StatusLine};
use crate::remote::machine::MachineKey;
use crate::uri::parse_paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Copy,
    Move,
}

/// Files picked up by Copy or Cut, waiting to be pasted. Shared by every explorer pane.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// The machine they're on (see `FileExplorer::origin`).
    pub origin: MachineKey,
}

/// Shared, so reading it (every frame of every explorer pane) copies no paths.
type Clipboard = Mutex<Option<Arc<Clip>>>;

#[cfg(not(test))]
fn with_clipboard<R>(f: impl FnOnce(&Clipboard) -> R) -> R {
    static CLIPBOARD: Clipboard = Mutex::new(None);
    f(&CLIPBOARD)
}

/// Each test (a thread) has its own, so those running beside it can't change it.
#[cfg(test)]
fn with_clipboard<R>(f: impl FnOnce(&Clipboard) -> R) -> R {
    thread_local!(static CLIPBOARD: Clipboard = const { Mutex::new(None) });
    CLIPBOARD.with(f)
}

/// What's on the file clipboard. Cheap: a shared handle, not a copy of its paths.
pub fn clipboard() -> Option<Arc<Clip>> {
    with_clipboard(|c| c.lock().map(|c| c.clone()).unwrap_or(None))
}

/// A copy of the clipboard to change and put back with [`set_clipboard`].
pub(in crate::file_explorer) fn clipboard_owned() -> Option<Clip> {
    clipboard().map(Arc::unwrap_or_clone)
}

pub(in crate::file_explorer) fn set_clipboard(clip: Option<Clip>) {
    with_clipboard(|c| {
        if let Ok(mut c) = c.lock() {
            *c = clip.map(Arc::new);
        }
    });
}

/// Bumped by [`files_changed`]: something changed and nobody said where, so every explorer re-reads.
static ALL_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Bumped per folder by the file operations that change its contents, so only the explorers
/// showing it re-read. Keyed by path alone: the same path on two machines costs at most one
/// extra re-read.
static FOLDER_GENERATIONS: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// Bumped per item that moved away or was deleted: the explorers showing it, or any folder
/// inside it, re-read (and find it gone).
static SUBTREE_GENERATIONS: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

fn bump(map: &Mutex<BTreeMap<PathBuf, u64>>, paths: &[PathBuf]) {
    if let Ok(mut generations) = map.lock() {
        for path in paths {
            *generations.entry(path.clone()).or_insert(0) += 1;
        }
    }
}

/// Files changed and nobody said where (another window moved them away, a folder's watch
/// fired): every explorer re-reads its listing on its next frame.
pub fn files_changed() {
    ALL_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// The folders in `dirs` changed (a copy landed, an item was renamed or deleted there): the
/// explorers showing them re-read on their next frame.
pub fn files_changed_in(dirs: &[PathBuf]) {
    bump(&FOLDER_GENERATIONS, dirs);
}

/// The items at `paths` moved away or were deleted: the explorers showing one of them, or a
/// folder inside one, re-read on their next frame.
pub fn items_changed(paths: &[PathBuf]) {
    bump(&SUBTREE_GENERATIONS, paths);
}

/// What changes whenever `dir` may have: compared with the value seen at its last read. Every
/// counter only grows, so the sum changes whenever one of them does.
pub(in crate::file_explorer) fn generation(dir: &Path) -> u64 {
    let own = FOLDER_GENERATIONS.lock().ok().and_then(|g| g.get(dir).copied()).unwrap_or(0);
    let above = SUBTREE_GENERATIONS.lock().map(|g| if g.is_empty() { 0 } else { dir.ancestors().filter_map(|a| g.get(a)).sum() }).unwrap_or(0);
    ALL_GENERATION.load(Ordering::Relaxed) + own + above
}

/// What a file operation changes, told to the explorers once it is done.
#[derive(Debug, Default)]
pub(in crate::file_explorer) struct Touched {
    /// Folders whose contents changed.
    folders: Vec<PathBuf>,
    /// Items that moved away or went away, with everything inside them.
    items: Vec<PathBuf>,
}

impl Touched {
    /// Something landed in, or was made in, `dir`.
    pub(in crate::file_explorer) fn folder(dir: PathBuf) -> Touched {
        Touched { folders: vec![dir], items: Vec::new() }
    }

    /// `paths` moved away or were deleted: their folders changed, and so did they.
    pub(in crate::file_explorer) fn gone(paths: &[PathBuf]) -> Touched {
        let mut folders: Vec<PathBuf> = Vec::new();
        for parent in paths.iter().filter_map(|p| p.parent()) {
            if !folders.iter().any(|f| f == parent) {
                folders.push(parent.to_path_buf());
            }
        }
        Touched { folders, items: paths.to_vec() }
    }

    /// Both at once.
    pub(in crate::file_explorer) fn and(mut self, other: Touched) -> Touched {
        for f in other.folders {
            if !self.folders.contains(&f) {
                self.folders.push(f);
            }
        }
        self.items.extend(other.items);
        self
    }

    /// Tell the explorers.
    pub(in crate::file_explorer) fn announce(&self) {
        files_changed_in(&self.folders);
        items_changed(&self.items);
    }
}

/// How far a job has got, written by its thread and read by the action bar. Copies and
/// moves count bytes; deletes count items.
#[derive(Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    /// The name of the file being worked on.
    current: Mutex<String>,
    /// Set by the Cancel button; the job stops at the next chunk or item.
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// An `Interrupted` error once cancelled, for `?` in copy loops.
    pub fn check(&self) -> std::io::Result<()> {
        if self.cancelled() { Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")) } else { Ok(()) }
    }

    pub fn set_current(&self, name: &str) {
        if let Ok(mut c) = self.current.lock() {
            name.clone_into(&mut c);
        }
    }

    fn current(&self) -> String {
        self.current.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// `(done, total)`.
    fn amounts(&self) -> (u64, u64) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
}

/// A finished job's message, and what to select once the folder has been read again.
pub(in crate::file_explorer) type Done = (String, Option<After>);

/// A copy, move or delete running on its own thread (in `FileExplorer::jobs`): what the
/// action bar shows about it.
pub(in crate::file_explorer) struct Transfer {
    progress: Arc<Progress>,
    /// "Copying 3 items".
    label: String,
    /// Progress counts bytes (copies, moves) rather than items (deletes).
    bytes: bool,
    started: Instant,
}

/// What the action bar shows while jobs run.
pub(in crate::file_explorer) struct JobSummary {
    /// 0..=1.
    pub(in crate::file_explorer) fraction: f32,
    /// "Copying 3 items · 45 M of 120 M · 37% · ~12 s left".
    pub(in crate::file_explorer) text: String,
    /// The file being worked on now.
    pub(in crate::file_explorer) current: String,
}

impl FileExplorer {
    /// Put the targets on the file clipboard (and their paths on the system clipboard as text).
    pub fn copy(&mut self, ctx: &egui::Context, cut: bool) {
        self.find = None;
        let paths = self.targets();
        if paths.is_empty() {
            return;
        }
        ctx.copy_text(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
        let verb = if cut { "Cut" } else { "Copied" };
        let anywhere = match self.transport() {
            Some(t) => format!("paste in any folder on {}", t.label()),
            None => "paste in any folder".into(),
        };
        self.set_status(format!("{verb} {} — {anywhere}", count(paths.len())), false);
        set_clipboard(Some(Clip { paths, cut, origin: self.origin() }));
        self.clear_selection();
    }

    /// Whether files from `origin` (see [`origin`](Self::origin)) can go into this
    /// explorer's folders; says why not when they can't.
    pub(in crate::file_explorer) fn accepts_from(&mut self, origin: &MachineKey) -> bool {
        if *origin == self.origin() {
            return true;
        }
        let here = self.transport().map_or_else(|| "this computer".to_string(), |t| t.label());
        let there = if origin.is_remote() { "another host" } else { "this computer" };
        self.set_status(format!("Files can't be copied from {there} to {here} yet"), true);
        false
    }

    /// Paste the file clipboard into `dest` (default: the current folder). Without a file
    /// clipboard, `text` holding absolute paths (or file:// URIs) is pasted as a copy.
    pub fn paste(&mut self, ctx: &egui::Context, dest: Option<PathBuf>, text: Option<&str>) {
        self.find = None;
        let dest = dest.unwrap_or_else(|| self.dir.clone());
        match clipboard_owned() {
            Some(clip) => {
                if !self.accepts_from(&clip.origin) {
                    return;
                }
                if clip.cut {
                    set_clipboard(None);
                }
                self.start_op(ctx, if clip.cut { Op::Move } else { Op::Copy }, clip.paths, dest);
            }
            // Paths as text are this machine's.
            None if self.backend.machine().is_remote() => {}
            None => {
                let paths = text.map(parse_paths).unwrap_or_default();
                if !paths.is_empty() {
                    self.start_op(ctx, Op::Copy, paths, dest);
                }
            }
        }
    }

    /// Files dropped from another window: move or copy them into the folder under `pos`
    /// (or the current folder).
    pub fn drop_external(&mut self, ctx: &egui::Context, op: Op, paths: Vec<PathBuf>, pos: Option<Pos2>) {
        if !self.accepts_from(&MachineKey::default()) {
            return;
        }
        let dest = pos.and_then(|p| self.folder_at(p, &paths)).unwrap_or_else(|| self.dir.clone());
        self.start_op(ctx, op, paths, dest);
    }

    /// The folder entry under `pos`, unless it's one of the files being dragged.
    pub(in crate::file_explorer) fn folder_at(&self, pos: Pos2, dragged: &[PathBuf]) -> Option<PathBuf> {
        let layout = self.layout?;
        let i = self.item_under(&layout, pos)?;
        let e = &self.entries[i];
        (e.is_dir && !dragged.contains(&e.path)).then(|| e.path.clone())
    }

    /// Copy or move `paths` into `dest` on a background thread.
    pub fn start_op(&mut self, ctx: &egui::Context, op: Op, paths: Vec<PathBuf>, dest: PathBuf) {
        if paths.is_empty() {
            return;
        }
        let (verb, past) = if op == Op::Copy { ("Copying", "copied") } else { ("Moving", "moved") };
        let label = format!("{verb} {}", count(paths.len()));
        let backend = self.backend.clone();
        let shown = self.shown_path(&dest);
        let touched = Touched::folder(dest.clone());
        let touched = if op == Op::Move { touched.and(Touched::gone(&paths)) } else { touched };
        self.spawn_job(ctx, label, backend.progress_in_bytes(), touched, move |progress| {
            let total = paths.len();
            backend.run_op(op, &paths, &dest, progress).map_err(|e| e.to_string()).map(|n| {
                if progress.cancelled() {
                    format!("Cancelled — {past} {n} of {}", count(total))
                } else if n == 0 {
                    "Nothing to do — already here".to_string()
                } else {
                    let verb = if op == Op::Copy { "Copied" } else { "Moved" };
                    format!("{verb} {} to {shown}", count(n))
                }
            })
        });
    }

    /// Run `work` on a new thread as a job the action bar follows. `touched` is what it
    /// changes: the explorers showing that re-read when it is done.
    pub(in crate::file_explorer) fn spawn_job(
        &mut self,
        ctx: &egui::Context,
        label: String,
        bytes: bool,
        touched: Touched,
        work: impl FnOnce(&Progress) -> Result<String, String> + Send + 'static,
    ) {
        self.spawn_job_then(ctx, label, bytes, touched, move |p| work(p).map(|msg| (msg, None)));
    }

    /// [`spawn_job`](Self::spawn_job) for work that also says what to select once the
    /// folder has been read again (an item made or renamed on an ssh host).
    pub(in crate::file_explorer) fn spawn_job_then(
        &mut self,
        ctx: &egui::Context,
        label: String,
        bytes: bool,
        touched: Touched,
        work: impl FnOnce(&Progress) -> Result<Done, String> + Send + 'static,
    ) {
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        self.set_status(format!("{label}…"), false);
        let transfer = Transfer { progress, label, bytes, started: Instant::now() };
        self.jobs.push("nex-files", ctx.clone(), transfer, move || {
            let result = work(&p);
            touched.announce();
            result
        });
    }

    /// Stop every running job (each stops at its next chunk or item).
    pub(in crate::file_explorer) fn cancel_jobs(&mut self) {
        for job in self.jobs.iter() {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Ask to delete the targets; nothing is deleted until `confirm_delete` is called.
    pub fn request_delete(&mut self) {
        let paths = self.targets();
        if !paths.is_empty() {
            // Worked out here, once, from the listing: the dialog is drawn every frame.
            self.delete_has_folder = self.entries.iter().any(|e| e.is_dir && !e.is_symlink && paths.contains(&e.path));
            self.confirm_delete = Some(paths);
        }
    }

    pub(in crate::file_explorer) fn cancel_delete(&mut self) {
        self.confirm_delete = None;
    }

    /// The user confirmed: permanently delete on a background thread.
    pub(in crate::file_explorer) fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(paths) = self.confirm_delete.take() else { return };
        // Deleted files can't be pasted any more.
        if let Some(mut clip) = clipboard_owned() {
            clip.paths.retain(|p| !paths.contains(p));
            set_clipboard((!clip.paths.is_empty()).then_some(clip));
        }
        self.clear_selection();
        let label = format!("Deleting {}", count(paths.len()));
        let backend = self.backend.clone();
        let touched = Touched::gone(&paths);
        self.spawn_job(ctx, label, false, touched, move |progress| {
            backend.delete_paths(&paths, progress).map_err(|e| e.to_string()).map(|n| {
                if progress.cancelled() { format!("Cancelled — deleted {n} of {}", count(paths.len())) } else { format!("Deleted {}", count(n)) }
            })
        });
    }

    pub(in crate::file_explorer) fn set_status(&mut self, text: String, error: bool) {
        self.status = Some(StatusLine { text, is_error: error, at: Instant::now() });
    }

    pub(in crate::file_explorer) fn poll_jobs(&mut self, ctx: &egui::Context) {
        // A job whose thread ended without a result is just gone.
        for r in self.jobs.poll().into_iter().filter_map(|(_, r)| r) {
            match r {
                Ok((msg, after)) => {
                    self.set_status(msg, false);
                    if let Some(after) = after {
                        self.after_listing(after);
                    }
                }
                Err(msg) => self.set_status(msg, true),
            }
        }
        if generation(&self.dir) != self.seen_generation {
            self.refresh_in_background();
        }
        if !self.jobs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// The running jobs, added up into one line and one bar.
    pub(in crate::file_explorer) fn job_summary(&self) -> Option<JobSummary> {
        let first = self.jobs.first()?;
        let fraction_of = |job: &Transfer| {
            let (done, total) = job.progress.amounts();
            if total == 0 { 0.0 } else { (done as f64 / total as f64).min(1.0) }
        };
        let byte_jobs: Vec<&Transfer> = self.jobs.iter().filter(|j| j.bytes).collect();
        let (done, total) = byte_jobs.iter().map(|j| j.progress.amounts()).fold((0, 0), |(d, t), (jd, jt)| (d + jd, t + jt));
        // Mixed jobs (a copy and a delete) can't be added up by bytes: average them.
        let fraction = if byte_jobs.len() == self.jobs.len() && total > 0 {
            done as f64 / total as f64
        } else {
            self.jobs.iter().map(fraction_of).sum::<f64>() / self.jobs.len() as f64
        };
        let mut parts = vec![if self.jobs.len() == 1 { first.label.clone() } else { format!("{} operations", self.jobs.len()) }];
        if !byte_jobs.is_empty() && total > 0 {
            parts.push(format!("{} of {}", human_size(done), human_size(total)));
        }
        parts.push(format!("{:.0}%", fraction * 100.0));
        let elapsed = self.jobs.iter().map(|j| j.started).min().map(|t| t.elapsed()).unwrap_or_default();
        if let Some(eta) = eta(elapsed, fraction) {
            parts.push(eta);
        }
        if self.jobs.iter().any(|j| j.progress.cancelled()) {
            parts = vec!["Cancelling…".into()];
        }
        Some(JobSummary { fraction: fraction.clamp(0.0, 1.0) as f32, text: parts.join(" · "), current: first.progress.current() })
    }
}

/// "~12 s left", once a job has run long enough for its rate to mean something.
fn eta(elapsed: Duration, fraction: f64) -> Option<String> {
    if elapsed < Duration::from_secs(1) || fraction <= 0.01 || fraction >= 1.0 {
        return None;
    }
    let left = elapsed.as_secs_f64() * (1.0 - fraction) / fraction;
    Some(match left {
        s if s < 60.0 => format!("~{:.0} s left", s.max(1.0)),
        s if s < 3600.0 => format!("~{:.0} min left", s / 60.0),
        s => format!("~{:.1} h left", s / 3600.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_waits_then_estimates() {
        assert_eq!(eta(Duration::from_millis(500), 0.5), None);
        assert_eq!(eta(Duration::from_secs(10), 0.5).as_deref(), Some("~10 s left"));
        assert_eq!(eta(Duration::from_secs(60), 0.25).as_deref(), Some("~3 min left"));
        assert_eq!(eta(Duration::from_secs(10), 1.0), None);
    }

    /// Reading the clipboard (every frame, in every explorer) shares it instead of copying
    /// its paths; changing it goes through a copy.
    #[test]
    fn clipboard_reads_share_one_copy() {
        let paths: Vec<PathBuf> = (0..1000).map(|i| PathBuf::from(format!("/data/file-{i}"))).collect();
        set_clipboard(Some(Clip { paths: paths.clone(), cut: false, origin: MachineKey::default() }));
        let (a, b) = (clipboard().unwrap(), clipboard().unwrap());
        assert!(Arc::ptr_eq(&a, &b));
        let mut owned = clipboard_owned().unwrap();
        owned.paths.truncate(1);
        assert_eq!(a.paths, paths, "the shared copy is untouched");
        set_clipboard(None);
        assert!(clipboard().is_none());
    }
}
