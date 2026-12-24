//! A note pane while its note is moved to another folder: it starts no save and no read
//! until the move is done, then follows the note. Closed meanwhile, its last write and the
//! move take turns through a [`Handover`], so the write never makes a second note.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nex_host::notes::{Identity, Note};

use super::NotePane;

/// A note as a last write left it: its file, and which note that is.
pub(crate) type Left = (String, Identity);

/// What one move and the last writes of its note's closed panes tell each other.
///
/// Until the move is sent a write claims its turn, goes to the old place and says what it
/// left there, and the move waits for it. After, a write waits for the move and goes where
/// the note went. The move waits for no write once it is sent, so neither waits for the other.
#[derive(Clone, Default)]
pub struct Handover(Arc<(Mutex<State>, Condvar)>);

#[derive(Default)]
struct State {
    /// Writes to the old place under way.
    claims: usize,
    /// The move is sent: no more claims.
    sent: bool,
    /// What the last of those writes left.
    left: Option<Left>,
    /// How the move ended: the note's new file, `None` when it stayed.
    done: Option<Option<String>>,
}

impl Handover {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait until `ready`, or `limit` has passed.
    fn wait(&self, limit: Duration, ready: impl Fn(&State) -> bool) -> MutexGuard<'_, State> {
        let waited = self.0.1.wait_timeout_while(self.state(), limit, |s| !ready(s));
        waited.unwrap_or_else(PoisonError::into_inner).0
    }

    /// A turn to write to the old place, unless the move is sent or over. Never waits.
    pub(super) fn claim(&self) -> Option<Claim> {
        let mut state = self.state();
        if state.sent || state.done.is_some() {
            return None;
        }
        state.claims += 1;
        Some(Claim(self.clone()))
    }

    /// For a write with no claim, off the UI thread: the note's new file once the move is
    /// over, `None` when it stayed (or isn't over within `limit`).
    pub(super) fn moved_to(&self, limit: Duration) -> Option<String> {
        self.wait(limit, |s| s.done.is_some()).done.clone().flatten()
    }

    /// For the move, off the UI thread: wait for the writes under way and mark it sent. What
    /// they left, or `None` when they aren't done within `limit` and it isn't to be sent.
    pub(crate) fn send(&self, limit: Duration) -> Option<Option<Left>> {
        let mut state = self.wait(limit, |s| s.claims == 0);
        if state.claims > 0 {
            return None;
        }
        state.sent = true;
        Some(state.left.clone())
    }

    /// Whether the move is marked sent: for a test that closes a pane after that.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn is_sent(&self) -> bool {
        self.state().sent
    }

    /// The move's end, to be said by whoever holds this: a drop says the note stayed, so it
    /// is said on every way out.
    pub(crate) fn outcome(&self) -> Outcome {
        Outcome(self.clone())
    }

    fn finish(&self, to: Option<String>) {
        self.state().done.get_or_insert(to);
        self.0.1.notify_all();
    }
}

/// A closed pane's turn to write to the old place, given back when dropped.
pub(super) struct Claim(Handover);

impl Claim {
    /// The write is done and left the note so (`None`: unknown).
    pub(super) fn left(self, left: Option<Left>) {
        if left.is_some() {
            self.0.state().left = left;
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.state().claims -= 1;
        self.0.0.1.notify_all();
    }
}

/// See [`Handover::outcome`].
pub(crate) struct Outcome(Handover);

impl Outcome {
    /// The note is in `to` now (`None`: it stayed).
    pub(crate) fn set(self, to: Option<String>) {
        self.0.finish(to);
    }
}

impl Drop for Outcome {
    fn drop(&mut self) {
        self.0.finish(None);
    }
}

impl NotePane {
    /// The note is about to be moved: no new save or re-read starts until
    /// [`release`](Self::release). Typing goes on as ever, and is saved then. Closed while
    /// held, the pane writes in turn with the move, through `handover`.
    pub fn hold(&mut self, handover: Handover) {
        self.held = Some(handover);
    }

    /// Whether nothing is reading or writing the note's file.
    pub fn settled(&self) -> bool {
        !self.load.running() && !self.save.running() && !self.reread.running()
    }

    /// Whether a save is running.
    pub fn saving(&self) -> bool {
        self.save.running()
    }

    /// Let go after a move: `moved` is the note where it is now (`None`: it stayed), which
    /// the next save writes to.
    pub fn release(&mut self, moved: Option<&Note>) {
        self.held = None;
        let Some(note) = moved else { return };
        let old = std::mem::replace(&mut self.file, note.file.clone());
        if old != self.file && !old.is_empty() && !self.former.contains(&old) {
            self.former.push(old);
        }
        self.note = Some(note.clone());
        // A read begun before the move is of the old place.
        self.writes += 1;
    }

    /// The note's metadata as last listed or saved.
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }
}
