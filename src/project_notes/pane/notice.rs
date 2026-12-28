//! The notice row at the top of a note: what it has to say (a failed save, a note made
//! again), how that is laid out, and the back chevron on a phone.

use std::time::Duration;

use egui::{Align2, FontId, Id, Painter, Pos2, Rect, Sense, Ui, Vec2};

use crate::pane::PaneId;
use crate::project_notes::pane::{NoteAction, NotePane};
use crate::ui::icons;
use crate::ui::theme::Theme;

/// How long the notice row says a note's file was gone.
pub(super) const NOTICE_FOR: Duration = Duration::from_secs(5);

/// The back button's width on a phone.
const BACK_WIDTH: f32 = 44.0;

/// The size of the notice row's words.
const NOTICE_FONT: f32 = 12.5;
/// The size of the back chevron.
const CHEVRON_SIZE: f32 = 16.0;

/// From this many refused saves in a row on, the notice row says the text isn't saved yet.
const REFUSALS_SHOWN: u32 = 5;

/// What the notice row says (see [`NotePane::notice`]).
pub(super) enum Notice {
    /// A failed save (`Couldn't save: …`), or why the first read failed.
    Error(String),
    /// The file changes before every save: the text is not in it yet.
    Changing,
    /// The note's file was gone, so the save made it again.
    Recreated,
}

impl NotePane {
    /// What the notice row has to say now, if anything: a failed save or first read, saves
    /// refused over and over, or that the note's file was gone and was made again.
    pub(super) fn notice(&self) -> Option<Notice> {
        if let Some(error) = &self.error {
            Some(Notice::Error(if self.loaded { format!("Couldn't save: {error}") } else { error.clone() }))
        } else if self.refused >= REFUSALS_SHOWN {
            Some(Notice::Changing)
        } else if self.recreated_at.is_some_and(|at| at.elapsed() < NOTICE_FOR) {
            Some(Notice::Recreated)
        } else {
            None
        }
    }

    /// The notice row: the back chevron on a phone, then what [`notice`](Self::notice) says (a
    /// failed or refused save, a note made again). Returns a tapped back chevron.
    pub(super) fn paint_notice(&self, ui: &Ui, painter: &Painter, row: Rect, theme: &Theme, back: bool, pane: PaneId) -> Option<NoteAction> {
        let mut action = None;
        let mut x = row.left();
        if back {
            let hit = Rect::from_center_size(Pos2::new(x + BACK_WIDTH / 2.0, row.center().y), Vec2::new(BACK_WIDTH, BACK_WIDTH));
            let resp = ui.interact(hit, Id::new(("note-back", pane)), Sense::click());
            let color = if resp.hovered() { theme.text_bright } else { theme.text_dim };
            icons::icon_chevron_left(painter, Rect::from_center_size(hit.center(), Vec2::splat(CHEVRON_SIZE)), color);
            if resp.clicked() {
                action = Some(NoteAction::Back);
            }
            x += BACK_WIDTH;
        }
        let font = FontId::proportional(NOTICE_FONT);
        let at = Pos2::new(x, row.center().y);
        match self.notice() {
            None => {}
            Some(Notice::Error(text)) => {
                painter.text(at, Align2::LEFT_CENTER, text, font, theme.red);
            }
            Some(Notice::Changing) => {
                painter.text(at, Align2::LEFT_CENTER, "Not saved yet: the note keeps changing outside nex", font, theme.text_dim);
            }
            Some(Notice::Recreated) => {
                painter.text(at, Align2::LEFT_CENTER, "The note's file was gone: saved as a new note", font, theme.text_dim);
            }
        }
        action
    }
}
