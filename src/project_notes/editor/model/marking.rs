//! Putting markers into one line and taking them out, only where the line then reads as meant.
//! Columns are chars of the whole line; `marker` is how many of them aren't inline text.

use std::ops::Range;

use super::inline::{Construct, ConstructKind, constructs};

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

/// The columns of `range` that are no construct's markers (a link's address counts as one).
fn shown(found: &[Construct], range: Range<usize>) -> Vec<usize> {
    let marker = |i: usize| found.iter().any(|c| c.all.contains(&i) && !c.content.contains(&i));
    range.filter(|&i| !marker(i)).collect()
}

/// What must survive an edit of a construct: its kind, the text it shows, a link's address.
type Read = (ConstructKind, String, String);

fn read(line: &str, found: &[Construct]) -> Vec<Read> {
    let chars: Vec<char> = line.chars().collect();
    let one = |c: &Construct| {
        let text = shown(found, c.content.clone()).into_iter().map(|i| chars[i]).collect();
        let address = match c.kind {
            ConstructKind::Link => chars[c.content.end..c.all.end].iter().collect(),
            _ => String::new(),
        };
        (c.kind, text, address)
    };
    found.iter().map(one).collect()
}

/// Whether `new` reads as `old` but for `gone` taken out and a `kind` over each of `made`
/// (columns of `new`): every other construct is of the same kind over the same text.
fn reads_back(old: &str, new: &str, marker: usize, kind: ConstructKind, made: &[Range<usize>], gone: &[Construct]) -> bool {
    let (before, mut after) = (line_constructs(old, marker), line_constructs(new, marker));
    let mut others = read(new, &after);
    for range in made {
        let over = shown(&after, range.clone());
        let is_it = |c: &Construct| c.kind == kind && shown(&after, c.content.clone()) == over;
        let Some(i) = after.iter().position(is_it).filter(|_| !over.is_empty()) else { return false };
        after.remove(i);
        others.remove(i);
    }
    let kept = before.iter().zip(read(old, &before)).filter(|(c, _)| !gone.contains(c)).map(|(_, r)| r);
    kept.eq(others)
}

/// Whether putting `new` in place of `old` leaves every construct as it was.
pub fn unchanged(old: &str, new: &str, marker: usize) -> bool {
    // With nothing made or gone, the kind is never looked at.
    reads_back(old, new, marker, ConstructKind::Bold, &[], &[])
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
    /// The old columns of the chars taken out.
    removed: Vec<usize>,
    inserted: Vec<Insert>,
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
        let col = col - self.removed.iter().filter(|&&r| r < col).count();
        let before = self.inserted.iter().filter(|i| i.at < col || (i.at == col && i.after));
        col + before.map(|i| i.marker.chars().count()).sum::<usize>()
    }
}

fn without(line: &str, removed: &[usize]) -> Vec<char> {
    line.chars().enumerate().filter(|(i, _)| !removed.contains(i)).map(|(_, c)| c).collect()
}

/// The columns of `same`'s markers.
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

/// `same` and every other `kind` construct of the line that only white space, or nothing,
/// keeps apart from `range` and those taken so far.
fn neighbours(line: &str, marker: usize, range: &Range<usize>, same: &[Construct], kind: ConstructKind) -> Vec<Construct> {
    let chars: Vec<char> = line.chars().collect();
    let blank = |r: Range<usize>| r.into_iter().all(|i| chars[i].is_whitespace());
    let mut found = line_constructs(line, marker);
    found.retain(|c| c.kind == kind);
    let (mut start, mut end) = hull(range, same);
    let mut joined = same.to_vec();
    loop {
        let near = |c: &Construct| !joined.contains(c) && blank(c.all.end..start) && blank(end..c.all.start);
        let Some(c) = found.iter().find(|c| near(c)).cloned() else { return joined };
        (start, end) = (start.min(c.all.start), end.max(c.all.end));
        joined.push(c);
    }
}

