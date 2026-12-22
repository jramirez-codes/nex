//! Bringing the last session back (`restore-session`): the window's tabs, split trees and
//! folders are snapshotted to `crate::session` while nex runs and on exit, and rebuilt on
//! the first frame of the next plain launch. Restored terminals start a fresh shell and type
//! in what was running in it (Claude Code resumes its conversation).
//!
//! Restoring is lazy: before the first frame only the tab being shown gets its panes. Every
//! pane id and tab id is reserved up front, in the order an eager restore would hand them out,
//! so the layout, the ids and the session file come out the same once everything is built.
//! The other tabs' panes (`Pending`) are opened two a frame by [`App::session_frame`], or all
//! at once the moment the user shows their tab. Until a pane is opened, a snapshot describes it
//! from its saved state.
//!
//! Autosaving keeps the UI thread to taking the snapshot: the resume ids agent panes need are
//! read from disk, and the JSON built, compared and written, on a `jobs::Job` thread (see
//! [`write_autosave`](autosave::write_autosave)).
//!
//! - `saved`: reading a saved session, without an `App`.
//! - `rebuild`: opening its panes, over the first frames. Start reading here, at
//!   `App::restore_session`.
//! - `snapshot`: the window as a `Session`.
//! - `autosave`: writing that to the session file.

mod autosave;
mod rebuild;
mod saved;
mod snapshot;
#[cfg(test)]
mod tests;

pub use saved::first_shell_dir;

use std::time::{Duration, Instant};

use crate::app::App;
use crate::jobs::Job;
use crate::pane::PaneId;
use crate::session::{self, PaneState};

/// How soon after the user typed into a pane its shell exiting counts as the user's.
const USER_EXIT_WINDOW: Duration = Duration::from_secs(3);

/// A saved pane waiting to be opened under its reserved id.
struct PendingPane {
    id: PaneId,
    state: PaneState,
    /// The card it is sized for, in the saved layout.
    card: egui::Rect,
}

/// A restored tab whose panes aren't all tried yet: where focus goes if a pane fails.
struct PendingTab {
    uid: u64,
    /// The reserved id of each leaf of the saved tree, in `leaves` order.
    ids: Vec<PaneId>,
}

/// What a lazy restore still has to do.
#[derive(Default)]
pub(in crate::app) struct Pending {
    /// Panes to open, in the order to open them (the shown tab's first).
    panes: Vec<PendingPane>,
    tabs: Vec<PendingTab>,
    /// Reserved ids whose pane failed to open.
    failed: Vec<PaneId>,
    /// `restore_session` ran this frame: the first frame is drawn before the rest opens.
    fresh: bool,
}

impl Pending {
    pub(in crate::app) fn is_empty(&self) -> bool {
        self.panes.is_empty() && self.tabs.is_empty()
    }
}

/// What the window knows about the session file: the session to restore, whether this window
/// keeps the file, and what decides when it's saved. Kept by `App` as `session`.
pub(in crate::app) struct SessionState {
    /// The last session, to bring back on the first frame (see `crate::session`).
    pub(in crate::app) restore_at_start: Option<crate::session::Session>,
    /// This window keeps the session file: a plain launch holding the session lock (not a
    /// second window, `-e`, or another nex already running).
    pub(in crate::app) save_session: bool,
    /// The session lock, held for the window's lifetime (see `session::try_lock`).
    pub(in crate::app) _session_lock: Option<crate::session::Lock>,
    /// A tab was open at some point (a window that never opened one leaves the file alone).
    pub(in crate::app) had_tabs: bool,
    /// The last close was the user's: a close action, or a shell exiting right after the user
    /// typed into it (`exit`, Ctrl+D).
    pub(in crate::app) closed_by_user: bool,
    /// A shell exited without the user (logout's SIGHUP, a killed shell, a program ending):
    /// the session file is left as it was (no autosave, save on exit or clear) until the
    /// user next types, clicks or closes something.
    pub(in crate::app) session_suspended: bool,
    /// When the user last pressed a key, clicked or typed into the window.
    pub(in crate::app) last_user_input: Option<Instant>,
    /// The session as last written, so unchanged polls don't touch the disk.
    pub(in crate::app) saved_session: Option<String>,
    /// Something the session file records may have changed since the last autosave (see
    /// [`App::mark_session_dirty`]): autosave builds no snapshot while this is `false`.
    pub(in crate::app) dirty: bool,
    /// The panes of a lazy restore still to open.
    pub(in crate::app) pending: Pending,
    /// The autosave being written, answering with the JSON it wrote (`None`: unchanged).
    pub(in crate::app) autosave: Job<Option<String>>,
    /// How many snapshots [`App::snapshot_session`] has built, for tests that check work is
    /// skipped while nothing changed.
    #[cfg(test)]
    pub(in crate::app) snapshots: std::cell::Cell<usize>,
}

