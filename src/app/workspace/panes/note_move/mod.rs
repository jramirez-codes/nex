//! Moving a project note to another folder: the dialog that picks one, and the move
//! itself, which waits for the note's open panes and takes them with it.
//!
//! - here: the moves chosen, from asking to done.
//! - `dialog`: the dialog's state, and what its keys and clicks do.
//! - `pick`: the destination picked, and the steps between them.
//! - `lens`: the highlight's glide from pick to pick.
//! - `inks`: its text colors, by what is under them.
//! - `view`: how the dialog looks.

mod dialog;
mod inks;
mod lens;
mod pick;
mod view;

use std::time::{Duration, Instant};

use nex_host::notes::Identity;
use nex_host::proto::BAD_REQUEST;

use crate::app::App;
use crate::app::workspace::panes::note_move::dialog::NoteMove;
use crate::app::workspace::panes::note_move::lens::Lens;
#[cfg(all(test, target_os = "linux"))]
pub(in crate::app) use crate::app::workspace::panes::note_move::pick::Pick;
use crate::pane::{PaneId, PaneKind};
use crate::project_notes::pane::{Handover, NotePane};
use crate::project_notes::store::Folder;

/// How long after the dialog closes the on-screen keyboard's text is still taken to be for it:
/// the keyboard finishes a glided word, with a space after it, once the field is gone.
const TAIL: Duration = Duration::from_millis(500);

/// The moves asked for: the one still being asked about, and those chosen and not done.
#[derive(Default)]
pub(in crate::app) struct NoteMoves {
    asking: Option<NoteMove>,
    moving: Vec<Moving>,
    /// A line to toast at the next draw.
    say: Option<&'static str>,
    /// To go on with the moves as the app quits, when there is no frame.
    ctx: Option<egui::Context>,
    /// Until when what the on-screen keyboard types is dropped.
    dropping_until: Option<Instant>,
}

impl NoteMoves {
    /// The dialog closes: what the on-screen keyboard typed into it, or still will, goes with
    /// it, not to the pane behind.
    fn drop_typed(&mut self) {
        drop(crate::platform::typed_text());
        self.dropping_until = Some(Instant::now() + TAIL);
    }

    /// Whether what the on-screen keyboard types is still for the dialog that just closed.
    pub(in crate::app) fn dropping(&self) -> bool {
        self.dropping_until.is_some_and(|end| Instant::now() < end)
    }

    /// Whether the note called `file` in `folder` is being moved.
    fn is_moving(&self, folder: &Folder, file: &str) -> bool {
        self.moving.iter().any(|m| m.folder == *folder && (m.file == file || m.sent.as_ref().is_some_and(|(sent, _)| sent == file)))
    }

    /// Whether the dialog is up.
    pub(in crate::app) fn asking(&self) -> bool {
        self.asking.is_some()
    }

    pub(in crate::app) fn ctx(&self) -> Option<egui::Context> {
        self.ctx.clone()
    }

    /// Whether a chosen move is still to be done.
    pub(in crate::app) fn busy(&self) -> bool {
        !self.moving.is_empty()
    }

    /// Whether every chosen move is marked sent, on its own thread.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn sent(&self) -> bool {
        self.moving.iter().all(|m| m.handover.is_sent())
    }

    /// What the dialog has picked.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn picked(&self) -> Option<Pick> {
        self.asking.as_ref()?.pick.clone()
    }

    /// Where the dialog's highlight is going, or rests.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn highlight(&self) -> Option<egui::Rect> {
        self.asking.as_ref()?.lens.target()
    }

    /// The part of the dialog's highlight that was drawn last.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn highlight_seen(&self) -> Option<egui::Rect> {
        self.asking.as_ref()?.lens.seen()
    }

    /// Whether the dialog's field has the keyboard.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn typing(&self) -> bool {
        self.asking.as_ref().is_some_and(|ask| ask.typing)
    }

    /// What the dialog says is wrong with the name typed.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn error(&self) -> Option<&str> {
        self.asking.as_ref()?.error.as_deref()
    }
}

/// A move chosen.
struct Moving {
    folder: Folder,
    file: String,
    identity: Identity,
    to: String,
    /// The panes held for it.
    panes: Vec<PaneId>,
    /// Those a save may have changed the note of: they know it better than the row did.
    saved: Vec<PaneId>,
    /// Shared with those panes, for one that closes before it's done.
    handover: Handover,
    /// The file and note the library was asked to move, once no pane is busy with it.
    sent: Option<(String, Identity)>,
}

impl App {
    /// Ask which folder to move note `file` of `folder` into, which the Agents pane's row calls
    /// `title`.
    pub(in crate::app) fn ask_move_note(&mut self, folder: Folder, file: String, title: String, identity: Identity) {
        if self.project_notes.is_deleting(&folder, &file) {
            self.note_move.say = Some("That note is being deleted.");
        } else if self.refuse_moving(&folder, &file, &identity) {
        } else {
            let of_note = |(_, p): &(PaneId, &NotePane)| p.folder() == &folder && p.is_note(&identity, &file);
            let unsaved = self.panes.notes().filter(of_note).filter(|(_, p)| p.unsaved()).map(|(id, _)| id).collect();
            let typing = !self.chrome.soft_keyboard;
            self.note_move.asking = Some(NoteMove {
                folder,
                file,
                title,
                identity,
                pick: None,
                lens: Lens::default(),
                reveal: false,
                name: String::new(),
                error: None,
                just_opened: true,
                unsaved,
                typing,
                composing: false,
            });
        }
    }

