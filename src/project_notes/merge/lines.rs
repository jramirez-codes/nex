//! What became of each line of the base on one side of a merge.

use super::added;
use super::diff::{Hunk, hunks};
use super::words::{ALIKE, Content, share};
use std::ops::Range;

/// The most pairs of lines compared in one run of changed lines, and in all of a note's: past
/// them, only lines at the same place of a run are.
const MAX_PAIRS: usize = 10_000;
const MAX_PAIRS_IN_ALL: usize = 60_000;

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
        let mut left = MAX_PAIRS_IN_ALL;
        let end = Hunk { a: base.len()..base.len(), b: side.len()..side.len() };
        for hunk in hunks(base, side).into_iter().chain([end]) {
            while out.fates.len() < hunk.a.start {
                let kept = hunk.b.start - (hunk.a.start - out.fates.len());
                out.line(Fate::Kept(kept), next..kept);
                next = kept + 1;
            }
            for (i, j) in edited(&base[hunk.a.clone()], &side[hunk.b.clone()], &mut left) {
                let (i, j) = (hunk.a.start + i, hunk.b.start + j);
                while out.fates.len() < i {
                    out.line(Fate::Gone, next..next);
                }
                // Blanks at the end of a line are no edit of it.
                let same = base[i].trim_end() == side[j].trim_end();
                out.line(if same { Fate::Kept(j) } else { Fate::Edited(j) }, next..j);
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

    /// The lines of the base that went where the ones in gap `gap` came.
    pub fn replaced(&self, gap: usize) -> Range<usize> {
        let gone = self.fates[..gap].iter().rev().take_while(|f| **f == Fate::Gone).count();
        gap - gone..gap
    }

    /// Lines put in where others went can as well stand before any of those: put the ones that
    /// `other` has there too beside its own. `lines` and `others` are the two sides' lines.
    pub fn align(&mut self, lines: &[String], other: &Side, others: &[String]) {
        for gap in 1..self.gaps.len() {
            if self.gaps[gap].is_empty() || self.fates[gap - 1] != Fate::Gone {
                continue;
            }
            let first = self.gaps[gap].start;
            let mut run = None;
            for at in self.replaced(gap).filter(|&at| !other.gaps[at].is_empty()) {
                let run = run.get_or_insert_with(|| added::Run::of(&lines[self.gaps[gap].clone()]));
                let (from, to) = (self.gaps[gap].start, first + run.shared(&others[other.gaps[at].clone()]));
                if to > from {
                    self.gaps[at] = from..to;
                    self.gaps[gap].start = to;
                }
            }
        }
    }

    /// The gap with what replaced line `line`, which is gone.
    pub fn replacement(&self, line: usize) -> usize {
        line + self.fates[line..].iter().take_while(|f| **f == Fate::Gone).count()
    }
}

fn contents(lines: &[String]) -> Vec<Content<'_>> {
    lines.iter().map(|l| Content::of(l)).collect()
}

/// Which lines of `new` are lines of `old` edited, in order: the pairs that together share the
/// most words, each of them enough. `left` is how many pairs may still be compared.
fn edited(old: &[String], new: &[String], left: &mut usize) -> Vec<(usize, usize)> {
    let pairs = old.len() * new.len();
    if pairs == 0 {
        return Vec::new();
    }
    let (a, b) = (contents(old), contents(new));
    if pairs > MAX_PAIRS.min(*left) {
        return (0..a.len().min(b.len())).filter(|&i| share(&a[i], &b[i]) >= ALIKE).map(|i| (i, i)).collect();
    }
    *left -= pairs;
    let width = b.len() + 1;
    let at = |i: usize, j: usize| i * width + j;
    // The most the lines from `i` and `j` on can share.
    let mut best = vec![0.0f32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let share = share(&a[i], &b[j]);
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
