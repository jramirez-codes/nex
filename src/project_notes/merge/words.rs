//! One line changed on both sides, by its words.

use super::diff::{Hunk, hunks, position};
use std::ops::Range;

/// The most words of a line looked at to tell which line it was.
const MAX_WORDS: usize = 64;

/// What happens where both sides changed the same words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    /// Both lines stay, mine first; and an edited line stays though the other side took it out.
    Both,
    /// Theirs is taken: for an undo step from before the last save, which takes nothing of
    /// theirs back.
    Theirs,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `line` in pieces: words, runs of spaces, a checkbox, and any other character by itself.
fn pieces(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let run = |ends: fn(char) -> bool| rest.find(ends).unwrap_or(rest.len());
        let len = if ["[ ]", "[x]", "[X]"].iter().any(|b| rest.starts_with(b)) {
            3
        } else if in_word(first) {
            run(|c| !in_word(c))
        } else if first.is_whitespace() {
            run(|c| !c.is_whitespace())
        } else {
            first.len_utf8()
        };
        let (piece, after) = rest.split_at(len);
        out.push(piece);
        rest = after;
    }
    out
}

/// The words of `line`, in order.
pub fn split(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c| !in_word(c)).filter(|w| !w.is_empty())
}

/// The words of `line`, sorted.
pub fn words_of(line: &str) -> Vec<String> {
    let mut words: Vec<String> = split(line).take(MAX_WORDS).map(str::to_string).collect();
    words.sort_unstable();
    words
}

/// One side of a line, its changes taken in order.
struct Words<'a> {
    pieces: Vec<&'a str>,
    hunks: Vec<Hunk>,
    next: usize,
}

impl<'a> Words<'a> {
    fn of(base: &[&'a str], line: &'a str) -> Words<'a> {
        let pieces = pieces(line);
        let hunks = hunks(base, &pieces);
        Words { pieces, hunks, next: 0 }
    }

    fn peek(&self) -> Option<&Hunk> {
        self.hunks.get(self.next)
    }

    /// Take the next change when it is of some of `run`'s pieces too, growing `run` by it.
    fn join(&mut self, run: &mut Range<usize>) -> bool {
        let Some(hunk) = self.peek().filter(|h| meets(&h.a, run)) else { return false };
        *run = run.start.min(hunk.a.start)..run.end.max(hunk.a.end);
        self.next += 1;
        true
    }

    /// `run` of the base as this side has it, its changes there being those since `from`.
    fn side_of(&self, base: &[&'a str], run: &Range<usize>, from: usize) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut at = run.start;
        for hunk in &self.hunks[from..self.next] {
            out.extend(&base[at..hunk.a.start]);
            out.extend(&self.pieces[hunk.b.clone()]);
            at = hunk.a.end;
        }
        out.extend(&base[at..run.end]);
        out
    }
}

/// Whether two changes are of the same place. One that only begins where the other ends isn't.
fn meets(a: &Range<usize>, b: &Range<usize>) -> bool {
    a == b || (a.start < b.end && b.start < a.end)
}

/// `mine` and `theirs`, both edited from `base`, as one line; `None` when they changed the same
/// words and `clash` keeps both.
pub fn weave(base: &str, mine: &str, theirs: &str, clash: Clash) -> Option<String> {
    if mine == theirs {
        return Some(mine.to_string());
    }
    let base = pieces(base);
    let (mut m, mut t) = (Words::of(&base, mine), Words::of(&base, theirs));
    let mut out = String::new();
    let mut at = 0;
    while let Some(mut run) = [m.peek(), t.peek()].into_iter().flatten().map(|h| h.a.clone()).min_by_key(|a| (a.start, a.end)) {
        let (from_m, from_t) = (m.next, t.next);
        while m.join(&mut run) || t.join(&mut run) {}
        out.extend(base[at..run.start].iter().copied());
        at = run.end;
        let (ours, other) = (m.side_of(&base, &run, from_m), t.side_of(&base, &run, from_t));
        let has = |whole: &[&str], part: &[&str]| !part.is_empty() && position(whole, part).is_some();
        let taken = if t.next == from_t {
            ours
        } else if m.next == from_m || has(&other, &ours) {
            other
        } else if has(&ours, &other) {
            ours
        } else if ours == other {
            other
        } else if clash == Clash::Theirs {
            // Words both only put in took the place of nothing: neither is lost.
            if run.is_empty() {
                out.extend(ours);
            }
            other
        } else {
            return None;
        };
        out.extend(taken);
    }
    out.extend(base[at..].iter().copied());
    Some(out)
}

/// Where column `col` (in chars) of the line `from` is once that is the line `to`: after the
/// same piece as before.
pub fn col_in(from: &str, to: &str, col: usize) -> usize {
    if from == to || col == 0 {
        return col;
    }
    let (a, b) = (pieces(from), pieces(to));
    let chars = |pieces: &[&str]| pieces.iter().map(|p| p.chars().count()).sum::<usize>();
    // The piece the column is in, or at the end of.
    let (mut piece, mut start) = (0, 0);
    while piece < a.len() && start + a[piece].chars().count() < col {
        start += a[piece].chars().count();
        piece += 1;
    }
    let mut same = (0, 0);
    for hunk in hunks(&a, &b) {
        if hunk.a.start > piece {
            break;
        }
        if hunk.a.contains(&piece) {
            let into = col - chars(&a[..hunk.a.start]);
            return chars(&b[..hunk.b.start]) + into.min(chars(&b[hunk.b.clone()]));
        }
        same = (hunk.a.end, hunk.b.end);
    }
    let kept = piece - same.0 + same.1;
    chars(&b[..kept.min(b.len())]) + (col - start)
}