    /// Whether note `identity` of `folder`, asked for as `file`, is being moved, and so is not
    /// to be moved or deleted: said in a toast then.
    pub(in crate::app) fn refuse_moving(&mut self, folder: &Folder, file: &str, identity: &Identity) -> bool {
        let moving = self.note_move.moving.iter().any(|m| {
            let recorded = identity.started_by.is_some() && m.identity == *identity;
            let shown = m.panes.iter().filter_map(|id| self.panes.note(*id)).any(|p| p.is_note(identity, file));
            m.folder == *folder && (m.file == file || recorded || shown)
        });
        if moving {
            self.note_move.say = Some("That note is still being moved.");
        }
        moving
    }

    /// Whether note `file` of `folder` is being moved, and so is not to be opened: a read of
    /// its old file would land after the move. Said in a toast then.
    pub(in crate::app) fn refuse_opening(&mut self, folder: &Folder, file: &str) -> bool {
        let moving = self.note_move.is_moving(folder, file);
        if moving {
            self.note_move.say = Some("That note is still being moved.");
        }
        moving
    }

    /// Hold every pane of a note being moved, and start each move whose panes are all done
    /// reading and writing.
    pub(in crate::app) fn advance_note_moves(&mut self, ctx: &egui::Context) {
        let mut moves = std::mem::take(&mut self.note_move.moving);
        for m in &mut moves {
            let mut busy = false;
            for (id, pane) in self.panes.notes_mut() {
                let sent = m.sent.as_ref().is_some_and(|(file, identity)| pane.is_note(identity, file));
                if pane.folder() == &m.folder && (sent || pane.is_note(&m.identity, &m.file)) && !m.panes.contains(&id) {
                    m.panes.push(id);
                }
                if m.panes.contains(&id) {
                    if pane.saving() && !m.saved.contains(&id) {
                        m.saved.push(id);
                    }
                    pane.hold(m.handover.clone());
                    busy |= !pane.settled();
                }
            }
            if busy || m.sent.is_some() {
                continue;
            }
            // A save that ran may have renamed or changed the note: its pane knows. Else the
            // row does, as a pane that isn't shown reads nothing again.
            let known = m.panes.iter().filter_map(|id| Some((*id, self.panes.note(*id)?))).filter(|(_, p)| !p.file().is_empty());
            let changed = known.filter(|(id, p)| m.saved.contains(id) || p.file() != m.file);
            let now = changed.filter_map(|(_, p)| Some((p.file().to_string(), Identity::of(p.note()?)))).next();
            let (file, identity) = now.unwrap_or_else(|| (m.file.clone(), m.identity.clone()));
            m.sent = Some((file.clone(), identity.clone()));
            let folder = self.linked(m.folder.clone());
            self.project_notes.move_note(ctx, folder, file, identity, m.to.clone(), m.handover.clone());
        }
        self.note_move.moving = moves;
    }

    /// The moves that finished: the list and the note's panes follow, or a toast says why
    /// the note stayed.
    pub(in crate::app) fn finish_note_moves(&mut self, ctx: &egui::Context) {
        for moved in self.project_notes.poll_moved() {
            let at = self.note_move.moving.iter().position(|m| {
                m.folder == moved.folder && m.sent.as_ref().is_some_and(|(file, identity)| *file == moved.file && *identity == moved.identity)
            });
            let held = at.map(|at| self.note_move.moving.remove(at).panes).unwrap_or_default();
            let note = moved.result.as_ref().ok();
            if let Some(note) = note {
                if moved.from != moved.file {
                    self.project_notes.remove(&moved.folder, &moved.from);
                }
                self.project_notes.put(&moved.folder, &moved.file, note.clone());
                let lists: Vec<PaneId> = self.panes.ids(PaneKind::Agents).collect();
                for id in lists {
                    if let Some(list) = self.panes.agents_mut(id) {
                        list.note_moved(&moved.folder, &moved.file, &note.file);
                    }
                }
            }
            let mut followed = false;
            for (_, pane) in self.panes.notes_mut().filter(|(id, _)| held.contains(id)) {
                pane.release(note);
                followed = true;
            }
            if followed && note.is_some() {
                self.mark_session_dirty();
            }
            if let Err(e) = moved.result {
                let host = moved.folder.host().map(|h| h.target.host().to_string());
                let said = match (e.kind(), host) {
                    // An unusable folder name is `InvalidInput` too, and is said as it is.
                    (std::io::ErrorKind::InvalidInput, Some(host)) if e.to_string().starts_with(BAD_REQUEST) => {
                        format!("Couldn't move the note: the nex-host on {host} is too old for that. Update it.")
                    }
                    (std::io::ErrorKind::NotFound, _) => "Couldn't find the note to move: it was renamed or is already gone.".to_string(),
                    _ => format!("Couldn't move the note: {e}"),
                };
                self.toast_long(ctx, said);
            }
            ctx.request_repaint();
        }
    }
}
