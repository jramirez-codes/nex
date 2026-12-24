//! Putting markers into one line and taking them out, only where the line then reads as meant.
//! Columns are chars of the whole line; `marker` is how many of them aren't inline text.
//! A line here can be very long, so nothing scans every construct for every char.

use std::collections::HashSet;
use std::ops::Range;

use super::inline::{Construct, ConstructKind, constructs};
use super::{LineKind, classify};

/// The constructs of a line's text, as columns of the whole line.
pub fn line_constructs(line: &str, marker: usize) -> Vec<Construct> {
    let body: String = line.chars().skip(marker).collect();
    let shift = |r: Range<usize>| r.start + marker..r.end + marker;
    constructs(&body).into_iter().map(|c| Construct { kind: c.kind, all: shift(c.all), content: shift(c.content) }).collect()
}

/// `range` without the white space at its ends.
pub fn trimmed(chars: &[char], range: Range<usize>) -> Range<usize> {
    let (mut a, mut b) = (range.start, range.end.max(range.start));
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    a..b
}

/// Which of `len` columns are some construct's markers (a link's address counts as one).
fn hidden(found: &[Construct], len: usize) -> Vec<bool> {
    let mut hidden = vec![false; len];
    for c in found {
        hidden[c.all.start..c.content.start].fill(true);
        hidden[c.content.end..c.all.end].fill(true);
    }
    hidden
}

/// The columns of `range` that are shown.
fn shown(hidden: &[bool], range: Range<usize>) -> impl Iterator<Item = usize> {
    range.filter(|&i| !hidden[i])
}

/// Whether every shown char of `range` that isn't white space is in one of `same`.
pub fn covered(line: &str, marker: usize, range: Range<usize>, same: &[Construct]) -> bool {
    let chars: Vec<char> = line.chars().collect();
    let hidden = hidden(&line_constructs(line, marker), chars.len());
    let mut marked = vec![false; chars.len()];
    for c in same {
        marked[c.all.clone()].fill(true);
    }
    !same.is_empty() && shown(&hidden, range).all(|i| chars[i].is_whitespace() || marked[i])
}

/// What must survive an edit of a construct: its kind, the text it shows, a link's address.
type Read = (ConstructKind, String, String);

fn read(chars: &[char], hidden: &[bool], c: &Construct) -> Read {
    let text = shown(hidden, c.content.clone()).map(|i| chars[i]).collect();
    let address = match c.kind {
        ConstructKind::Link => chars[c.content.end..c.all.end].iter().collect(),
        _ => String::new(),
    };
    (c.kind, text, address)
}

/// Whether `new` reads as `old` but for `gone` taken out and a `kind` over each of `made`
/// (columns of `new`): every other construct is of the same kind over the same text.
fn reads_back(old: &str, new: &str, marker: usize, kind: ConstructKind, made: &[Range<usize>], gone: &[Construct]) -> bool {
    let (before, after) = (line_constructs(old, marker), line_constructs(new, marker));
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (old_hidden, new_hidden) = (hidden(&before, old.len()), hidden(&after, new.len()));
    let mut taken = vec![false; after.len()];
    for range in made {
        let over = || shown(&new_hidden, range.clone());
        let is_it = |(i, c): (usize, &Construct)| !taken[i] && c.kind == kind && shown(&new_hidden, c.content.clone()).eq(over());
        let found = after.iter().enumerate().position(is_it);
        let Some(i) = found.filter(|_| over().next().is_some()) else { return false };
        taken[i] = true;
    }
    let gone: HashSet<(usize, usize)> = gone.iter().map(|c| (c.all.start, c.all.end)).collect();
    let kept = before.iter().filter(|c| !gone.contains(&(c.all.start, c.all.end))).map(|c| read(&old, &old_hidden, c));
    let others = after.iter().zip(&taken).filter(|(_, taken)| !**taken).map(|(c, _)| read(&new, &new_hidden, c));
    kept.eq(others)
}

fn kind_of(line: &str) -> LineKind {
    classify(&[line.to_string()])[0]
}

