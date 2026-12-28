//! A change of the file by someone else (an agent, another device) goes into the open text: the
//! caret and selection stay on their words, and undo and redo take back only what the user did.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::copies::{Beyond, Taken, words_of};
use crate::project_notes::editor::input::mouse::Drag;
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
    /// The copies of words these changes took out of the file. No step is kept for their sake.
    taken: Taken,
}

/// The lines one press of undo or redo merges, over all the steps it goes through, before it
/// takes a shortcut: a step's remaining changes are then put in as one, keeping both sides, and
/// no further step is tried. (Each line of what it looks past counts a fiftieth.)
const CEILING: usize = 100_000;

/// Of how many changes a step's text is remembered, for the steps after it.
const REMEMBERED: usize = 8;

/// What one press of undo or redo has found out on its way through the steps.
#[derive(Default)]
pub(super) struct Press {
    /// Before the change of a number: the text of a step that came out as the text on screen,
    /// and when that step was recorded. A step with the same text there comes out so too.
    known: HashMap<u64, (u64, Vec<String>)>,
    /// The same for the step being brought up, until it is known how it comes out.
    tried: Vec<(u64, Vec<String>)>,
    at: u64,
    merged: usize,
}

impl Press {
    /// The step last brought up came out as the text on screen.
    pub(super) fn equal(&mut self) {
        for (number, lines) in self.tried.drain(..) {
            self.known.insert(number, (self.at, lines));
        }
    }

    /// No more steps are to be tried.
    pub(super) fn spent(&self) -> bool {
        self.merged >= CEILING
    }
}

/// How a step came up to the changes it lacked.
#[derive(PartialEq)]
pub(super) enum Caught {
    /// It lacked none.
    Current,
    /// It comes out as the text on screen, as another did.
    Equal,
    Changed,
}

