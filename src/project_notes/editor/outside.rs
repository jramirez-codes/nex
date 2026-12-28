//! A change someone else made to the note, taken into the text while it is open: merged with
//! what I typed since, the caret and the selection staying on their words.

use super::Editor;
use crate::project_notes::merge;
use nex_host::notes::FreshLine;

impl Editor {
    /// How many edits the text has had: with it the pane tells
    /// [`take_outside`](Self::take_outside) which text was last saved.
    pub fn edit_count(&self) -> u64 {
        self.edits
    }

    /// The file holds `theirs` now, changed by someone else from `base`, which this text was
    /// also made from: put both changes into one text (see [`merge`]). `saved_at` is the
    /// [`edit_count`](Self::edit_count) when the text was last the file's, and `fresh` the
    /// lines of `theirs` an agent changed, to highlight. Doesn't count as a change
    /// ([`take_changed`](Self::take_changed)); whether anything of mine is still to be saved
    /// shows by comparing the texts.
    pub fn take_outside(&mut self, base: &str, saved_at: u64, theirs: &str, fresh: &[FreshLine]) {
        let _ = saved_at;
        let merged = merge::merge_texts(base, &self.text(), theirs);
        self.set_text(&merged);
        self.set_fresh(fresh);
    }
}