/// Whether `new` is still the kind of line `old` was. A blank one may become text.
fn keeps_kind(old: &str, new: &str) -> bool {
    let was = kind_of(old);
    was == LineKind::Blank || was == kind_of(new)
}

/// `line` with `with` in place of its chars `range`.
pub fn replaced(line: &str, range: Range<usize>, with: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let part = |r: Range<usize>| chars[r].iter().collect::<String>();
    format!("{}{with}{}", part(0..range.start), part(range.end..chars.len()))
}

/// Whether `col` splits a construct's marker, or a link's address: no place for another one.
pub fn in_marker(found: &[Construct], col: usize) -> bool {
    let within = |from: usize, to: usize| from < col && col < to;
    found.iter().any(|c| within(c.all.start, c.content.start) || within(c.content.end, c.all.end))
}

/// Whether an empty pair (or link), `open` then `close`, can go in at `col`: with a letter
/// typed in it the line reads as `kind` over the letter, and otherwise as the old line with
/// the letter typed there.
pub fn takes_pair(line: &str, marker: usize, col: usize, open: &str, close: &str, kind: ConstructKind) -> bool {
    let typed = replaced(line, col..col, "x");
    let paired = replaced(line, col..col, &format!("{open}x{close}"));
    let at = col + open.chars().count();
    // A rule or a blank line is no text yet: the typed letter says what it becomes.
    let was = match kind_of(line) {
        LineKind::Blank | LineKind::Rule => kind_of(&typed),
        other => other,
    };
    !in_marker(&line_constructs(line, marker), col)
        && kind_of(&paired) == was
        && reads_back(&typed, &paired, marker, kind, std::slice::from_ref(&(at..at + 1)), &[])
}

/// A marker put into a line.
struct Insert {
    /// Its column once the removed chars are gone.
    at: usize,
    marker: String,
    /// Whether a position at `at` ends up after it.
    after: bool,
}

/// A line's new content, and how its columns move.
pub struct Change {
    pub text: String,
    /// The old columns of the chars taken out, in order.
    removed: Vec<usize>,
    inserted: Vec<Insert>,
}

/// Where `col` is once the columns `removed` (in order) are gone.
fn gone_before(removed: &[usize], col: usize) -> usize {
    col - removed.partition_point(|&r| r < col)
}

impl Change {
    /// `line` without the chars `removed` and with `inserted` (in column order) put in.
    fn new(line: &str, removed: Vec<usize>, inserted: Vec<Insert>) -> Change {
        let bare = without(line, &removed);
        let mut text = String::new();
        let mut next = inserted.iter().peekable();
        for i in 0..=bare.len() {
            while let Some(insert) = next.next_if(|n| n.at == i) {
                text.push_str(&insert.marker);
            }
            text.extend(bare.get(i));
        }
        Change { text, removed, inserted }
    }

    /// Where `col` is now: on the same char.
    pub fn moved(&self, col: usize) -> usize {
        let col = gone_before(&self.removed, col);
        let before = self.inserted.iter().filter(|i| i.at < col || (i.at == col && i.after));
        col + before.map(|i| i.marker.chars().count()).sum::<usize>()
    }
}

/// `line` without the columns `removed` (in order).
fn without(line: &str, removed: &[usize]) -> Vec<char> {
    let mut next = removed.iter().peekable();
    line.chars().enumerate().filter(|(i, _)| next.next_if(|r| *r == i).is_none()).map(|(_, c)| c).collect()
}

/// The columns of `same`'s markers, in order.
fn markers_of(same: &[Construct]) -> Vec<usize> {
    let mut at: Vec<usize> = same.iter().flat_map(|c| (c.all.start..c.content.start).chain(c.content.end..c.all.end)).collect();
    at.sort_unstable();
    at.dedup();
    at
}

/// A pair of `marker` around `at`: a position at either end of it goes inside.
fn around(at: Range<usize>, marker: &str) -> [Insert; 2] {
    let insert = |at, after| Insert { at, marker: marker.to_string(), after };
    [insert(at.start, true), insert(at.end, false)]
}

