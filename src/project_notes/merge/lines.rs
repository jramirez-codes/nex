//! What became of each line of the base on one side of a merge.

use super::diff::{Hunk, hunks};
use super::words::words_of;
use std::ops::Range;

/// The least two lines share (of 1) to be the same line edited, in a run that grew or shrank.
const ALIKE: f32 = 0.4;
/// The most pairs of lines compared in one run; a longer one is paired by order alone.
const MAX_PAIRS: usize = 10_000;

/// What became of a line of the base; the numbers are the side's own lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Kept(usize),
    Edited(usize),
    Gone,
}

/// One side of a merge, told by the lines of the base.
pub struct Side {
    pub fates: Vec<Fate>,
    /// The side's lines put in before each line of the base, and after the last.
    pub gaps: Vec<Range<usize>>,
}

impl Side {
    pub fn of(base: &[String], side: &[String]) -> Side {
        let mut out = Side { fates: Vec::with_capacity(base.len()), gaps: Vec::with_capacity(base.len() + 1) };
        // The side's lines told so far. What is new goes before the next line still there, so
        // after the ones that went before it.
        let mut next = 0;
        let end = Hunk { a: base.len()..base.len(), b: side.len()..side.len() };
        for hunk in hunks(base, side).into_iter().chain([end]) {
            while out.fates.len() < hunk.a.start {
                let kept = hunk.b.start - (hunk.a.start - out.fates.len());
                out.line(Fate::Kept(kept), next..kept);
                next = kept + 1;
            }
            for (i, j) in pairs(&base[hunk.a.clone()], &side[hunk.b.clone()]) {
                let (i, j) = (hunk.a.start + i, hunk.b.start + j);
                while out.fates.len() < i {
                    out.line(Fate::Gone, next..next);
                }
                out.line(Fate::Edited(j), next..j);
                next = j + 1;
            }
            while out.fates.len() < hunk.a.end {
                out.line(Fate::Gone, next..next);
            }
        }
        out.gaps.push(next..side.len());
        out
    }

    fn line(&mut self, fate: Fate, new: Range<usize>) {
        self.fates.push(fate);
        self.gaps.push(new);
    }
}

/// Which lines of `new` are lines of `old` edited, in order.
fn pairs(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let (n, m) = (old.len(), new.len());
    let mut out = Vec::new();
    let (mut x, mut y) = (0, 0);
    let alike = if n * m > 1 && n * m <= MAX_PAIRS { alike(old, new) } else { Vec::new() };
    for (i, j) in alike.into_iter().chain([(n, m)]) {
        // As many went as came: each is one of those rewritten.
        if i - x == j - y {
            out.extend((x..i).zip(y..j));
        }
        if i < n {
            out.push((i, j));
        }
        (x, y) = (i + 1, j + 1);
    }
    out
}

/// The pairs of lines, in order, that together share the most words.
fn alike(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let words = |lines: &[String]| -> Vec<Vec<String>> { lines.iter().map(|l| words_of(l)).collect() };
    let (a, b) = (words(old), words(new));
    let width = b.len() + 1;
    let at = |i: usize, j: usize| i * width + j;
    // The most the lines from `i` and `j` on can share, and how much those two do.
    let mut best = vec![0.0f32; (a.len() + 1) * width];
    let mut shares = vec![0.0f32; best.len()];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let share = share(&a[i], &b[j]);
            shares[at(i, j)] = share;
            let with = if share >= ALIKE { share + best[at(i + 1, j + 1)] } else { 0.0 };
            best[at(i, j)] = with.max(best[at(i + 1, j)]).max(best[at(i, j + 1)]);
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let here = best[at(i, j)];
        if here <= best[at(i + 1, j)] {
            i += 1;
        } else if here <= best[at(i, j + 1)] {
            j += 1;
        } else {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        }
    }
    out
}

/// How much two lines' sorted words have in common, from 0 to 1.
fn share(a: &[String], b: &[String]) -> f32 {
    let (mut i, mut j, mut both) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => (i, j, both) = (i + 1, j + 1, both + 1),
        }
    }
    if both == 0 { 0.0 } else { 2.0 * both as f32 / (a.len() + b.len()) as f32 }
}
