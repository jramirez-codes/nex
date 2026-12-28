//! What became of each line of the base on one side of a merge.

use super::added;
use super::diff::{Hunk, hunks};
use super::words::{self, ALIKE, Content, likeness};
use std::collections::HashSet;
use std::ops::Range;

/// The most pairs of lines compared in one run of changed lines, and in all of a note's: past
/// them, only lines that say the same are one line.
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
        let changes = hunks(base, side);
        let said = [said_in(base, changes.iter().map(|h| h.a.clone())), said_in(side, changes.iter().map(|h| h.b.clone()))];
        for hunk in changes.into_iter().chain([end]) {
            while out.fates.len() < hunk.a.start {
                let kept = hunk.b.start - (hunk.a.start - out.fates.len());
                out.line(Fate::Kept(kept), next..kept);
                next = kept + 1;
            }
            for (i, j) in edited(&base[hunk.a.clone()], &side[hunk.b.clone()], &said, &mut left) {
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

/// What the lines with words say, of those in `runs`.
fn said_in(lines: &[String], runs: impl Iterator<Item = Range<usize>>) -> HashSet<&str> {
    runs.flat_map(|run| &lines[run]).filter_map(|l| words::said(l)).collect()
}

/// Which lines of `new` are lines of `old` edited, in order. Those that say the same go first,
/// so that a tick never leaves its task for one much like it; then, between them, the pairs
/// [`alike`] finds. `said` is what the changed lines of the two sides say; `left` is how many pairs may
/// still be compared.
fn edited(old: &[String], new: &[String], said: &[HashSet<&str>; 2], left: &mut usize) -> Vec<(usize, usize)> {
    if old.is_empty() || new.is_empty() {
        return Vec::new();
    }
    let (a, b) = (contents(old), contents(new));
    // (A line without words is no sign of its place.)
    fn key<'a>(lines: &'a [Content], side: usize) -> Vec<(&'a str, usize)> {
        let of = |(n, c): (usize, &'a Content)| c.says().map_or(("", 2 * n + side), |text| (text, 0));
        lines.iter().enumerate().map(of).collect()
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let end = Hunk { a: a.len()..a.len(), b: b.len()..b.len() };
    for hunk in hunks(&key(&a, 1), &key(&b, 2)).into_iter().chain([end]) {
        out.extend((i..hunk.a.start).zip(j..hunk.b.start));
        let pairs = alike(&a[hunk.a.clone()], &b[hunk.b.clone()], said, left);
        out.extend(pairs.into_iter().map(|(i, j)| (hunk.a.start + i, hunk.b.start + j)));
        (i, j) = (hunk.a.end, hunk.b.end);
    }
    out
}

/// What a pair where one line has all of the other's words weighs beside one that only shares
/// many: more than all such pairs of a run together.
const HOLDS: f64 = 10_000.0;

/// The pairs of lines, in order, that together share the most words, each of them enough: first
/// those where one line has all of the other's. A line that is still there word for word, or
/// with more to it, is no other line edited. Past the bounds there are none.
fn alike(a: &[Content], b: &[Content], [old, new]: &[HashSet<&str>; 2], left: &mut usize) -> Vec<(usize, usize)> {
    let pairs = a.len() * b.len();
    if pairs == 0 || pairs > MAX_PAIRS.min(*left) {
        return Vec::new();
    }
    *left -= pairs;
    let there = |c: &Content, in_other: &HashSet<&str>| c.says().is_some_and(|text| in_other.contains(text));
    let (gone_a, new_b): (Vec<bool>, Vec<bool>) = (a.iter().map(|c| !there(c, new)).collect(), b.iter().map(|c| !there(c, old)).collect());
    let width = b.len() + 1;
    let at = |i: usize, j: usize| i * width + j;
    let mut like = vec![(0.0, false); a.len() * width];
    let (mut held_a, mut held_b) = (vec![false; a.len()], vec![false; b.len()]);
    for i in (0..a.len()).filter(|&i| gone_a[i]) {
        for j in (0..b.len()).filter(|&j| new_b[j]) {
            like[at(i, j)] = likeness(&a[i], &b[j]);
        }
    }
    for j in 0..b.len() {
        // A line much longer than one of whose words it has all is that one only if it is no
        // other line edited: that would say more of the same.
        let edited = (0..a.len()).any(|i| like[at(i, j)].0 > ALIKE);
        for i in 0..a.len() {
            let (share, holds) = &mut like[at(i, j)];
            *holds &= !edited || *share > ALIKE;
            held_a[i] |= *holds;
            held_b[j] |= *holds;
        }
    }
    // The most the lines from `i` and `j` on can weigh.
    let mut best = vec![0.0f64; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let (share, holds) = like[at(i, j)];
            let fits = share >= ALIKE && (holds || !(held_a[i] || held_b[j]));
            let weight = f64::from(share) * if holds { HOLDS } else { 1.0 };
            let with = if fits { weight + best[at(i + 1, j + 1)] } else { 0.0 };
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
