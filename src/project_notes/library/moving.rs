//! Moving a note to another folder, in the background.

use std::io;

use nex_host::notes::{Identity, Note};

use super::Library;
use super::deleting::CLOSES_WAIT;
use crate::project_notes::pane::{self, Handover};
use crate::project_notes::store::{self, Folder};

/// What is kept about a move under way: the folder, the file asked for and which note.
pub(super) type Moving = (Folder, String, Identity);

/// How one move went.
pub struct Moved {
    pub folder: Folder,
    pub file: String,
    pub identity: Identity,
    /// The file that was moved: a closed pane's last write may have renamed it first.
    pub from: String,
    pub result: io::Result<Note>,
}

impl Library {
    /// Move the note `identity` of `dir`, last seen as `file`, into the folder `to` of its
    /// notes ([`store::move_to`]), in the background, once closed panes' writes into `dir`
    /// are done; a pane closed meanwhile takes turns with it through `handover`. The list
    /// keeps it where it was until then; [`poll_moved`](Self::poll_moved) says how it went.
    pub fn move_note(&mut self, ctx: &egui::Context, dir: Folder, file: String, identity: Identity, to: String, handover: Handover) {
        let (folder, name, which) = (dir.clone(), file.clone(), identity.clone());
        // Made here, so a thread that never starts says the note stayed too.
        let outcome = handover.outcome();
        self.moving.push("nex-note-move", ctx.clone(), (dir, file, identity), move || {
            let busy = || io::Error::new(io::ErrorKind::TimedOut, "the note is still being saved");
            if !pane::wait_closes(&folder, CLOSES_WAIT) {
                return (name, Err(busy()));
            }
            let Some(left) = handover.send(CLOSES_WAIT) else { return (name, Err(busy())) };
            let (name, which) = left.unwrap_or((name, which));
            let result = store::move_to(&folder, &name, &which, &to);
            outcome.set(result.as_ref().ok().map(|note| note.file.clone()));
            (name, result)
        });
    }

    /// The moves that finished (a thread that died is `Other`).
    pub fn poll_moved(&mut self) -> Vec<Moved> {
        let done = self.moving.poll();
        done.into_iter()
            .map(|((folder, file, identity), done)| {
                let (from, result) = done.unwrap_or_else(|| (file.clone(), Err(io::Error::other("the move didn't finish"))));
                Moved { folder, file, identity, from, result }
            })
            .collect()
    }
}