/// The ends of `range` and `same` taken together.
fn hull(range: &Range<usize>, same: &[Construct]) -> (usize, usize) {
    let start = same.iter().map(|c| c.all.start).fold(range.start, usize::min);
    (start, same.iter().map(|c| c.all.end).fold(range.end, usize::max))
}

/// `same` and every other `kind` construct of the line that no shown text but white space
/// keeps apart from `range` and those taken so far.
fn neighbours(line: &str, marker: usize, range: &Range<usize>, same: &[Construct], kind: ConstructKind) -> Vec<Construct> {
    let chars: Vec<char> = line.chars().collect();
    let mut found = line_constructs(line, marker);
    // Markers are not seen, so they keep nothing apart.
    let hidden = hidden(&found, chars.len());
    let blank = |r: Range<usize>| r.into_iter().all(|i| hidden[i] || chars[i].is_whitespace());
    let has: HashSet<(usize, usize)> = same.iter().map(|c| (c.all.start, c.all.end)).collect();
    found.retain(|c| c.kind == kind && !has.contains(&(c.all.start, c.all.end)));
    let (mut start, mut end) = hull(range, same);
    let mut joined = same.to_vec();
    let mut taken = vec![false; found.len()];
    // They come in order of their starts: once forwards for what follows, once back.
    for i in (0..found.len()).chain((0..found.len()).rev()) {
        let c = &found[i];
        if !taken[i] && blank(c.all.end..start) && blank(end..c.all.start) {
            (start, end) = (start.min(c.all.start), end.max(c.all.end));
            taken[i] = true;
            joined.push(c.clone());
        }
    }
    joined
}

/// `range` and the constructs `same` (all of `kind`, overlapping it) made one construct, with
/// the first of `markers` that reads back. With `join_first` their neighbours come along, and
/// it is tried without them only where that doesn't read back; else they come along only where
/// the first marker doesn't read back without them. `None` when nothing does.
pub fn mark(
    line: &str,
    marker: usize,
    range: Range<usize>,
    same: &[Construct],
    kind: ConstructKind,
    markers: [&str; 2],
    join_first: bool,
) -> Option<Change> {
    let one = |taken: &[Construct], m: &str| {
        let (start, end) = hull(&range, taken);
        let removed = markers_of(taken);
        let at = gone_before(&removed, start)..gone_before(&removed, end);
        let change = Change::new(line, removed, around(at.clone(), m).into());
        let len = m.chars().count();
        let inside = at.start + len..at.end + len;
        let fits = keeps_kind(line, &change.text) && reads_back(line, &change.text, marker, kind, &[inside], taken);
        fits.then_some(change)
    };
    let joined = neighbours(line, marker, &range, same, kind);
    let [first, second] = markers;
    if join_first {
        let either = |taken: &[Construct]| one(taken, first).or_else(|| one(taken, second));
        either(&joined).or_else(|| either(same))
    } else {
        // The plain marker, joined if need be, before the other one.
        let either = |m| one(same, m).or_else(|| one(&joined, m));
        either(first).or_else(|| either(second))
    }
}

