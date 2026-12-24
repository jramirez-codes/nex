//! The dialog's state, and what its keys and clicks do. A pick only marks where the note would
//! go; Move or Enter moves it.

use std::collections::BTreeSet;

use egui::{Event, Id, ImeEvent, Key, Modifiers};
use nex_host::notes::{self, Identity};

use crate::app::App;
use crate::app::workspace::panes::note_move::Moving;
use crate::app::workspace::panes::note_move::lens::Lens;
use crate::app::workspace::panes::note_move::pick::Pick;
use crate::app::workspace::panes::note_move::view::{self, Did};
use crate::pane::PaneId;
use crate::project_notes::pane::Handover;
use crate::project_notes::store::Folder;
use crate::ui::overlays::sheet;
use crate::ui::theme::Theme;

/// The dialog's state.
pub(super) struct NoteMove {
    pub(super) folder: Folder,
    pub(super) file: String,
    pub(super) title: String,
    pub(super) identity: Identity,
    /// Where the note would go.
    pub(super) pick: Option<Pick>,
    /// The highlight on the pick.
    pub(super) lens: Lens,
    /// A key moved the pick: the list scrolls to show it.
    pub(super) reveal: bool,
    /// What is typed for a new folder.
    pub(super) name: String,
    /// Why the name typed can't be used.
    pub(super) error: Option<String>,
    pub(super) just_opened: bool,
    /// The note's panes with text not yet saved as the dialog opened: a save may change
    /// what the row said of the note.
    pub(super) unsaved: Vec<PaneId>,
    /// The field has the keyboard. Not at first on touch, where a phone's keyboard would
    /// cover the list.
    pub(super) typing: bool,
    /// An input method is composing a word in the field.
    pub(super) composing: bool,
}

impl NoteMove {
    /// Whether an input method composes a word once this frame's events are done.
    fn composes(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| {
            i.events.iter().fold(self.composing, |composing, event| match event {
                Event::Ime(ImeEvent::Preedit(text)) => !text.is_empty(),
                Event::Ime(ImeEvent::Commit(_) | ImeEvent::Disabled) => false,
                _ => composing,
            })
        })
    }
}

impl App {
    /// The dialog, if it is up.
    pub(in crate::app) fn note_move_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        if let Some(line) = self.note_move.say.take() {
            self.toast_long(ctx, line);
        }
        let Some(mut ask) = self.note_move.asking.take() else { return };
        let folders = self.note_folders(&ask.folder);
        let current = notes::split(&ask.file).0.to_string();
        let touch = self.chrome.soft_keyboard;
        let first = std::mem::replace(&mut ask.just_opened, false);
        let (enter, escape) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        ask.keep_offered(&folders, &current);
        // While an input method composes a word, the arrows are for its candidates.
        let composing = ask.composing || ask.composes(ctx);
        // Taken before the field is drawn, whose caret they would move.
        if !composing {
            let [down, up] = [Key::ArrowDown, Key::ArrowUp].map(|key| ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key)));
            if !first {
                (0..down).for_each(|_| ask.step(&folders, &current, true));
                (0..up).for_each(|_| ask.step(&folders, &current, false));
            }
        }
        ask.composing = ask.composes(ctx);
        let modal = sheet::show(ctx, Id::new("nex-note-move"), view::frame(ctx, theme, touch), view::WIDTH, None, |ui| {
            view::show(ui, theme, &mut ask, &folders, &current, touch)
        });
        // The click or key that opened the dialog doesn't also act in it.
        if first {
            self.note_move.asking = Some(ask);
            ctx.request_repaint();
            return;
        }
        if modal.inner == Did::Cancel || escape || modal.backdrop_response.clicked() {
            self.note_move.drop_typed();
            ctx.request_repaint();
            return;
        }
        let confirmed = enter || modal.inner == Did::Move;
        let Some(to) = confirmed.then(|| ask.confirm()).flatten() else {
            if confirmed {
                ctx.request_repaint();
            }
            self.note_move.asking = Some(ask);
            return;
        };
        self.note_move.drop_typed();
        let NoteMove { folder, file, identity, unsaved, .. } = ask;
        let handover = Handover::default();
        self.note_move.moving.push(Moving { folder, file, identity, to, panes: Vec::new(), saved: unsaved, handover, sent: None });
        self.note_move.ctx = Some(ctx.clone());
        self.advance_note_moves(ctx);
        ctx.request_repaint();
    }

    /// The folders to offer: the notes folder's top (empty), then every one the listing of
    /// `folder` has notes in, and those they are in.
    fn note_folders(&self, folder: &Folder) -> Vec<String> {
        let mut found = BTreeSet::new();
        for note in self.project_notes.notes(folder).unwrap_or_default() {
            let mut at = notes::split(&note.file).0;
            while !at.is_empty() {
                found.insert(at.to_string());
                at = notes::split(at).0;
            }
        }
        // Only those that moving there would reach: a name `clean_folder` changes or refuses
        // is another folder, or none.
        found.retain(|f| notes::clean_folder(f).is_ok_and(|clean| clean == *f));
        let mut folders: Vec<String> = found.into_iter().collect();
        folders.sort_by_key(|f| f.to_lowercase());
        folders.insert(0, String::new());
        folders
    }
}
