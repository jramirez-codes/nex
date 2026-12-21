//! Syntax colours for a note's fenced code blocks, from the Changes pane's highlighter
//! (`crate::git_diff::syntax`: syntect with two-face's syntaxes, coloured from the terminal
//! palette as the diff is). Each block's colours are kept, and made again only when that
//! block's language or text changes, never every frame.

use std::ops::Range;
use std::sync::Arc;

use egui::Color32;

use crate::ui::theme::Theme;

/// One line's coloured stretches: char ranges of the line, each with its colour. Chars in no
/// range keep the code's plain colour.
pub type LineColors = Vec<(Range<usize>, Color32)>;

/// The colours of the code blocks of one note, kept per block.
#[derive(Default)]
pub struct Highlights {}

impl Highlights {
    /// The colours of a code block in language `lang` (the word after its opening fence, as
    /// written: `rust`, `py`, `RS`), whose code lines are `lines` (fences left out): one
    /// entry per line. `None` when `lang` is empty or no grammar knows it: the block is plain
    /// monospace. Kept from the last call for the same `lang` and `lines`.
    pub fn colors(&mut self, lang: &str, lines: &[String], t: &Theme) -> Option<Arc<Vec<LineColors>>> {
        let _ = (lang, lines, t);
        None
    }

    /// A layout is done: forget the blocks it didn't ask for (edited or gone), so what is kept
    /// never outgrows the note.
    pub fn end_layout(&mut self) {}
}
