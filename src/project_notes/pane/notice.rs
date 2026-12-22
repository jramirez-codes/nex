//! The notice row at the top of a note: what it has to say (a conflict, a failed save, a
//! note made again), how that is laid out, and the back chevron on a phone.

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
/// The space between a conflict's words.
const CONFLICT_GAP: f32 = 10.0;

/// What the notice row says (see [`NotePane::notice`]).
pub(super) enum Notice {
    /// Changed outside nex while ours is unsaved: `Use theirs` / `Keep mine`.
    Conflict,
    /// A failed save (`Couldn't save: …`), or why the first read failed.
    Error(String),
    /// The note's file was gone, so the save made it again.
    Recreated,
}

/// What a tap in a conflicted notice row chose.
#[derive(Clone, Copy)]
pub(super) enum Choice {
    Theirs,
    Mine,
}

impl NotePane {
    /// What the notice row has to say now, if anything: a conflict (with its two choices), a
    /// failed save or first read, or that the note's file was gone and was made again.
    pub(super) fn notice(&self) -> Option<Notice> {
        if self.conflict.is_some() {
            Some(Notice::Conflict)
        } else if let Some(error) = &self.error {
            Some(Notice::Error(if self.loaded { format!("Couldn't save: {error}") } else { error.clone() }))
        } else if self.recreated_at.is_some_and(|at| at.elapsed() < NOTICE_FOR) {
            Some(Notice::Recreated)
        } else {
            None
        }
    }

    /// The notice row: the back chevron on a phone, then what [`notice`](Self::notice) says (a
    /// conflict with its two choices against the right edge, a failed save, a note made again).
    /// Returns a tapped back chevron and a tapped conflict choice.
    pub(super) fn paint_notice(
        &self,
        ui: &Ui,
        painter: &Painter,
        row: Rect,
        theme: &Theme,
        back: bool,
        pane: PaneId,
    ) -> (Option<NoteAction>, Option<Choice>) {
        let mut action = None;
        let mut choice = None;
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
        let width = |t: &str| painter.layout_no_wrap(t.to_owned(), font.clone(), theme.text_dim).size().x;
        match self.notice() {
            None => {}
            Some(Notice::Conflict) => {
                // `Changed outside nex ·  Use theirs  Keep mine`: the two choices at the right
                // edge, always whole; the label before them only where it fits.
                let (label, words) = ("Changed outside nex \u{b7}", [("Use theirs", Choice::Theirs), ("Keep mine", Choice::Mine)]);
                let slots = conflict_slots(x, row.right(), width(label), [width(words[0].0), width(words[1].0)]);
                if let Some(left) = slots.label {
                    painter.text(Pos2::new(left, row.center().y), Align2::LEFT_CENTER, label, font.clone(), theme.yellow);
                }
                for ((word, pick), (left, right)) in words.into_iter().zip(slots.choices) {
                    painter.text(Pos2::new(left, row.center().y), Align2::LEFT_CENTER, word, font.clone(), theme.accent);
                    let r = Rect::from_min_max(Pos2::new(left, row.top()), Pos2::new(right, row.bottom()));
                    let resp = ui.interact(r, Id::new(("note-conflict", pane, word)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        choice = Some(pick);
                    }
                }
            }
            Some(Notice::Error(text)) => {
                painter.text(at, Align2::LEFT_CENTER, text, font, theme.red);
            }
            Some(Notice::Recreated) => {
                painter.text(at, Align2::LEFT_CENTER, "The note's file was gone: saved as a new note", font, theme.text_dim);
            }
        }
        (action, choice)
    }
}

/// Where a conflict's words go in a notice row from `left` to `right` (see [`conflict_slots`]).
#[derive(Debug, PartialEq)]
pub(super) struct ConflictSlots {
    /// The label's left edge; `None` when there's no room for it.
    pub(super) label: Option<f32>,
    /// `Use theirs` and `Keep mine`: each one's left and right edge.
    pub(super) choices: [(f32, f32); 2],
}

/// Lay a conflict's words out in a row from `left` to `right`: the two choices (`widths`)
/// against the right edge, whole whatever the width (neither may be cut off: each keeps
/// someone's text), and the label (`label_w` wide) just before them only when it fits.
pub(super) fn conflict_slots(left: f32, right: f32, label_w: f32, widths: [f32; 2]) -> ConflictSlots {
    let mine = (right - widths[1], right);
    let theirs = (mine.0 - CONFLICT_GAP - widths[0], mine.0 - CONFLICT_GAP);
    let label_left = theirs.0 - CONFLICT_GAP - label_w;
    ConflictSlots { label: (label_left >= left).then_some(label_left), choices: [theirs, mine] }
}
