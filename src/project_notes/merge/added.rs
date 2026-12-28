//! The lines both sides put in at one place: mine, then theirs, and the ones both have once.

use super::diff::{common, hunks, position};
use super::words;
use std::collections::HashMap;
use std::ops::Range;

/// A line of the merged run: its number in mine, in theirs, or in both.
type Pair = (Option<usize>, Option<usize>);

/// `mine` and `theirs` as one run of lines. Where lines both have stand between others, those
/// before it stay before it.
pub fn together(mine: &[String], theirs: &[String]) -> Vec<Pair> {
    let mut out = Vec::with_capacity(mine.len() + theirs.len());
    if mine.is_empty() || theirs.is_empty() {
        apart(0..mine.len(), 0..theirs.len(), &mut out);
        return out;
    }
    let (m, t) = (blocks(mine), blocks(theirs));
    let key = |lines: &[String], blocks: &[Range<usize>], side: usize| -> Vec<(String, usize)> {
        let of = |(n, b): (usize, &Range<usize>)| {
            let text = lines[b.clone()].join("\n");
            let says = says(&text);
            (text, if says { 0 } else { 2 * n + side })
        };
        blocks.iter().enumerate().map(of).collect()
    };
    let (keys_m, keys_t) = (key(mine, &m, 1), key(theirs, &t, 2));
    let line = |blocks: &[Range<usize>], n: usize, len: usize| blocks.get(n).map_or(len, |b| b.start);
    let (mut x, mut y) = (0, 0);
    let mut after_same = false;
    for hunk in hunks(&keys_m, &keys_t).into_iter().map(Some).chain([None]) {
        let (a, b) = hunk.map_or((m.len()..m.len(), t.len()..t.len()), |h| (h.a, h.b));
        let (from, to) = (line(&m, a.start, mine.len()), line(&t, b.start, theirs.len()));
        after_same |= x < from;
        out.extend((x..from).zip(y..to).map(|(i, j)| (Some(i), Some(j))));
        (x, y) = (line(&m, a.end, mine.len()), line(&t, b.end, theirs.len()));
        between(mine, from..x, theirs, to..y, after_same, a.end < m.len(), &mut out);
    }
    out
}

/// Whether `text` has words. Blank lines, rules and the like are in many places: they are no
/// sign of the same text.
fn says(text: &str) -> bool {
    words::split(text).next().is_some()
}

/// The lines of a run, to be found again: the end of the last of each.
pub struct Run<'a>(HashMap<&'a [String], usize>);

impl Run<'_> {
    pub fn of(lines: &[String]) -> Run<'_> {
        let worded = blocks(lines).into_iter().filter(|b| lines[b.clone()].iter().any(|l| says(l)));
        Run(worded.map(|b| (&lines[b.clone()], b.end)).collect())
    }

    /// How many lines of the run there are up to the end of the last that `other` has too.
    pub fn shared(&self, other: &[String]) -> usize {
        blocks(other).into_iter().filter_map(|b| self.0.get(&other[b])).max().map_or(0, |end| *end)
    }
}

/// The lines between two that both have (or the ends of the run): what they have in common
/// beside those is there once, and so is a run the other side has whole.
fn between(mine: &[String], m: Range<usize>, theirs: &[String], t: Range<usize>, after_same: bool, before_same: bool, out: &mut Vec<Pair>) {
    let (a, b) = (&mine[m.clone()], &theirs[t.clone()]);
    if let Some(at) = position(a, b).filter(|_| !b.is_empty()) {
        out.extend(m.enumerate().map(|(n, i)| (Some(i), n.checked_sub(at).map(|n| t.start + n).filter(|j| *j < t.end))));
        return;
    }
    if let Some(at) = position(b, a).filter(|_| !a.is_empty()) {
        out.extend(t.enumerate().map(|(n, j)| (n.checked_sub(at).map(|n| m.start + n).filter(|i| *i < m.end), Some(j))));
        return;
    }
    let start = if after_same { common(a.iter(), b.iter()) } else { 0 };
    let end = if before_same { common(a[start..].iter().rev(), b[start..].iter().rev()) } else { 0 };
    out.extend((m.start..).zip(t.start..).take(start).map(|(i, j)| (Some(i), Some(j))));
    apart(m.start + start..m.end - end, t.start + start..t.end - end, out);
    out.extend((m.end - end..m.end).zip(t.end - end..).map(|(i, j)| (Some(i), Some(j))));
}

fn apart(m: Range<usize>, t: Range<usize>, out: &mut Vec<Pair>) {
    out.extend(m.map(|i| (Some(i), None)));
    out.extend(t.map(|j| (None, Some(j))));
}

/// The lines of `lines` one by one, a fenced code block whole: its lines mean nothing apart.
fn blocks(lines: &[String]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let fence = ["```", "~~~"].into_iter().find(|f| lines[at].trim_start().starts_with(f));
        let end = fence.and_then(|f| lines[at + 1..].iter().position(|l| l.trim_start().starts_with(f)));
        let end = end.map_or(at + 1, |n| at + n + 2);
        out.push(at..end);
        at = end;
    }
    out
}

/// Whether `lines` has all of `of`, in their order.
pub fn has(lines: &[String], of: &[String]) -> bool {
    let mut lines = lines.iter();
    of.iter().all(|l| lines.any(|m| m == l))
}