impl SessionState {
    /// `restore_at_start`, `save_session` and the lock as App::new got them; everything else starts off.
    pub(in crate::app) fn new(
        restore_at_start: Option<crate::session::Session>,
        save_session: bool,
        session_lock: Option<crate::session::Lock>,
    ) -> Self {
        SessionState {
            restore_at_start,
            save_session,
            _session_lock: session_lock,
            had_tabs: false,
            closed_by_user: false,
            session_suspended: false,
            last_user_input: None,
            saved_session: None,
            dirty: true,
            pending: Pending::default(),
            autosave: Job::new(),
            #[cfg(test)]
            snapshots: Default::default(),
        }
    }
}

impl App {
    /// Whether this window keeps the session file: it holds the lock, `restore-session` is
    /// on (off, the file is neither written nor removed), and no burst of shell exits has
    /// suspended it.
    pub(in crate::app) fn keeps_session(&self) -> bool {
        self.session.save_session && self.cfg.restore_session && !self.session.session_suspended
    }

    /// Whether the window emptying now means the next launch should start fresh: the user
    /// closed the last tab (not a logout killing the shells, nor a first frame that never
    /// opened a tab).
    pub(in crate::app) fn forgets_session_when_empty(&self) -> bool {
        self.keeps_session() && self.session.had_tabs && self.session.closed_by_user
    }

    /// Whether pane `id`'s shell exiting was the user's doing: they typed into it (and into
    /// the window) in the last few seconds, as with `exit` or Ctrl+D.
    pub(in crate::app) fn exit_by_user(&self, id: PaneId) -> bool {
        let recent = |at: Instant| at.elapsed() < USER_EXIT_WINDOW;
        self.session.last_user_input.is_some_and(recent) && self.panes.terminal(id).is_some_and(|t| recent(t.last_input))
    }

    /// The user closed a pane or tab (a close action or button): the session follows again.
    pub(in crate::app) fn user_closing(&mut self) {
        self.session.closed_by_user = true;
        self.session.session_suspended = false;
    }

    /// Something the session file records may have changed (a tab, a split, a pane's folder,
    /// zoom or running program): the next autosave builds a snapshot and compares it.
    pub(in crate::app) fn mark_session_dirty(&mut self) {
        self.session.dirty = true;
    }

    /// The session's work for one frame, run by `update` every frame before drawing: build
    /// more of the panes `restore_session` left for later, and take a finished autosave's
    /// answer.
    pub(in crate::app) fn session_frame(&mut self, ctx: &egui::Context) {
        if let Some(Some(json)) = self.session.autosave.poll() {
            self.session.saved_session = Some(json);
        }
        if !self.session.pending.is_empty() {
            self.restore_step(ctx);
        }
    }

    /// The user closed the last tab: the next launch starts fresh.
    pub(in crate::app) fn forget_session(&mut self) {
        self.session.autosave.cancel();
        session::clear();
        self.session.saved_session = None;
    }
}
