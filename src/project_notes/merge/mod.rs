//! One note changed in two places at once: both changes put into one text, line by line, with
//! nothing asked. `base` is the text both began from, `mine` the editor's, `theirs` the file's.
//!
//! - `diff.rs`: which runs of lines (or words) differ between two texts.
//! - `lines.rs`: what became of each line of the base on one side: kept, edited, gone, and the
//!   lines put in around it.
//! - `added.rs`: the lines both sides put in at one place.
//! - `words.rs`: one line changed on both sides, by words; and where a column of a line went.
//!
//! Lines only one side touched come out as that side has them. A line is an edited one when it
//! still says much of what it said; else one line went and another came. A line both edited gets
//! both edits, or, where they changed the same words, stays twice, mine first. A line one side
//! took out and the other edited stays. A line both put in at the same place is there once.
//! Everything here is pure and quick enough for a frame, however long the note is.

mod added;
mod diff;
mod lines;
#[cfg(test)]
mod tests;
mod words;

use crate::project_notes::editor::Editor;
use lines::{Fate, Side};
use std::collections::HashMap;
use std::ops::Range;

use words::col_in;
pub use words::{Clash, unmarked};

/// A line of the merged text, and the lines it is in `mine` and `theirs` (both, when it's in
/// both or was edited on both sides).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub mine: Option<usize>,
    pub theirs: Option<usize>,
}

/// `mine` and `theirs`, both made from `base`, as one text. `clash` says what happens where both
/// changed the same words. A final newline (an empty last line) isn't a line of the note: it
/// is as whichever side changed it has it, and what both append goes before it.
pub fn merge(base: &[String], mine: &[String], theirs: &[String], clash: Clash) -> Vec<Line> {
    if mine == theirs {
        let both = |(i, text): (usize, &String)| Line { text: text.clone(), mine: Some(i), theirs: Some(i) };
        return mine.iter().enumerate().map(both).collect();
    }
    let newline = match (ends_in_newline(mine), ends_in_newline(theirs)) {
        (Some(m), _) if Some(m) != ends_in_newline(base) => m,
        (m, t) => t.or(m).unwrap_or(false),
    };
    let last = |side: &[String]| side.last().filter(|l| l.is_empty()).map(|_| side.len() - 1);
    let (last_mine, last_theirs) = (last(mine), last(theirs));
    let (base, mine, theirs) = (body(base), body(mine), body(theirs));
    let (mut m, mut t) = (Side::of(base, mine), Side::of(base, theirs));
    m.align(mine, &t, theirs);
    t.align(theirs, &m, mine);
    if clash == Clash::Theirs {
        // Where theirs changed or took out a line that mine replaced, theirs is right.
        for gap in (0..=base.len()).filter(|&g| !m.gaps[g].is_empty()).collect::<Vec<_>>() {
            if m.replaced(gap).any(|i| !matches!(t.fates[i], Fate::Kept(_))) {
                m.gaps[gap].start = m.gaps[gap].end;
            }
        }
    }
    let mut out = Out { mine, theirs, lines: Vec::with_capacity(mine.len().max(theirs.len())) };
    // The last gap looked at below: lines gone together have one.
    let mut hoisted = None;
    for (i, was) in base.iter().enumerate() {
        out.put_in(m.gaps[i].clone(), t.gaps[i].clone());
        match (m.fates[i], t.fates[i]) {
            // A line kept can still differ in the blanks at its end.
            (Fate::Kept(a), Fate::Kept(b)) if theirs[b] == *was => out.push(&mine[a], Some(a), Some(b)),
            (Fate::Kept(a), Fate::Kept(b) | Fate::Edited(b)) => out.push(&words::with_end_of(was, &mine[a], &theirs[b]), Some(a), Some(b)),
            // (Blanks put in at the end of theirs, not ones taken out: I may be typing after mine.)
            (Fate::Edited(a), Fate::Kept(b)) if theirs[b].len() > was.len() => {
                out.push(&words::with_end_of(was, &theirs[b], &mine[a]), Some(a), Some(b))
            }
            (Fate::Edited(a), Fate::Kept(b)) => out.push(&mine[a], Some(a), Some(b)),
            (Fate::Edited(a), Fate::Edited(b)) => {
                if let Some(text) = words::weave(was, &mine[a], &theirs[b], clash) {
                    out.push(&text, Some(a), Some(b));
                    continue;
                }
                // The other line may already be beside this one: put in by an earlier merge.
                let near =
                    |side: &Side, lines: &[String], text: &str| [i, i + 1].iter().any(|&g| lines[side.gaps[g].clone()].iter().any(|l| l == text));
                let (has_theirs, has_mine) = (near(&m, mine, &theirs[b]), near(&t, theirs, &mine[a]));
                if has_theirs || !has_mine {
                    out.push(&mine[a], Some(a), None);
                }
                if !has_theirs {
                    out.push(&theirs[b], None, Some(b));
                }
            }
            (Fate::Edited(a), Fate::Gone) if clash == Clash::Both => out.push(&mine[a], Some(a), None),
            (Fate::Gone, Fate::Edited(b)) => {
                // What mine has in its place goes first, unless theirs has some of that too.
                if hoisted.is_none_or(|gap| gap <= i) {
                    let gap = m.replacement(i);
                    hoisted = Some(gap);
                    // (Some of it may already stand beside theirs further down: see `align`.)
                    let split = m.gaps[i + 1..gap].iter().any(|g| !g.is_empty());
                    if !split && added::Run::of(&mine[m.gaps[gap].clone()]).shared(&theirs[t.gaps[gap].clone()]) == 0 {
                        out.put_in(m.gaps[gap].clone(), 0..0);
                        m.gaps[gap].start = m.gaps[gap].end;
                    }
                }
                out.push(&theirs[b], None, Some(b));
            }
            _ => {}
        }
    }
    out.put_in(m.gaps[base.len()].clone(), t.gaps[base.len()].clone());
    if newline || out.lines.is_empty() {
        out.push("", last_mine, last_theirs);
    }
    out.lines
}