/// The marks of `same` taken off `range`: what they cover outside it stays marked, where that
/// reads back, and else they come off whole. A cut inside another construct moves out to its
/// end. `None` when not even the whole reads back.
pub fn unmark(line: &str, marker: usize, range: Range<usize>, same: &[Construct], kind: ConstructKind, markers: [&str; 2]) -> Option<Change> {
    let removed = markers_of(same);
    let bare = without(line, &removed);
    let chars: Vec<char> = line.chars().collect();
    let mut nested = line_constructs(line, marker);
    nested.retain(|c| c.kind != kind);
    // What is left of each, before and after the range; with the marker it had.
    let mut left_over = Vec::new();
    let mut outer_end = 0;
    for c in same {
        // One inside another of them has its text covered already.
        if c.all.end <= outer_end {
            continue;
        }
        outer_end = c.all.end;
        let own: String = chars[c.all.start..c.content.start].iter().collect();
        let inside = |n: &&Construct| c.content.start <= n.all.start && n.all.end <= c.content.end;
        let out = |col: usize, to_start: bool| {
            let mut col = col.clamp(c.content.start, c.content.end);
            // Outer ones come first, so the first that holds the cut takes it furthest.
            if let Some(n) = nested.iter().filter(inside).find(|n| n.all.start < col && col < n.all.end) {
                col = if to_start { n.all.start } else { n.all.end };
            }
            col
        };
        for (part, left) in [(c.content.start..out(range.start, true), true), (out(range.end, false)..c.content.end, false)] {
            let at = trimmed(&bare, gone_before(&removed, part.start)..gone_before(&removed, part.end));
            if !at.is_empty() {
                left_over.push((at, left, own.clone()));
            }
        }
    }
    let fits = |change: &Change, made: &[Range<usize>]| keeps_kind(line, &change.text) && reads_back(line, &change.text, marker, kind, made, same);
    // Their own markers first, then the other ones.
    for other in [false, true] {
        let (mut inserted, mut made, mut added) = (Vec::new(), Vec::new(), 0);
        for (at, left, own) in &left_over {
            let m = match markers.iter().find(|m| **m != own.as_str()) {
                Some(m) if other => m,
                _ => own.as_str(),
            };
            let len = m.chars().count();
            let [mut open, mut close] = around(at.clone(), m);
            (open.after, close.after) = (*left, *left);
            inserted.extend([open, close]);
            made.push(at.start + added + len..at.end + added + len);
            added += 2 * len;
        }
        let split = Change::new(line, removed.clone(), inserted);
        if fits(&split, &made) {
            return Some(split);
        }
    }
    let whole = Change::new(line, removed, Vec::new());
    fits(&whole, &[]).then_some(whole)
}

/// `line` with `range` made the text of a link to `address`, if it then reads as one there and
/// everything else as before.
fn link_over(line: &str, marker: usize, range: Range<usize>, address: &str) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let text: String = chars[range.clone()].iter().collect();
    let new = replaced(line, range.clone(), &format!("[{text}]({address})"));
    let content = range.start + 1..range.end + 1;
    let all = range.start..range.end + address.chars().count() + 4;
    let after = line_constructs(&new, marker);
    let made = after.iter().position(|c| c.kind == ConstructKind::Link && c.content == content && c.all == all)?;
    let before = line_constructs(line, marker);
    let new_chars: Vec<char> = new.chars().collect();
    let (old_hidden, new_hidden) = (hidden(&before, chars.len()), hidden(&after, new_chars.len()));
    // A bare address in it is the link's text now, and no link of its own.
    let inside = |c: &&Construct| c.kind == ConstructKind::Address && range.start <= c.all.start && c.all.end <= range.end;
    let old = before.iter().filter(|c| !inside(c)).map(|c| read(&chars, &old_hidden, c));
    let others = after.iter().enumerate().filter(|(i, _)| *i != made).map(|(_, c)| read(&new_chars, &new_hidden, c));
    (old.eq(others) && keeps_kind(line, &new)).then_some(new)
}

/// [`link_over`] `range`, or where it cuts through a construct, over that whole one with it.
/// Gives the new line and what became the link's text.
pub fn link(line: &str, marker: usize, range: Range<usize>, address: &str) -> Option<(String, Range<usize>)> {
    if let Some(new) = link_over(line, marker, range.clone(), address) {
        return Some((new, range));
    }
    let found = line_constructs(line, marker);
    let mut grown = range.clone();
    loop {
        let was = grown.clone();
        for c in &found {
            let overlaps = c.all.start < grown.end && grown.start < c.all.end;
            // An address is linked whole.
            let inside = c.kind != ConstructKind::Address && c.content.start <= grown.start && grown.end <= c.content.end;
            if overlaps && !inside {
                grown = grown.start.min(c.all.start)..grown.end.max(c.all.end);
            }
        }
        if grown == was {
            break;
        }
    }
    let new = link_over(line, marker, grown.clone(), address).filter(|_| grown != range)?;
    Some((new, grown))
}