impl Outsides {
    /// A new load: no step is left to put any into.
    pub(super) fn clear(&mut self) {
        self.kept.clear();
        self.taken.clear();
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
        keep_empty_last(&self.lines, [Some(self.caret), self.anchor], &mut merged);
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
        // A held button or finger selects on once it moves again.
        self.touch.rebase = matches!(self.drag, Drag::Text | Drag::Held);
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
            Some(last) if !taken_in && last.theirs == new.base => {
                self.outsides.taken.note(count - 1, &new.base, &new.theirs);
                (last.theirs, last.ids) = (new.theirs, new.ids);
            }
            _ => {
                self.outsides.taken.note(count, &new.base, &new.theirs);
                self.outsides.kept.push_back(new);
                self.outsides.count += 1;
            }
        }
        match self.undo.iter().chain(&self.redo).map(|s| s.outside).min() {
            None => {
                self.outsides.kept.clear();
                self.outsides.taken.clear();
            }
            Some(has) => {
                let done = has.saturating_sub(self.outsides.first()) as usize;
                if done > 0 {
                    self.outsides.kept.drain(..done);
                    self.outsides.taken.forget_before(self.outsides.first());
                }
            }
        }
    }

    /// The lines of the step `s` with a copy of a word that would be lost with them: neither the
    /// screen nor `kept` has as many of it, but for those the changes the step lacks took out or
    /// put in. (Where a line put in is one of the step's, with more or less to it, only the words
    /// it lacks can be lost.)
    pub(super) fn only_copies<'a>(&self, s: &'a Snap, kept: Option<&[String]>) -> Vec<&'a String> {
        let mut beyond = Beyond::of(&s.lines, &self.lines);
        let words = beyond.lines.iter().flat_map(|l| words_of(l));
        let mut lost: HashMap<&str, i64> = words.map(|w| (w, beyond.copies(w))).collect();
        if let Some(kept) = kept.filter(|_| !lost.is_empty()) {
            beyond = Beyond::of(&s.lines, kept);
            lost.iter_mut().for_each(|(w, n)| *n = beyond.copies(w).min(*n));
        }
        lost.retain(|w, n| {
            *n -= self.outsides.taken.since(s.outside, w);
            *n > 0
        });
        if lost.is_empty() {
            return Vec::new();
        }
        // The first lines that have them all.
        let mut only = Vec::new();
        for (line, words) in beyond.gone() {
            if lost.is_empty() {
                break;
            }
            if words.iter().any(|w| lost.contains_key(w)) {
                only.push(line);
                words.iter().for_each(|w| _ = lost.get_mut(w).map(|n| *n -= 1));
                lost.retain(|_, n| *n > 0);
            }
        }
        only
    }

    /// Whether `text`, made from the step `s`, has a word that `than` lacks, and more copies of it
    /// than the changes the step lacked left.
    pub(super) fn brings_back(&self, s: &Snap, text: &[String], than: &[String]) -> bool {
        let gone = Beyond::of(&s.lines, text);
        let has: HashSet<&str> = than.iter().flat_map(|l| words_of(l)).collect();
        let taken = |w: &str| self.outsides.taken.since(s.outside, w);
        Beyond::of(text, than).words().any(|(w, _)| !has.contains(w) && taken(w) > gone.copies(w).max(0))
    }

    /// Put at the end of `s` the lines of `from` it would lose words of mine without.
    pub(super) fn keep_copies(&mut self, from: &Snap, s: &mut Snap) {
        for line in self.only_copies(from, Some(&s.lines)) {
            self.last_id += 1;
            s.ids.push(self.last_id);
            s.lines.push(line.clone());
        }
    }

    /// Put into the step `s` the changes that came after it was recorded. With `both` nothing of
    /// the step's is given up for theirs; with `known` what `press` found out before stands.
    pub(super) fn catch_up(&mut self, s: &mut Snap, both: bool, known: bool, press: &mut Press) -> Caught {
        let first = self.outsides.first();
        let kept = std::mem::take(&mut self.outsides.kept);
        let from = (s.outside.saturating_sub(first) as usize).min(kept.len());
        press.tried.clear();
        press.at = s.at;
        let mut caught = if from == kept.len() { Caught::Current } else { Caught::Changed };
        for i in from..kept.len() {
            let number = first + i as u64;
            let same = |(at, lines): &(u64, Vec<String>)| {
                // The same text, and the same side to take in every change still to come.
                *lines == s.lines && (both || kept.range(i..).all(|o| (*at <= o.saved_at) == (s.at <= o.saved_at)))
            };
            if known && press.known.get(&number).is_some_and(same) {
                caught = Caught::Equal;
                break;
            }
            let o = &kept[i];
            if press.spent() && i + 1 < kept.len() {
                let last = &kept[kept.len() - 1];
                press.merged += self.merge_into(s, &o.base, &last.theirs, &last.ids, Clash::Both);
                break;
            }
            // (The next step down meets this one a change or two along.)
            if press.tried.len() < REMEMBERED {
                press.tried.push((number, s.lines.clone()));
            }
            // An undo step from before the last save undoes words that may have been changed
            // since: theirs is right then. A later one, and a redo step, holds typing the file
            // may not have: both stay.
            let clash = if !both && s.at <= o.saved_at { Clash::Theirs } else { Clash::Both };
            press.merged += self.merge_into(s, &o.base, &o.theirs, &o.ids, clash);
        }
        self.outsides.kept = kept;
        caught
    }

    /// Put the change from `base` to `theirs`, whose lines have `their_ids`, into the step `s`;
    /// the work it was, in lines.
    fn merge_into(&mut self, s: &mut Snap, base: &[String], theirs: &[String], their_ids: &[u64], clash: Clash) -> usize {
        let Some([was, here, new]) = windows(base, &s.lines, theirs) else { return s.lines.len() / 50 };
        let (head, end, their_head) = (here.start, here.end, new.start);
        let (was, mine, new) = (&base[was], &s.lines[here], &theirs[new]);
        let mut merged = merge::merge(was, mine, new, clash);
        // Undoing takes no word of theirs away: rather a line too many.
        if clash == Clash::Theirs && merge::lost_words(mine, new, &merged) {
            merged = merge::merge(was, mine, new, Clash::Both);
        }
        if end == s.lines.len() {
            let here = |p: Pos| Some(Pos::new(p.line.checked_sub(head)?, p.col));
            keep_empty_last(mine, [here(s.caret), s.anchor.and_then(here)], &mut merged);
        }
        let place = |p: Pos| {
            if p.line < head {
                p
            } else if p.line >= end {
                Pos::new(p.line - mine.len() + merged.len(), p.col)
            } else {
                let (line, col) = merge::place(mine, &merged, p.line - head, p.col);
                Pos::new(head + line, col)
            }
        };
        let caret = place(s.caret);
        let anchor = s.anchor.map(place).filter(|a| *a != caret);
        // A line of theirs takes its id, unless a line here has it already.
        let added = merged.iter().any(|l| l.mine.is_none());
        let mut used: HashSet<u64> = HashSet::new();
        if added {
            used.extend(s.ids[..head].iter().chain(&s.ids[end..]));
            used.extend(merged.iter().filter_map(|l| l.mine.map(|i| s.ids[head + i])));
        }
        let ids: Vec<u64> = merged
            .iter()
            .map(|l| match l.mine {
                Some(i) => s.ids[head + i],
                None => l.theirs.map(|j| their_ids[their_head + j]).filter(|id| used.insert(*id)).unwrap_or_else(|| {
                    self.last_id += 1;
                    self.last_id
                }),
            })
            .collect();
        let work = mine.len() + s.lines.len() / 50;
        (s.caret, s.anchor) = (caret, anchor);
        s.ids.splice(head..end, ids);
        s.lines.splice(head..end, merged.into_iter().map(|l| l.text));
        work
    }
}

