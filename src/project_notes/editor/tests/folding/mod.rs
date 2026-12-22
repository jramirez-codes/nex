//! Folding in the whole editor: `arrows` (clicking arrows and dots, and where they are), `caret` (the
//! caret and selections around a fold) and `edits` (folds while the text changes).

mod arrows;
mod caret;
mod edits;

use egui::{Pos2, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

const NOTE: &str = "# One\nalpha\n## Two\nbeta\n# Three\n- item\n  - child\n  - [ ] task\n- last";

fn open(text: &str, line: usize, col: usize) -> (Rig, Editor) {
    let (mut rig, mut e) = (Rig::new(), Editor::new(text));
    e.set_caret(line, col);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    (rig, e)
}

fn lay(e: &Editor) -> &Layout {
    e.layout().expect("laid out")
}

/// The lines that take room.
fn shown(e: &Editor) -> Vec<usize> {
    lay(e).lines.iter().enumerate().filter(|(_, v)| !v.hidden).map(|(i, _)| i).collect()
}

fn on_screen(e: &Editor, at: Pos2) -> Pos2 {
    at + Vec2::new(lay(e).left, -e.scroll.pos)
}

fn click_arrow(rig: &mut Rig, e: &mut Editor, line: usize) {
    let at = on_screen(e, lay(e).fold_arrow(line).expect("an arrow").center());
    rig.click(e, at);
}
