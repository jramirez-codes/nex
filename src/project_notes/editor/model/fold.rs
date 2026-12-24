//! Folding, as in Obsidian: a heading folds what follows it up to the next heading of its level
//! or higher, a list item what is indented under it. [`Folds`] keeps which lines are folded
//! while the text changes around them.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::Range;

use crate::project_notes::editor::model::{self, LineKind};

/// The lines folding `line` would hide, or `None` when it has nothing to fold.
pub fn fold_range(lines: &[String], kinds: &[LineKind], line: usize) -> Option<Range<usize>> {
    let kind = *kinds.get(line)?;
    let start = line + 1;
    let end = match kind {
        LineKind::Heading(n) => (start..lines.len()).find(|&i| ends_section(kinds[i], n)).unwrap_or(lines.len()),
        k if k.is_list() => {
            let indent = indent_of(&lines[line]);
            let (mut i, mut end) = (start, start);
            while i < lines.len() {
                if kinds[i] == LineKind::Blank {
                    i += 1;
                } else if indent_of(&lines[i]) > indent {
                    // A fenced block or table comes whole, however its later lines are indented.
                    i = if matches!(kinds[i], LineKind::Fence | LineKind::TableHead) { model::block(kinds, i).end } else { i + 1 };
                    end = i;
                } else {
                    break;
                }
            }
            end
        }
        _ => return None,
    };
    let range = start..end;
    range.clone().any(|i| kinds[i] != LineKind::Blank).then_some(range)
}

/// Whether `line` has something to fold (what [`fold_range`] answers, without finding the end).
pub fn foldable(lines: &[String], kinds: &[LineKind], line: usize) -> bool {
    let Some(&kind) = kinds.get(line) else {
        return false;
    };
    if !matches!(kind, LineKind::Heading(_)) && !kind.is_list() {
        return false;
    }
    let Some(next) = (line + 1..lines.len()).find(|&i| kinds[i] != LineKind::Blank) else {
        return false;
    };
    match kind {
        LineKind::Heading(n) => !ends_section(kinds[next], n),
        _ => indent_of(&lines[next]) > indent_of(&lines[line]),
    }
}

/// Whether a line of `kind` ends the section under a heading of `level`.
fn ends_section(kind: LineKind, level: u8) -> bool {
    matches!(kind, LineKind::Heading(m) if m <= level)
}

/// The width of a line's leading white space, a tab counting as 4.
pub fn indent_of(line: &str) -> usize {
    line.chars()
        .map_while(|c| match c {
            ' ' => Some(1),
            '\t' => Some(4),
            _ => None,
        })
        .sum()
}

/// The folded lines of a note.
#[derive(Default)]
pub struct Folds {
    /// The folded headings and items.
    at: BTreeSet<usize>,
    /// The text `at` counts its lines in, with its lines' kinds and ids, kept while anything is
    /// folded, and its edit count.
    lines: Vec<String>,
    kinds: Vec<LineKind>,
    ids: Vec<u64>,
    edits: u64,
    /// The lines (by id) in sight only because the fold over them can't fold for now: its own
    /// line is code until a fence above it is closed.
    lent: HashSet<u64>,
    /// Counts the changes to what is folded, so a layout knows if it still fits.
    rev: u64,
}

