//! The whole editor: its keys and edits, and frames of it through a real egui context (`rig`; start
//! there). By feature: `editing` (typing, undo, lists), `caret` (moving it), `pointer` (clicks,
//! drags and fingers), `syntax` (what raw syntax shows), `look` (sizes and places), `code_blocks`,
//! `folding/`, `fresh/` (the lines an agent changed), `keys/` (find, formatting, moving lines),
//! `links`, `zoom`, `tables/`, and `rules/` (what holds whatever is done to a note, over random
//! edits).

mod caret;
mod closing_fences;
mod code_blocks;
mod editing;
mod folding;
mod fresh;
mod keys;
mod link_gestures;
mod links;
mod look;
mod pointer;
mod rig;
mod rules;
mod syntax;
mod tables;
mod zoom;

pub(super) use rig::Rig;

use egui::Modifiers;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::view::Layout;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };
/// The editor's command key (undo, select all, Home/End of the note): Ctrl, Cmd on macOS.
pub(super) const CTRL: Modifiers = match crate::platform::SHORTCUTS {
    crate::platform::ShortcutStyle::Ctrl => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    crate::platform::ShortcutStyle::Cmd => Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE },
};

fn typed(e: &mut Editor, text: &str) {
    for c in text.chars() {
        e.insert_text(&c.to_string());
    }
}

fn layout_of(e: &Editor) -> &Layout {
    &e.view.as_ref().expect("laid out").1
}

/// A laid-out editor on `text`, its caret on `line`, after two frames.
fn laid_out(rig: &mut Rig, text: &str, line: usize) -> (Editor, Vec<String>) {
    let mut e = Editor::new(text);
    e.set_caret(line, 0);
    rig.frame(&mut e, vec![]);
    let shown = rig.frame(&mut e, vec![]);
    (e, shown)
}

/// Each line's place: its top, height and text's x.
fn places(e: &Editor) -> Vec<(f32, f32, f32)> {
    layout_of(e).lines.iter().map(|v| (v.top, v.height, v.x)).collect()
}

/// A note with one of each: a heading, bold text and a task.
const NOTE: &str = "# Title\n\nSome **bold** text\n- [ ] task";
