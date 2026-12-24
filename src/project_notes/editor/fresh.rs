//! The lines an agent changed that haven't been read yet: highlighted behind the text until
//! they have been on screen, in the focused pane, for as long as reading them takes. Which
//! ones they are comes from the note's index ([`Editor::set_fresh`]); the ones read here go
//! back there ([`Editor::take_read`]). Nothing of it is in the text.

use egui::{Painter, Pos2, Rect, Ui};
use nex_host::notes::FreshLine;

use crate::project_notes::editor::Editor;
use crate::ui::theme::Theme;

/// The highlighted lines, and what has been read of them.
#[derive(Default)]
pub(super) struct Fresh {}

impl Editor {
    /// Highlight `lines` of the text as it is now, in place of the ones highlighted before.
    pub fn set_fresh(&mut self, _lines: &[FreshLine]) {
        let _ = &self.fresh;
    }

    /// The lines read since the last call, for the note's index.
    pub fn take_read(&mut self) -> Vec<FreshLine> {
        Vec::new()
    }

    /// This frame of the reading of the highlighted lines (after it is laid out and scrolled).
    pub(super) fn follow_fresh(&mut self, _ui: &Ui, _rect: Rect, _focused: bool, _animate: bool) {}

    /// The highlights, to go under the text.
    pub(super) fn paint_fresh(&self, _p: &Painter, _origin: Pos2, _t: &Theme) {}
}