impl Folds {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.at.contains(&line)
    }

    /// Fold `line`, or unfold it; nothing when it has nothing to fold. `edits` is the text's
    /// edit count and `ids` its lines' (see [`sync`](Self::sync)).
    pub fn toggle(&mut self, lines: &[String], kinds: &[LineKind], ids: &[u64], edits: u64, line: usize) {
        if !self.at.remove(&line) {
            if !foldable(lines, kinds, line) {
                return;
            }
            self.at.insert(line);
        }
        self.changed();
        self.keep(lines, kinds, ids, edits);
    }

    /// Follow the text to `edits`: a fold stays with its line (the one with its id) and goes when
    /// that was deleted or has nothing to fold any more. A line that only became code (a fence was
    /// typed above it, and not closed yet) keeps its fold for when it no longer is. A fold that
    /// would now hide a line that was in sight opens instead.
    pub fn sync(&mut self, lines: &[String], kinds: &[LineKind], ids: &[u64], edits: u64) {
        debug_assert_eq!(lines.len(), ids.len());
        if self.at.is_empty() || edits == self.edits {
            return;
        }
        let was: HashMap<u64, usize> = self.ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let same = |now: usize, old: usize| lines[now] == self.lines[old];
        let mut now = Folds { rev: self.rev, ..Folds::default() };
        // What the folds that can't fold for now hid.
        let mut waiting: Option<HashSet<usize>> = None;
        for (i, id) in ids.iter().enumerate() {
            let Some(&old) = was.get(id).filter(|old| self.at.contains(old)) else { continue };
            let folds = foldable(lines, kinds, i);
            if folds || same(i, old) && kinds[i] == LineKind::Code {
                now.at.insert(i);
                if !folds {
                    waiting.get_or_insert_default().extend(fold_range(&self.lines, &self.kinds, old).into_iter().flatten());
                }
            }
        }
        let was_hidden = self.hidden(&self.lines, &self.kinds);
        // Which lines a fold hid, or would have.
        let covered = |i: usize| was.get(&ids[i]).map(|&old| was_hidden[old] || self.lent.contains(&ids[i]) && same(i, old));
        let in_sight: Vec<usize> = (0..lines.len()).filter(|&i| covered(i) == Some(false)).collect();
        while !now.at.is_empty() {
            let hidden = now.hidden(lines, kinds);
            let Some(&line) = in_sight.iter().find(|i| hidden[**i]) else { break };
            now.show(lines, kinds, line);
        }
        if let Some(theirs) = waiting {
            let hidden = now.hidden(lines, kinds);
            now.lent = (0..lines.len())
                .filter(|&i| !hidden[i] && covered(i) == Some(true) && (self.lent.contains(&ids[i]) || theirs.contains(&was[&ids[i]])))
                .map(|i| ids[i])
                .collect();
        }
        self.lent = now.lent;
        if now.at != self.at {
            self.at = now.at;
            self.changed();
        }
        self.keep(lines, kinds, ids, edits);
    }

    /// Unfold whatever hides `line`.
    pub fn show(&mut self, lines: &[String], kinds: &[LineKind], line: usize) {
        if self.at.is_empty() {
            return;
        }
        let before = self.at.len();
        self.at.retain(|&f| !fold_range(lines, kinds, f).is_some_and(|r| r.contains(&line)));
        if self.at.len() != before {
            self.changed();
            if self.at.is_empty() {
                self.forget();
            }
        }
    }

    /// Which lines are hidden, by line.
    pub fn hidden(&self, lines: &[String], kinds: &[LineKind]) -> Vec<bool> {
        let mut hidden = vec![false; lines.len()];
        // Folds come in order, so a nested one is inside what its parent already marked.
        for &f in &self.at {
            if let Some(range) = fold_range(lines, kinds, f) {
                hidden[range].fill(true);
            }
        }
        hidden
    }

    fn forget(&mut self) {
        self.lines.clear();
        self.kinds.clear();
        self.ids.clear();
        self.lent.clear();
    }

    fn changed(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Remember the text the folds count their lines in; nothing while there are none.
    fn keep(&mut self, lines: &[String], kinds: &[LineKind], ids: &[u64], edits: u64) {
        if self.at.is_empty() {
            self.forget();
        } else {
            self.lines = lines.to_vec();
            self.kinds = kinds.to_vec();
            self.ids = ids.to_vec();
            self.edits = edits;
        }
    }
}

