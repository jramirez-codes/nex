//! The file-explorer pane shown in the Files tab: a directory listing (as a list or a grid of
//! tiles) you can navigate with the mouse, keyboard or a touch screen. Folders open in place;
//! files open with the desktop's default app, or any app from "Open With".
//!
//! The path bar has Back / Forward / Up buttons and clickable breadcrumbs; clicking beside
//! them (or Ctrl+L) types a location instead, with Tab completion. Typing letters in the
//! listing jumps to the first matching name.
//!
//! Files can be copied, cut and pasted (Ctrl+C / Ctrl+X / Ctrl+V, the right-click menu, or the
//! action bar that appears while items are selected), and dragged onto folders, onto another
//! explorer pane, or onto a terminal (which inserts their paths). Hold Ctrl while dropping to
//! copy instead of move. Copies, moves and deletes run in the background with a progress bar
//! and a Cancel button in the action bar. Items can be renamed in place (F2), new folders and
//! files created, and a Properties dialog shows a file's details. On touch screens a tap opens,
//! a long press starts selecting, dragging scrolls, and a long press followed by a drag (or,
//! while selecting, dragging a selected item) moves the selection. Delete (the key, the
//! right-click menu or the action bar) asks for confirmation, then permanently deletes the
//! selection.
//!
//! An explorer opened from a terminal in an `ssh` session shows that session's folder on the
//! host (see `fs/remote.rs`, picked by `fs/backend.rs`): listings load in the background, and file operations run there.
//! Files can't be copied between the host and this machine, or opened with a local app; a file
//! there can be downloaded to this device's Downloads folder (`fs/download.rs`).
//!
//! Folders are read off the UI thread, on this machine too (a `Job`, `listing`). Opening a
//! folder waits for the read for a moment (`SYNC_LISTING`), so a small folder shows at once; a
//! big one shows "Loading…" (after `LOADING_DELAY`) and its listing comes in when it is read,
//! with what to select then (`After`) applied to it. A folder re-read because time passed or
//! files changed (`refresh_if_stale`, which the app calls for the explorers on screen only)
//! keeps showing the listing, its selection and its scroll position until the new one
//! arrives. A folder on this machine with a live watch isn't re-read on a timer: the watch
//! says when it changes (through `files_changed`), and file operations name the folders they
//! changed (`files_changed_in`).

pub mod fs;
mod input;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{Color32, Pos2, Rect};

use crate::config::View;
use crate::jobs::{Job, Jobs};
use crate::remote::exec::Transport;
use crate::remote::machine::{Location, LoginLatch, Machine, MachineKey};
use crate::ui::file_icons::file_glyph;
use crate::ui::glide::Glide;
use crate::ui::scroll::ScrollView;
use crate::uri::tilde;

use fs::backend::FsBackend;
use fs::error::FsError;
use fs::ops::human_size;
use fs::remote::Listing;
use fs::transfer::{Done, Transfer, generation};
use input::Press;
use input::edit::{Find, OpenWith, Rename};
use input::line_edit::LineEdit;
use view::items::Layout;
use view::properties::Properties;

#[allow(unused_imports, reason = "for the app's callers that know which folders changed")]
pub use fs::transfer::files_changed_in;
pub use fs::transfer::{Op, files_changed};
pub use input::{ExplorerDrag, release_pos};
pub use view::items::{drag_image, paint_drag_ghost};

/// How many folders Back remembers.
const HISTORY: usize = 100;

/// How long opening a folder may wait for its listing on the UI thread before it shows it
/// once it's in: small folders show at once.
const SYNC_LISTING: Duration = Duration::from_millis(30);

/// How often a watched folder is re-read anyway. The watch doesn't see everything: a file
/// growing (writes aren't watched, or a copy would wake the app thousands of times), changes on
/// network and FUSE mounts, a folder deleted and made again (its watch dies with the old one;
/// the re-read watches the new one).
const WATCHED_REFRESH: Duration = Duration::from_secs(10);

/// A folder still being read says so only after this long, so a quick read doesn't flash "Loading…".
pub(in crate::file_explorer) const LOADING_DELAY: Duration = Duration::from_millis(150);