/// [`merge`] of whole texts, as the editor would hold them (`\r\n` made `\n`), keeping both
/// lines where they clash.
pub fn merge_texts(base: &str, mine: &str, theirs: &str) -> String {
    let merged = merge(&lines_of(base), &lines_of(mine), &lines_of(theirs), Clash::Both);
    merged.into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n")
}

/// The text `theirs` was made from: the one of `tried` (texts whose save got no answer, so it
/// may have happened) that `theirs` is, or else the last whose every change it has; else
/// `base`. Merging from an older text would take my own words, as that save wrote them, for
/// theirs.
pub fn began_from<'a>(base: &'a str, tried: &'a [String], theirs: &str) -> &'a str {
    if tried.is_empty() {
        return base;
    }
    let now = lines_of(theirs);
    if let Some(same) = tried.iter().rev().find(|text| lines_of(text) == now) {
        return same;
    }
    let (was, now) = (lines_of(base), body(&now));
    let was = body(&was);
    let t = Side::of(was, now);
    let landed = |change: &[String]| {
        if change == was {
            return false;
        }
        let c = Side::of(was, change);
        let lines = c.fates.iter().zip(&t.fates).enumerate().all(|(i, (c, t))| match (*c, *t) {
            (Fate::Kept(a), _) if change[a] == was[i] => true,
            (Fate::Kept(_), Fate::Gone) | (Fate::Gone, Fate::Gone) => true,
            (Fate::Kept(a) | Fate::Edited(a), Fate::Kept(b) | Fate::Edited(b)) => words::has_change(&was[i], &change[a], &now[b]),
            _ => false,
        });
        lines && c.gaps.iter().zip(&t.gaps).all(|(c, t)| added::has(&now[t.clone()], &change[c.clone()]))
    };
    // A later newline at the end doesn't hide the words.
    tried.iter().rev().find(|text| landed(body(&lines_of(text)))).map_or(base, String::as_str)
}