/// An empty last line of `mine` with the caret or the selection's end (`at`) on it is where I am
/// about to type: it stays in `merged`, or that would join what was added at the end.
fn keep_empty_last(mine: &[String], at: [Option<Pos>; 2], merged: &mut Vec<Line>) {
    let Some(last) = mine.len().checked_sub(1) else { return };
    if last > 0 && mine[last].is_empty() && at.iter().flatten().any(|p| p.line == last) && merged.last().is_none_or(|l| l.mine != Some(last)) {
        merged.push(Line { text: String::new(), mine: Some(last), theirs: None });
    }
}

/// The lines of the three texts that have to be merged: the rest are the step's own. None if
/// theirs changed nothing. If the step (`mine`) has the two lines before the change and the
/// two after it (see `find`), only what is from the one pair to the other is merged, whatever
/// else the step lacks; if not, all from the first difference of either side to the last. A
/// window of `base` ends where the text does, or in a line with text, so that the merge sees no
/// newline at its end that the texts don't have.
fn windows(base: &[String], mine: &[String], theirs: &[String]) -> Option<[Range<usize>; 3]> {
    if base == theirs {
        return None;
    }
    // How many lines two texts share at the start, and then at the end.
    let ends = |a: &[String], b: &[String]| {
        let head = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        (head, a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(a, b)| a == b).count())
    };
    let ((my_head, my_tail), (their_head, their_tail)) = (ends(base, mine), ends(base, theirs));
    // The end of a window of `base` that leaves at most `tail` lines out.
    let end = |tail: usize| {
        let mut end = base.len() - tail.saturating_sub(2);
        while end < base.len() && base[end - 1].is_empty() {
            end += 1;
        }
        end
    };
    // The line of another text as far from its end as `at` is from the end of `base`.
    let from_end = |len: usize, at: usize| len - (base.len() - at);
    let (from, to) = (their_head.saturating_sub(2), end(their_tail));
    // Where the line `i` of `base` is in `mine`: at the same place in the lines they share at
    // either end, or anywhere if it is written once in each.
    let find = |i: usize| {
        if i < my_head {
            return Some(i);
        }
        if i >= base.len() - my_tail {
            return Some(from_end(mine.len(), i));
        }
        let line = &base[i];
        let mut there = mine.iter().enumerate().filter(|(_, l)| *l == line);
        let found = there.next()?.0;
        (!line.is_empty() && there.next().is_none() && base.iter().filter(|l| *l == line).count() == 1).then_some(found)
    };
    // Whether the window of `mine` is that of `base` but for one run of text some of its lines
    // lack (the step is from before it was typed). Anything else may reach beyond the window,
    // so that a merge of the window alone wouldn't see it.
    let only_lacks = |from: usize, start: usize, len: usize| {
        base[from..from + len].iter().zip(&mine[start..start + len]).filter(|(a, b)| a != b).all(|(a, b)| {
            let head = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
            let tail = a.chars().rev().zip(b.chars().rev()).take_while(|(a, b)| a == b).count();
            !b.is_empty() && a.len() > b.len() && head + tail >= b.chars().count()
        })
    };
    // Where the two lines of `base` from `i` on are, if together.
    let pair = |i: usize| find(i).filter(|p| i + 1 < base.len() && find(i + 1) == Some(p + 1));
    let start = if from == 0 { Some(0) } else { pair(from) };
    let stop = if to == base.len() { (my_tail >= 2).then_some(mine.len()) } else { to.checked_sub(2).and_then(pair).map(|p| p + 2) };
    Some(match (start, stop) {
        (Some(start), Some(stop)) if start + (to - from) == stop && only_lacks(from, start, to - from) => {
            [from..to, start..stop, from..from_end(theirs.len(), to)]
        }
        _ => {
            let head = my_head.min(their_head).saturating_sub(2);
            let to = end(my_tail.min(their_tail));
            [head..to, head..from_end(mine.len(), to), head..from_end(theirs.len(), to)]
        }
    })
}