/// Something an explorer asks the app to do (the app owns the other panes).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Split a terminal off this pane, starting in the folder (on the explorer's host, for
    /// one on an ssh host).
    OpenTerminal(PathBuf),
    /// The ssh host wants a password nex's own connections can't type (its name).
    NeedsLogin(String),
}

/// What an explorer on an ssh host learns from its listings (unused on this machine).
#[derive(Default)]
struct HostState {
    /// The home folder there, once a listing has said.
    home: Option<PathBuf>,
    /// A login failure was reported to the app (once until a listing works again).
    login: LoginLatch,
}

/// What to do with a listing still on its way, once it's there.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::file_explorer) enum After {
    /// Select the item leading back to this folder (see `select_towards`).
    Towards(PathBuf),
    Select(PathBuf),
    /// Select it and start renaming it, the whole name selected (a new item).
    Rename(PathBuf),
}

/// One item of a listing. The labels its row or tile shows (glyph, size, extension) are
/// worked out once, when it is made, rather than on every frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    /// File size in bytes (`None` for directories).
    pub size: Option<u64>,
    pub is_symlink: bool,
    /// A file with an execute bit set.
    pub executable: bool,
    /// The colored glyph of a known kind of file (`None` for folders and unknown files).
    glyph: Option<(char, Color32)>,
    /// The size as the listing shows it ("12 KB"; empty when `size` is `None`, as for folders).
    size_label: String,
    /// An unknown file's extension printed on its page in grid tiles: upper case, up to four
    /// characters (`None` when there is none, it is longer, or the file has a glyph or is a folder).
    ext_label: Option<String>,
}

impl Entry {
    /// An item of a listing. Every `Entry` is made here, so what is worked out from these
    /// fields once (for drawing its row) stays in step with them.
    pub fn new(name: String, path: PathBuf, is_dir: bool, size: Option<u64>, is_symlink: bool, executable: bool) -> Entry {
        let glyph = (!is_dir).then(|| file_glyph(&name, executable)).flatten();
        let size_label = size.map(human_size).unwrap_or_default();
        let ext_label = (!is_dir && glyph.is_none())
            .then(|| path.extension().map(|x| x.to_string_lossy().to_uppercase()).filter(|x| x.chars().count() <= 4))
            .flatten();
        Entry { name, path, is_dir, size, is_symlink, executable, glyph, size_label, ext_label }
    }

    /// The colored glyph of a known kind of file (`None` for folders and unknown files).
    pub fn glyph(&self) -> Option<(char, Color32)> {
        self.glyph
    }

    /// The size as the listing shows it (empty when `size` is `None`, as for folders).
    pub fn size_label(&self) -> &str {
        &self.size_label
    }

    /// An unknown file's extension, as printed on its page in grid tiles.
    pub fn ext_label(&self) -> Option<&str> {
        self.ext_label.as_deref()
    }
}

/// How the last file operation (or another action) went, shown in the action bar for a while.
#[derive(Clone)]
pub(in crate::file_explorer) struct StatusLine {
    pub text: String,
    pub is_error: bool,
    /// When it was reported.
    pub at: Instant,
}