/// The ends of `range` and `same` taken together.
fn hull(range: &Range<usize>, same: &[Construct]) -> (usize, usize) {
    let start = same.iter().map(|c| c.all.start).fold(range.start, usize::min);
    (start, same.iter().map(|c| c.all.end).fold(range.end, usize::max))
}

/// `range`, the constructs `same` (all of `kind`, overlapping it) and their neighbours made
/// one construct, with the first of `markers` that reads back. Where the neighbours can't
/// come along it is tried without them; `None` when that doesn't read back either.
pub fn mark(line: &str, marker: usize, range: Range<usize>, same: &[Construct], kind: ConstructKind, markers: [&str; 2]) -> Option<Change> {
    let joined = neighbours(line, marker, &range, same, kind);
    let one = |taken: &[Construct]| {
        let (start, end) = hull(&range, taken);
        let removed = markers_of(taken);
        let gone_before = |col: usize| col - removed.iter().filter(|&&r| r < col).count();
        let at = gone_before(start)..gone_before(end);
        markers.iter().find_map(|m| {
            let change = Change::new(line, removed.clone(), around(at.clone(), m).into());
            let len = m.chars().count();
            let inside = at.start + len..at.end + len;
            reads_back(line, &change.text, marker, kind, &[inside], taken).then_some(change)
        })
    };
    one(&joined).or_else(|| one(same))
}

/// The marks of `same` taken off `range`: what they cover outside it stays marked, where that
/// reads back, and else they come off whole. `None` when not even that reads back.
pub fn unmark(line: &str, marker: usize, range: Range<usize>, same: &[Construct], kind: ConstructKind) -> Option<Change> {
    let removed = markers_of(same);
    let bare = without(line, &removed);
    let gone_before = |col: usize| col - removed.iter().filter(|&&r| r < col).count();
    let chars: Vec<char> = line.chars().collect();
    let (mut inserted, mut made, mut added) = (Vec::new(), Vec::new(), 0);
    // One inside another of them has its text covered already.
    let outer = same.iter().filter(|c| !same.iter().any(|o| o != *c && o.all.start <= c.all.start && c.all.end <= o.all.end));
    for c in outer {
        let own: String = chars[c.all.start..c.content.start].iter().collect();
        let len = own.chars().count();
        let cut = |col: usize| col.clamp(c.content.start, c.content.end);
        // What is left of the range goes before it, what is right of it after it.
        for (part, left) in [(c.content.start..cut(range.start), true), (cut(range.end)..c.content.end, false)] {
            let at = trimmed(&bare, gone_before(part.start)..gone_before(part.end));
            if at.is_empty() {
                continue;
            }
            let [mut open, mut close] = around(at.clone(), &own);
            (open.after, close.after) = (left, left);
            inserted.extend([open, close]);
            made.push(at.start + added + len..at.end + added + len);
            added += 2 * len;
        }
    }
    let split = Change::new(line, removed.clone(), inserted);
    if reads_back(line, &split.text, marker, kind, &made, same) {
        return Some(split);
    }
    let whole = Change::new(line, removed, Vec::new());
    reads_back(line, &whole.text, marker, kind, &[], same).then_some(whole)
}

/// `line` with `range` made the text of a link to `address`, if it then reads as one there and
/// everything else as before.
pub fn link(line: &str, marker: usize, range: Range<usize>, address: &str) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let part = |r: Range<usize>| chars[r].iter().collect::<String>();
    let new = format!("{}[{}]({address}){}", part(0..range.start), part(range.clone()), part(range.end..chars.len()));
    let content = range.start + 1..range.end + 1;
    let all = range.start..range.end + address.chars().count() + 4;
    let mut found = line_constructs(&new, marker);
    let made = found.iter().position(|c| c.kind == ConstructKind::Link && c.content == content && c.all == all)?;
    let mut others = read(&new, &found);
    others.remove(made);
    found.remove(made);
    (read(line, &line_constructs(line, marker)) == others).then_some(new)
}
