//! A change of the file by someone else (an agent, another device) goes into the open text: the
//! caret and selection stay on their words, and undo and redo take back only what the user did.

use std::collections::{HashSet, VecDeque};

use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::undo::Snap;
use crate::project_notes::merge::{self, Clash, Line};

/// One such change, kept for the undo steps recorded before it: it is put into a step only when
/// that is restored.
pub(super) struct Outside {
    base: Vec<String>,
    /// The edit count when the text was last the file's.
    saved_at: u64,
    theirs: Vec<String>,
    /// The id each line of `theirs` has in the text it was put into.
    ids: Vec<u64>,
}

/// The changes some undo step still lacks, oldest first.
#[derive(Default)]
pub(super) struct Outsides {
    kept: VecDeque<Outside>,
    /// How many there have been: the number of the next one.
    pub(super) count: u64,
}

/// The words of a line, without what is around them.
pub(super) fn words_of(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

impl Outsides {
    /// A new load: no step is left to put any into.
    pub(super) fn clear(&mut self) {
        self.kept.clear();
    }

    /// The number of the oldest one kept.
    fn first(&self) -> u64 {
        self.count - self.kept.len() as u64
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.kept.len()
    }
}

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
        let (base, theirs) = (model::lines_of(base), model::lines_of(theirs));
        let mut merged = merge::merge(&base, &self.lines, &theirs, Clash::Both);
        // An empty last line with the caret on it is where I am about to type: it stays, or
        // that would join what was added at the end.
        let last_line = self.lines.len() - 1;
        let on_it = |p: Pos| p.line == last_line;
        if last_line > 0
            && self.lines[last_line].is_empty()
            && (on_it(self.caret) || self.anchor.is_some_and(on_it))
            && merged.last().is_none_or(|l| l.mine != Some(last_line))
        {
            merged.push(Line { text: String::new(), mine: Some(last_line), theirs: None });
        }
        let changed = !merged.iter().map(|l| &l.text).eq(&self.lines);
        let last = &mut self.last_id;
        let mut new_id = || {
            *last += 1;
            *last
        };
        let ids: Vec<u64> =
            if changed { merged.iter().map(|l| l.mine.map_or_else(&mut new_id, |i| self.ids[i])).collect() } else { self.ids.clone() };

        // Where each line of theirs is in the merged text.
        let mut at = vec![None; theirs.len()];
        for (k, line) in merged.iter().enumerate() {
            if let Some(j) = line.theirs {
                at[j] = Some(k);
            }
        }
        let their_ids = at.iter().map(|k| k.map_or_else(&mut new_id, |k| ids[k])).collect();

        let mut marks = Vec::new();
        let mut woven = Vec::new();
        for f in fresh {
            let Some(their) = theirs.get(f.line).filter(|l| line_hash(l) == f.hash) else { continue };
            let Some(k) = at[f.line] else { continue };
            marks.push(FreshLine { line: k, hash: line_hash(&merged[k].text), id: f.id });
            if merged[k].text != *their {
                woven.push((ids[k], their.clone()));
            }
        }

        if changed {
            self.put_merged(merged, ids);
        }
        self.record_outside(Outside { base, saved_at, theirs, ids: their_ids });
        self.set_fresh(&marks);
        self.mark_woven(woven);
    }

    /// Show `merged`, whose lines have `ids`, in place of the text.
    fn put_merged(&mut self, merged: Vec<Line>, ids: Vec<u64>) {
        let found = self.before_reload();
        self.hold_view(&merged, &ids);
        let place = |p: Pos| {
            let (line, col) = merge::place(&self.lines, &merged, p.line, p.col);
            Pos::new(line, col)
        };
        let caret = place(self.caret);
        let anchor = self.anchor.map(place).filter(|a| *a != caret);
        // The word a held finger took, which its drag goes on from.
        let word = self.touch.word.map(|(a, b)| (place(a), place(b)));
        (self.caret, self.anchor, self.touch.word) = (caret, anchor, word);
        self.lines = merged.into_iter().map(|l| l.text).collect();
        self.ids = ids;
        self.typing = false;
        self.edits += 1;
        self.pref_x = None;
        self.hover_line = None;
        self.fresh_reloaded();
        self.after_merge(found);
    }

    /// Keep `new` for the undo steps, which all lack it.
    fn record_outside(&mut self, new: Outside) {
        let count = self.outsides.count;
        let taken_in = self.undo.iter().chain(&self.redo).any(|s| s.outside == count);
        match self.outsides.kept.back_mut() {
            // No step came between the two: they are one change.
            Some(last) if !taken_in && last.theirs == new.base => (last.theirs, last.ids) = (new.theirs, new.ids),
            _ => {
                self.outsides.kept.push_back(new);
                self.outsides.count += 1;
            }
        }
        match self.undo.iter().chain(&self.redo).map(|s| s.outside).min() {
            None => self.outsides.kept.clear(),
            Some(has) => {
                let done = has.saturating_sub(self.outsides.first()) as usize;
                self.outsides.kept.drain(..done);
            }
        }
    }

    /// Whether the step `s` has a word that is neither on screen nor in the file as it was last
    /// seen.
    pub(super) fn holds_unseen(&self, s: &Snap) -> bool {
        fn words(lines: &[String]) -> HashSet<&str> {
            lines.iter().flat_map(|l| words_of(l)).collect()
        }
        let file = self.outsides.kept.back().map_or(&[][..], |o| &o.theirs);
        let seen = words(&self.lines);
        let filed = words(file);
        words(&s.lines).iter().any(|w| !seen.contains(w) && !filed.contains(w))
    }

    /// Put into the step `s` the changes that came after it was recorded; whether there were any.
    /// With `both` nothing of the step's is given up for theirs.
    pub(super) fn catch_up(&mut self, s: &mut Snap, both: bool) -> bool {
        let from = s.outside.saturating_sub(self.outsides.first()) as usize;
        let lacking = from.min(self.outsides.kept.len())..self.outsides.kept.len();
        let any = !lacking.is_empty();
        for o in self.outsides.kept.range(lacking) {
            // An undo step from before the last save undoes words that may have been changed
            // since: theirs is right then. A later one, and a redo step, holds typing the file
            // may not have: both stay.
            let clash = if !both && s.at <= o.saved_at { Clash::Theirs } else { Clash::Both };
            let mut merged = merge::merge(&o.base, &s.lines, &o.theirs, clash);
            // Undoing takes no word of theirs away: rather a line too many.
            if clash == Clash::Theirs && merge::lost_words(&s.lines, &o.theirs, &merged) {
                merged = merge::merge(&o.base, &s.lines, &o.theirs, Clash::Both);
            }
            let mut used: HashSet<u64> = merged.iter().filter_map(|l| l.mine.map(|i| s.ids[i])).collect();
            let mut id_of = |l: &Line| {
                if let Some(i) = l.mine {
                    return s.ids[i];
                }
                l.theirs.map(|j| o.ids[j]).filter(|id| used.insert(*id)).unwrap_or_else(|| {
                    self.last_id += 1;
                    self.last_id
                })
            };
            let ids = merged.iter().map(&mut id_of).collect();
            let place = |p: Pos| {
                let (line, col) = merge::place(&s.lines, &merged, p.line, p.col);
                Pos::new(line, col)
            };
            let caret = place(s.caret);
            (s.caret, s.anchor) = (caret, s.anchor.map(place).filter(|a| *a != caret));
            s.lines = merged.into_iter().map(|l| l.text).collect();
            s.ids = ids;
        }
        any
    }
}