pub struct FileExplorer {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    /// Keyboard cursor (and the single selection when nothing is marked).
    pub selected: usize,
    /// Multi-selection, as paths in the current folder.
    pub marked: BTreeSet<PathBuf>,
    /// Touch-style selection mode: taps toggle items instead of opening them.
    pub selecting: bool,
    pub view: View,
    /// The list | grid control's sliding pill.
    segment: Glide,
    pub show_hidden: bool,
    pub error: Option<String>,
    /// The last press came from a touch screen: use larger hit targets. Panes made on a phone
    /// start with it set (see `App::explorer_at`), so they're touch-sized before any input.
    pub touch: bool,
    scroll: ScrollView,
    /// Zoom level of this pane (1.0 = normal); see `input/zoom.rs`.
    zoom: f32,
    /// What to keep in place while zooming, applied on the next paint; see `input/zoom.rs`.
    zoom_anchor: Option<input::zoom::Anchor>,
    /// Scroll the selection into view on the next paint (after keyboard moves).
    reveal: bool,
    /// Columns and items per page, from the last paint (for keyboard movement).
    cols: usize,
    page_items: usize,
    layout: Option<Layout>,
    last_refresh: Instant,
    /// `generation` of the folder at its last read: when it differs, something changed there.
    seen_generation: u64,
    /// The listing being read in the background.
    listing: Job<Result<Listing, FsError>>,
    /// How many listings were started (tests).
    #[cfg(test)]
    reads_started: usize,
    /// How long opening a folder on this machine waits for its listing before it carries on
    /// without (see `SYNC_LISTING`). Tests that check the background path set it to zero; the
    /// others get a long one, so they stay deterministic (the wait ends as soon as the listing
    /// lands, so it costs nothing).
    sync_budget: Duration,
    /// The folder shown has no listing yet: when it began to be read.
    awaiting: Option<Instant>,
    /// What to select once the listing on its way arrives.
    after: Option<After>,
    /// `after` was set while the read on its way was already running, so that read may not
    /// show what it names: a re-read starts a new one. Cleared by every read started.
    after_outdates_read: bool,
    /// The context to repaint when a background listing is in: the one this was last
    /// painted in (an explorer on an ssh host has it from the start).
    repaint: Arc<OnceLock<egui::Context>>,
    /// Watching `dir` (the folder it was made for), so changes show up right away.
    watch: Option<(PathBuf, crate::platform::DirWatch)>,
    press: Option<Press>,
    /// The latest press in the listing wasn't one on it (it landed on a menu or something else
    /// drawn over the listing, or in the rename field): that finger doesn't scroll it.
    press_refused: bool,
    /// Last known pointer position: a touch release also reports the pointer as gone, so the
    /// release frame needs this to know where a drop landed.
    last_pos: Option<Pos2>,
    last_click: Option<(usize, f64)>,
    jobs: Jobs<Result<Done, String>, Transfer>,
    status: Option<StatusLine>,
    /// Items waiting for the user to confirm they should be permanently deleted.
    confirm_delete: Option<Vec<PathBuf>>,
    /// One of them is a folder (not a link to one), worked out when the dialog was asked for.
    delete_has_folder: bool,
    /// Folders visited before and after this one (Back / Forward), most recent last.
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    /// The location bar's text field, while typing a path.
    location: Option<LineEdit>,
    /// An item being renamed in place.
    rename: Option<Rename>,
    /// Where the rename field was drawn last frame (presses there stay in the field).
    rename_rect: Option<Rect>,
    /// Type-to-find: what's been typed so far.
    find: Option<Find>,
    /// The Properties dialog, and a request to open one (on the next paint).
    properties: Option<Properties>,
    pending_properties: Option<PathBuf>,
    /// Apps for the right-clicked file's "Open With" menu, loading in the background.
    open_with: Option<OpenWith>,
    /// The last right-click landed on an item (not empty space).
    menu_on_item: bool,
    /// The progress bar's drawn length, easing toward the jobs' real progress.
    shown_progress: f32,
    /// Requests for the app, taken after each paint.
    pub requests: Vec<Request>,
    /// The machine the folder is on, and what is done there.
    backend: FsBackend,
    host: HostState,
    /// Where files on the host can be downloaded to on this device (its Downloads folder;
    /// `None` for an explorer of this machine's own files, or where no Downloads
    /// folder could be found).
    download_dir: Option<PathBuf>,
}

impl FileExplorer {
    pub fn new(dir: PathBuf) -> Self {
        Self::make(dir, FsBackend::new(Machine::Local), None)
    }

    /// An explorer showing `dir` on the host `transport` reaches. `dir` may start with `~`
    /// (it's read as the host's home folder).
    pub fn new_remote(ctx: &egui::Context, transport: Arc<Transport>, dir: PathBuf) -> Self {
        Self::make(dir, FsBackend::new(Machine::Remote(transport)), Some(ctx))
    }

