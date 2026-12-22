//! The floating control bar over a note being read.

use egui::{Id, Painter, Rect, Ui};

use crate::project_notes::editor::reading::{ReadCommand, ReadingState};

/// Draw the bar for `state` at the bottom of `area` (the note's page), and return what was
/// clicked. `play` is whether it has a play/pause button (on a phone the round keyboard
/// button is that).
pub fn show(ui: &Ui, painter: &Painter, area: Rect, id: Id, state: ReadingState, play: bool) -> Option<ReadCommand> {
    let _ = (ui, painter, area, id, state, play);
    None
}