/// The ids of the lines of `new`, a text that replaced `old` as a whole (it changed on disk):
/// a line both have keeps its id, and so does one changed in place. `next` gives new ones.
pub fn carry_ids(old: &[String], ids: &[u64], new: &[String], next: &mut u64) -> Vec<u64> {
    // The lines the two share at the start and, apart from those, at the end.
    let p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let s = old[p..].iter().rev().zip(new[p..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (olds, news) = (p..old.len() - s, p..new.len() - s);
    let mut from: Vec<Option<usize>> = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    // Between those, the lines there is one of, wherever they went...
    let count = |lines: &[String]| {
        lines.iter().fold(HashMap::new(), |mut n: HashMap<String, usize>, l| {
            *n.entry(l.clone()).or_default() += 1;
            n
        })
    };
    let (in_old, in_new) = (count(&old[olds.clone()]), count(&new[news.clone()]));
    let at: HashMap<&str, usize> = olds.clone().map(|i| (old[i].as_str(), i)).collect();
    for i in news.clone().filter(|i| in_new[&new[*i]] == 1 && in_old.get(&new[*i]) == Some(&1)) {
        let o = at[new[i].as_str()];
        (from[i], taken[o]) = (Some(o), true);
    }
    // ...then the ones beside those, down and up...
    let beside = |from: &mut Vec<Option<usize>>, taken: &mut Vec<bool>, i: usize, o: Option<usize>| {
        if let Some(o) = o.filter(|o| from[i].is_none() && olds.contains(o) && !taken[*o] && old[*o] == new[i]) {
            (from[i], taken[o]) = (Some(o), true);
        }
    };
    for i in news.clone() {
        let o = if i == p { Some(p) } else { from[i - 1].map(|o| o + 1) };
        beside(&mut from, &mut taken, i, o);
    }
    for i in news.clone().rev() {
        let o = if i + 1 == news.end { olds.end.checked_sub(1) } else { from[i + 1].and_then(|o| o.checked_sub(1)) };
        beside(&mut from, &mut taken, i, o);
    }
    // ...then any other with the same text.
    let mut left: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for i in olds.clone().filter(|i| !taken[*i] && !old[*i].trim().is_empty()) {
        left.entry(&old[i]).or_default().push_back(i);
    }
    for i in news.clone().filter(|i| from[*i].is_none()).collect::<Vec<_>>() {
        if let Some(o) = left.get_mut(new[i].as_str()).and_then(VecDeque::pop_front) {
            (from[i], taken[o]) = (Some(o), true);
        }
    }
    if olds.len() == news.len() {
        for i in news.clone().filter(|i| from[*i].is_none() && !taken[*i]).collect::<Vec<_>>() {
            from[i] = Some(i);
        }
    }
    let middle = from[news].iter().map(|f| {
        f.map_or_else(
            || {
                *next += 1;
                *next
            },
            |i| ids[i],
        )
    });
    ids[..p].iter().copied().chain(middle).chain(ids[old.len() - s..].iter().copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_notes::editor::model::{classify, lines_of};

    fn doc(text: &str) -> (Vec<String>, Vec<LineKind>) {
        let lines = lines_of(text);
        let kinds = classify(&lines);
        (lines, kinds)
    }

    fn numbered(lines: &[String]) -> Vec<u64> {
        (1..=lines.len() as u64).collect()
    }

    fn range(text: &str, line: usize) -> Option<Range<usize>> {
        let (lines, kinds) = doc(text);
        fold_range(&lines, &kinds, line)
    }

    /// Fold `at` in `before`, then follow the text to `after`; returns the folded lines.
    fn synced(before: &str, at: usize, after: &str) -> Vec<usize> {
        let mut folds = Folds::default();
        let (lines, kinds) = doc(before);
        let ids = numbered(&lines);
        folds.toggle(&lines, &kinds, &ids, 1, at);
        assert!(folds.is_folded(at));
        let (new, kinds) = doc(after);
        let ids = carry_ids(&lines, &ids, &new, &mut 100);
        folds.sync(&new, &kinds, &ids, 2);
        folds.at.iter().copied().collect()
    }

    #[test]
    fn a_heading_folds_to_the_next_of_its_level_or_higher() {
        let text = "## a\ntext\n### deeper\nmore\n## b\nx\n# c\nlast\n";
        assert_eq!(range(text, 0), Some(1..4));
        assert_eq!(range(text, 2), Some(3..4));
        assert_eq!(range(text, 4), Some(5..6));
        assert_eq!(range(text, 6), Some(7..9));
        assert_eq!(range(text, 1), None);
        assert_eq!(range(text, 99), None);
    }

    #[test]
    fn a_heading_with_nothing_under_it_folds_nothing() {
        assert_eq!(range("# a\n# b", 0), None);
        assert_eq!(range("# a\n\n  \n# b", 0), None);
        assert_eq!(range("# a\n\n", 0), None);
    }

    #[test]
    fn a_hash_in_code_does_not_end_a_heading() {
        assert_eq!(range("# a\n```\n# x\n```\ny\n# b", 0), Some(1..5));
    }

    #[test]
    fn an_item_folds_what_is_indented_under_it() {
        for text in ["- a\n  - b\n    - c\n- d", "1. a\n    - b\n        - c\n2. d"] {
            assert_eq!(range(text, 0), Some(1..3));
            assert_eq!(range(text, 1), Some(2..3));
            assert_eq!(range(text, 2), None);
            assert_eq!(range(text, 3), None);
        }
        assert_eq!(range("- a\n- b", 0), None);
    }

    #[test]
    fn blank_lines_are_inside_an_item_only_between_its_children() {
        assert_eq!(range("- a\n  b\n\n  c\n\n- d", 0), Some(1..4));
        assert_eq!(range("- a\n\n- d", 0), None);
    }

    #[test]
    fn an_indented_code_block_comes_whole() {
        assert_eq!(range("- a\n  ```\ncode\n\n  ```\n- b", 0), Some(1..5));
    }

    #[test]
    fn an_indented_table_comes_whole() {
        let text = "- a\n  | x |\n|---|\n| y |\n- b";
        assert_eq!(range(text, 0), Some(1..4));
        let (lines, kinds) = doc(text);
        for line in 0..=lines.len() {
            assert_eq!(foldable(&lines, &kinds, line), fold_range(&lines, &kinds, line).is_some(), "line {line}");
        }
    }

    #[test]
    fn foldable_agrees_with_fold_range() {
        let (lines, kinds) = doc("# a\n\ntext\n## b\n## c\n- [ ] d\n\n\te\n- f\n  ```\n# g\n  ```\n> q\n---\n### h\n\n# i\n- j\n\n");
        for line in 0..=lines.len() {
            assert_eq!(foldable(&lines, &kinds, line), fold_range(&lines, &kinds, line).is_some(), "line {line}");
        }
    }

    #[test]
    fn a_fold_follows_lines_inserted_and_deleted_around_it() {
        let text = "x\n# a\nb";
        assert_eq!(synced(text, 1, "new\nx\n# a\nb"), [2]);
        assert_eq!(synced(text, 1, "# a\nb"), [0]);
        assert_eq!(synced(text, 1, "x\n# a\nb\nc"), [1]);
    }

    #[test]
    fn a_fold_stays_when_its_line_is_edited_in_place() {
        assert_eq!(synced("x\n# a\nb", 1, "x\n# ab\nb"), [1]);
    }

    #[test]
    fn a_fold_goes_with_its_line_or_its_children() {
        assert!(synced("x\n# a\nb", 1, "x\nb").is_empty());
        assert!(synced("- a\n  b\n- c", 0, "- a\n- c").is_empty());
    }

    #[test]
    fn a_deleted_fold_is_not_handed_to_what_follows() {
        assert!(synced("# a\nb\n# c\nd", 0, "# c\nd").is_empty());
        assert!(synced("- a\n  - k\n- c\n  - m", 0, "- c\n  - m").is_empty());
        assert!(synced("# a\n## b\nc", 0, "## b\nc").is_empty(), "only the heading's line");
    }

    #[test]
    fn a_fold_follows_a_note_changed_in_several_places_on_disk() {
        assert_eq!(synced("x\n# a\nb\ny", 1, "new\nx\n# a\nb\nz"), [2]);
        assert_eq!(synced("x\n# a\nb\n# c\nd", 1, "# c\nd\nx2\n# a\nb"), [3], "moved");
        // Of two lines alike, the one beside a line there is one of.
        assert_eq!(synced("u\n---\n## a\n---\n# b\nx", 2, "u\n# n\n## a\n---\n# b"), [2]);
        // What ended the section went: the lines after it stay in sight.
        assert!(synced("x\n# a\nb\n# c\nd\ny", 1, "x\n# a\nb\nd\ny2").is_empty());
    }

    #[test]
    fn a_fold_comes_back_to_its_line_after_an_undo() {
        let (before, before_kinds) = doc("# a\nb");
        let (after, after_kinds) = doc("new\n# a\nb");
        let mut folds = Folds::default();
        folds.toggle(&before, &before_kinds, &[1, 2], 1, 0);
        folds.sync(&after, &after_kinds, &[3, 1, 2], 2);
        assert!(folds.is_folded(1));
        folds.sync(&before, &before_kinds, &[1, 2], 3);
        assert!(folds.is_folded(0));
    }

    #[test]
    fn showing_a_line_opens_every_fold_around_it() {
        let (lines, kinds) = doc("# a\n## b\nc\n# d\ne");
        let mut folds = Folds::default();
        for line in [0, 1, 3] {
            folds.toggle(&lines, &kinds, &numbered(&lines), 1, line);
        }
        assert_eq!(folds.hidden(&lines, &kinds), [false, true, true, false, true]);
        folds.show(&lines, &kinds, 2);
        assert!(!folds.is_folded(0) && !folds.is_folded(1));
        assert!(folds.is_folded(3));
    }

    #[test]
    fn the_revision_changes_only_when_the_folds_do() {
        let (lines, kinds) = doc("# a\nb");
        let mut folds = Folds::default();
        folds.toggle(&lines, &kinds, &[1, 2], 1, 1);
        assert_eq!(folds.rev(), 0);
        folds.toggle(&lines, &kinds, &[1, 2], 1, 0);
        assert_eq!(folds.rev(), 1);
        let (lines, kinds) = doc("# a\nbc");
        folds.sync(&lines, &kinds, &[1, 2], 2);
        assert_eq!(folds.rev(), 1);
        folds.toggle(&lines, &kinds, &[1, 2], 2, 0);
        assert_eq!(folds.rev(), 2);
        assert!(folds.is_empty());
    }
}