/// Whether `merged` lost a word that both `mine` and `theirs` have. [`Clash::Theirs`] can: a
/// line split in two on one side and changed on the other has its words in different lines.
pub fn lost_words(mine: &[String], theirs: &[String], merged: &[Line]) -> bool {
    fn count<'a>(lines: impl Iterator<Item = &'a String>) -> HashMap<&'a str, usize> {
        let mut out = HashMap::new();
        for word in lines.flat_map(|l| words::split(l)) {
            *out.entry(word).or_insert(0) += 1;
        }
        out
    }
    let (m, t, r) = (count(mine.iter()), count(theirs.iter()), count(merged.iter().map(|l| &l.text)));
    m.iter().any(|(word, n)| t.get(word).is_some_and(|k| r.get(word).copied().unwrap_or(0) < *n.min(k)))
}

/// The most lines looked at for one that a caret's line became.
const MAX_LOOKED: usize = 64;

/// Where line `line`, column `col` of `mine` is in `merged`: on the same words, or, when its
/// line is gone, at the start of what is there now (else at the end of the text). A line theirs
/// moved is found by its text.
pub fn place(mine: &[String], merged: &[Line], line: usize, col: usize) -> (usize, usize) {
    if let Some(at) = merged.iter().position(|l| l.mine == Some(line)) {
        let (from, to) = (&mine[line], &merged[at].text);
        // After a blank just typed at the end, the next word goes at the end.
        let at_end = col == from.chars().count() && [from, to].iter().all(|l| l.ends_with(char::is_whitespace));
        return (at, if at_end { to.chars().count() } else { col_in(from, to, col) });
    }
    if words::split(&mine[line]).next().is_some()
        && let Some(moved) = merged.iter().position(|l| l.mine.is_none() && l.text == mine[line])
    {
        return (moved, col);
    }
    // After the last line above it that is still there.
    let at = merged.iter().rposition(|l| l.mine.is_some_and(|m| m < line)).map_or(0, |above| above + 1);
    // One of theirs there can be the line much reworded: enough for a caret, not for a merge.
    let was = words::Content::of(&mine[line]);
    let shares = |l: &Line| words::share(&was, &words::Content::of(&l.text));
    let there = merged[at..].iter().take_while(|l| l.mine.is_none()).take(MAX_LOOKED).map(shares).enumerate();
    if let Some((n, _)) = there.filter(|(_, share)| *share >= 0.3).max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))) {
        return (at + n, col_in(&mine[line], &merged[at + n].text, col));
    }
    if at < merged.len() { (at, 0) } else { (merged.len().saturating_sub(1), merged.last().map_or(0, |l| l.text.chars().count())) }
}

fn lines_of(text: &str) -> Vec<String> {
    Editor::as_loaded(text).split('\n').map(str::to_string).collect()
}

/// `lines` without the empty one a final newline leaves.
fn body(lines: &[String]) -> &[String] {
    match lines.split_last() {
        Some((last, rest)) if last.is_empty() => rest,
        _ => lines,
    }
}

/// Whether the text ends in a newline; an empty text says nothing of it.
fn ends_in_newline(lines: &[String]) -> Option<bool> {
    let empty = lines.len() == 1 && lines[0].is_empty();
    (!empty).then(|| lines.len() > 1 && lines.last().is_some_and(String::is_empty))
}

struct Out<'a> {
    mine: &'a [String],
    theirs: &'a [String],
    lines: Vec<Line>,
}

impl Out<'_> {
    fn push(&mut self, text: &str, mine: Option<usize>, theirs: Option<usize>) {
        self.lines.push(Line { text: text.to_string(), mine, theirs });
    }

    /// The lines each side put in at one place.
    fn put_in(&mut self, m: Range<usize>, t: Range<usize>) {
        for (i, j) in added::together(&self.mine[m.clone()], &self.theirs[t.clone()]) {
            let (i, j) = (i.map(|i| m.start + i), j.map(|j| t.start + j));
            let text = i.map(|i| &self.mine[i]).or(j.map(|j| &self.theirs[j]));
            self.push(text.map_or("", String::as_str), i, j);
        }
    }
}