    /// `ctx`: what background work repaints, when it's known from the start.
    fn make(dir: PathBuf, backend: FsBackend, ctx: Option<&egui::Context>) -> Self {
        let repaint = Arc::new(OnceLock::new());
        let download_dir = if backend.machine().is_remote() { crate::platform::downloads_dir() } else { None };
        if let Some(ctx) = ctx {
            let _ = repaint.set(ctx.clone());
        }
        let seen_generation = generation(&dir);
        let mut b = Self {
            dir,
            entries: Vec::new(),
            selected: 0,
            marked: BTreeSet::new(),
            selecting: false,
            view: View::default(),
            segment: Glide::new(0.2),
            show_hidden: false,
            error: None,
            touch: false,
            scroll: ScrollView::default(),
            zoom: 1.0,
            zoom_anchor: None,
            reveal: false,
            cols: 1,
            page_items: 10,
            layout: None,
            last_refresh: Instant::now(),
            seen_generation,
            listing: Job::new(),
            #[cfg(test)]
            reads_started: 0,
            sync_budget: if cfg!(test) { Duration::from_secs(5) } else { SYNC_LISTING },
            awaiting: Some(Instant::now()),
            after: None,
            after_outdates_read: false,
            repaint,
            watch: None,
            press: None,
            press_refused: false,
            last_pos: None,
            last_click: None,
            jobs: Jobs::new(),
            status: None,
            confirm_delete: None,
            delete_has_folder: false,
            back: Vec::new(),
            forward: Vec::new(),
            location: None,
            rename: None,
            rename_rect: None,
            find: None,
            properties: None,
            pending_properties: None,
            open_with: None,
            menu_on_item: false,
            shown_progress: 0.0,
            requests: Vec::new(),
            backend,
            host: HostState::default(),
            download_dir,
        };
        b.refresh();
        b
    }

    pub fn title(&self) -> String {
        match self.transport() {
            Some(t) => format!("{}: {}", t.label(), self.shown_path(&self.dir)),
            None => tilde(&self.dir),
        }
    }

    /// The host this explorer's folder is on, if it isn't this machine.
    pub fn transport(&self) -> Option<&Arc<Transport>> {
        self.backend.machine().transport()
    }

    /// Where this explorer is: its folder, on its machine.
    pub fn location(&self) -> Location {
        Location { machine: self.backend.machine().clone(), dir: self.dir.clone() }
    }

    /// Which machine the paths are on. Files only move between explorers on the same one.
    pub fn origin(&self) -> MachineKey {
        self.backend.machine().key()
    }

    /// The home folder, on the machine the folder is on.
    pub fn home(&self) -> Option<PathBuf> {
        match self.backend.machine() {
            Machine::Remote(_) => self.host.home.clone(),
            Machine::Local => crate::platform::home_dir(),
        }
    }

    /// `path` for people: under the home folder as `~/…`.
    pub(in crate::file_explorer) fn shown_path(&self, path: &Path) -> String {
        if !self.backend.machine().is_remote() {
            return tilde(path);
        }
        match self.home().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => format!("~/{}", rest.display()),
            None => path.display().to_string(),
        }
    }

    /// The context background jobs on an ssh host repaint (one made locally has its own).
    pub(in crate::file_explorer) fn ctx_for_jobs(&self) -> egui::Context {
        self.repaint.get().filter(|_| self.backend.machine().is_remote()).cloned().unwrap_or_default()
    }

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

    /// Open `dir`, remembering this folder for Back.
    pub fn navigate(&mut self, dir: PathBuf) {
        if dir != self.dir {
            self.back.push(self.dir.clone());
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.go_to(dir);
    }

    /// Show `dir` without touching the history.
    fn go_to(&mut self, dir: PathBuf) {
        let from = std::mem::replace(&mut self.dir, dir);
        self.entries.clear();
        self.marked.clear();
        self.selecting = false;
        self.selected = 0;
        self.scroll.set(0.0);
        self.location = None;
        self.rename = None;
        self.find = None;
        // The folder left's error isn't this one's (it would show while a big folder loads).
        self.error = None;
        self.awaiting = Some(Instant::now());
        // Whatever the folder left is still being read is no longer wanted.
        self.listing.cancel();
        // Applied when the listing lands, within the wait or later.
        self.after_listing(After::Towards(from));
        self.refresh();
        self.reveal = true;
    }

    /// When `from` is inside the folder now shown, select the item that leads back to it
    /// (going up from `a/b/c` to `a` selects `b`).
    fn select_towards(&mut self, from: &Path) {
        let Some(name) = from.strip_prefix(&self.dir).ok().and_then(|rest| rest.components().next()) else { return };
        let name = name.as_os_str().to_string_lossy();
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.selected = i;
        }
    }

    /// Put the cursor on `item` (an entry of this folder) and scroll it into view, showing
    /// hidden files first if it is one.
    pub fn reveal_item(&mut self, item: &Path) {
        if item.parent() != Some(self.dir.as_path()) {
            return;
        }
        if !self.show_hidden && item.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b".")) {
            self.show_hidden = true;
            self.refresh();
        }
        if self.listing.running() {
            self.after_listing(After::Select(item.to_path_buf()));
        } else {
            self.select_path(item);
        }
    }

    /// Go to the parent folder, selecting the folder we came from.
    pub fn up(&mut self) {
        if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
            self.navigate(parent);
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// The folder before this one.
    pub fn go_back(&mut self) {
        if let Some(dir) = self.back.pop() {
            self.forward.push(self.dir.clone());
            self.go_to(dir);
        }
    }

    /// The folder Back left.
    pub fn go_forward(&mut self) {
        if let Some(dir) = self.forward.pop() {
            self.back.push(self.dir.clone());
            self.go_to(dir);
        }
    }

    /// A text field (location bar or rename) has the keyboard: keys and typed text go there
    /// before any shortcut.
    pub fn editing(&self) -> bool {
        self.location.is_some() || self.rename.is_some()
    }

    /// A dialog (delete confirmation, Properties) is open and reads the keyboard itself.
    pub fn modal_open(&self) -> bool {
        self.confirm_delete.is_some() || self.properties.is_some() || self.pending_properties.is_some()
    }

    /// Whether Escape would close something here rather than reach the listing's own keys:
    /// the location bar or a rename being edited, type-to-find, or a selection of marked
    /// items. The phone's Back closes these first, as Escape does.
    pub fn escape_closes(&self) -> bool {
        self.location.is_some() || self.rename.is_some() || self.find.is_some() || !self.marked.is_empty() || self.selecting
    }

    /// Typed text: into the location bar or rename field, else type-to-find. Returns whether
    /// it was used.
    pub fn text(&mut self, text: &str) -> bool {
        if let Some(field) = self.location.as_mut() {
            field.insert(text);
        } else if let Some(r) = self.rename.as_mut() {
            r.field.insert(text);
        } else {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            // Space marks items, unless it's part of a name being typed.
            if text.is_empty() || (text.trim().is_empty() && self.find.is_none()) {
                return false;
            }
            self.find_type(&text);
        }
        true
    }

    /// Ctrl+C / Ctrl+X while a text field has the keyboard: its selected text.
    pub fn edit_clipboard(&mut self, cut: bool) -> Option<String> {
        let field = match (self.location.as_mut(), self.rename.as_mut()) {
            (Some(f), _) => f,
            (None, Some(r)) => &mut r.field,
            (None, None) => return None,
        };
        let s = if cut { field.cut() } else { field.selected_text() };
        (!s.is_empty()).then_some(s)
    }

    /// Open a folder in place, or a file with the desktop's default app.
    pub fn activate(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index) else { return };
        if entry.is_dir {
            let path = entry.path.clone();
            self.navigate(path);
        } else if let Some(t) = self.transport() {
            let msg = format!("Files on {} can't be opened here: open a terminal in this folder instead", t.label());
            self.set_status(msg, true);
        } else {
            crate::platform::open_uri(entry.path.as_os_str());
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let last = self.entries.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
        self.reveal = true;
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.refresh();
        self.reveal = true;
    }

    pub fn toggle_view(&mut self) {
        self.view = match self.view {
            View::List => View::Grid,
            View::Grid => View::List,
        };
        self.reveal = true;
    }

    pub fn select_all(&mut self) {
        self.marked = self.entries.iter().map(|e| e.path.clone()).collect();
    }

    pub fn clear_selection(&mut self) {
        self.marked.clear();
        self.selecting = false;
    }

    fn toggle_mark(&mut self, i: usize) {
        let Some(path) = self.entries.get(i).map(|e| e.path.clone()) else { return };
        if !self.marked.remove(&path) {
            self.marked.insert(path);
        }
        self.selected = i;
    }

    fn is_marked(&self, i: usize) -> bool {
        self.entries.get(i).is_some_and(|e| self.marked.contains(&e.path))
    }

    /// What an operation applies to: the marked items (in listing order), or the cursor's.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            self.entries.get(self.selected).map(|e| vec![e.path.clone()]).unwrap_or_default()
        } else {
            self.entries.iter().filter(|e| self.marked.contains(&e.path)).map(|e| e.path.clone()).collect()
        }
    }
}
