//! Which parts of a note an agent moved, for [`fresh`](super::fresh): an item goes with what is
//! nested under it, and a heading or the items it went past stayed where they were.

use super::fresh::line_hash;
use super::text::checkbox;
use std::collections::HashMap;

/// Lines that are in both texts, `len` from `old` and from `new` on. Of a task ticked or
/// unticked meanwhile the line differs.
pub(super) struct Run {
    pub(super) old: usize,
    pub(super) new: usize,
    pub(super) len: usize,
    weight: u64,
}

/// What stayed, in order, and what moved.
#[derive(Default)]
pub(super) struct Moves {
    pub(super) kept: Vec<Run>,
    pub(super) moved: Vec<Run>,
}

/// What counts for more stays: one heading over any number of items, one item or paragraph over
/// any number of lines inside others.
const HEADING: u64 = 1 << 40;
const TOP: u64 = 1 << 20;
/// A paragraph, table or code block: of one and an item that changed places, the item moved.
const BLOCK: u64 = TOP + 1;

/// With more parts than this none is taken to have moved: finding out takes their number squared.
const MOST: usize = 10_000;

/// What moved between `old`, the hashes of a text's lines, and `new`, those of `texts`. Only
/// parts that are once in each count: of equal ones it can't be told which went where.
///
/// Of two neighbouring items that changed places either can have moved; it is taken to be the one
/// that went up.
pub(super) fn find(old: &[u64], new: &[u64], texts: &[&str]) -> Moves {
    let mut parts =
        Parts { old, new, texts, fences: fences(texts), old_at: places(old), new_at: places(new), used: vec![false; old.len()], runs: Vec::new() };
    parts.walk(0, texts.len(), true);
    let runs = parts.runs;
    if runs.len() > MOST || runs.is_sorted_by_key(|r| r.old) {
        return Moves::default();
    }
    let stays = heaviest_in_order(&runs);
    let mut moves = Moves::default();
    for (run, stays) in runs.into_iter().zip(stays) {
        if stays { moves.kept.push(run) } else { moves.moved.push(run) }
    }
    moves
}

/// Which of `runs`, in the order of the new text, are in the heaviest part of them that is in
/// the old text's order too.
fn heaviest_in_order(runs: &[Run]) -> Vec<bool> {
    // The heaviest that ends in each, and the one before it there.
    let mut best: Vec<(u64, Option<usize>)> = Vec::with_capacity(runs.len());
    for (j, run) in runs.iter().enumerate() {
        // The last of equally heavy ones: what came to stand above it is what moved.
        let before = (0..j).filter(|&i| runs[i].old < run.old).max_by_key(|&i| best[i].0);
        best.push((run.weight + before.map_or(0, |i| best[i].0), before));
    }
    let mut stays = vec![false; runs.len()];
    let mut at = (0..runs.len()).max_by_key(|&i| best[i].0);
    while let Some(i) = at {
        stays[i] = true;
        at = best[i].1;
    }
    stays
}

fn places(lines: &[u64]) -> HashMap<u64, Vec<usize>> {
    let mut at: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        at.entry(*line).or_default().push(i);
    }
    at
}

/// For each line the number (from 1) of the fenced code block it is in, fences included; 0
/// outside one.
fn fences(texts: &[&str]) -> Vec<usize> {
    let (mut inside, mut count) = (false, 0);
    let number = |line: &&str| {
        let t = line.trim_start();
        let fence = t.starts_with("```") || t.starts_with("~~~");
        if fence && !inside {
            count += 1;
        }
        let block = if inside || fence { count } else { 0 };
        inside ^= fence;
        block
    };
    texts.iter().map(number).collect()
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn is_item(line: &str) -> bool {
    let t = line.trim_start();
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let rest = if digits > 0 { t[digits..].strip_prefix(['.', ')']) } else { t.strip_prefix(['-', '*', '+']) };
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// How many columns `line` is indented.
fn indent(line: &str) -> usize {
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// The hash of the task `line` with its box ticked, or unticked if it is.
fn other_tick(line: &str) -> Option<u64> {
    let mark = if checkbox(line)? { ' ' } else { 'x' };
    let (marker, rest) = line.split_once('[')?;
    Some(line_hash(&format!("{marker}[{mark}{}", rest.get(1..)?)))
}

/// Have the `pieces` of a part that was changed weigh `weight` together, as the whole would: most
/// of it on the item's own line if that is the first of them (`by_first_line`), else evenly.
fn share(pieces: &mut [Run], weight: u64, by_first_line: bool) {
    let count = pieces.len() as u64;
    let Some((first, rest)) = pieces.split_first_mut() else { return };
    let each = if by_first_line { 1 } else { (weight / count).max(1) };
    rest.iter_mut().for_each(|run| run.weight = each);
    first.weight = weight.saturating_sub(each * (count - 1)).max(1);
}

struct Parts<'a> {
    old: &'a [u64],
    new: &'a [u64],
    texts: &'a [&'a str],
    fences: Vec<usize>,
    old_at: HashMap<u64, Vec<usize>>,
    new_at: HashMap<u64, Vec<usize>>,
    /// The lines of `old` that are in `runs`.
    used: Vec<bool>,
    runs: Vec<Run>,
}

impl Parts<'_> {
    /// Find the parts of the lines from `i` to `end` in the old text: each as a whole, or else
    /// what it is made of.
    fn walk(&mut self, mut i: usize, end: usize, top: bool) {
        while i < end {
            if is_blank(self.texts[i]) {
                i += 1;
                continue;
            }
            let prose = self.fences[i] == 0;
            let item = prose && is_item(self.texts[i]);
            let weight = match top {
                _ if prose && is_heading(self.texts[i]) => HEADING,
                true if item => TOP,
                true => BLOCK,
                false => 1,
            };
            let stop = self.end_of(i, end);
            if !self.pair(i, stop - i, weight) && stop - i > 1 {
                let first = self.runs.len();
                let by_first_line = item && self.pair(i, 1, 1);
                if item {
                    self.walk(i + 1, stop, false);
                } else {
                    for line in i..stop {
                        self.pair(line, 1, 1);
                    }
                }
                if top {
                    share(&mut self.runs[first..], weight, by_first_line);
                }
            }
            i = stop;
        }
    }

    /// Where the part that starts at line `i` ends: an item with all that is nested under it, a
    /// paragraph or table, a code block, or a heading's line.
    fn end_of(&self, i: usize, end: usize) -> usize {
        if self.fences[i] != 0 {
            return (i..end).find(|&j| self.fences[j] != self.fences[i]).unwrap_or(end);
        }
        if is_heading(self.texts[i]) {
            return i + 1;
        }
        if !is_item(self.texts[i]) {
            return (i + 1..end).find(|&j| !self.goes_on(j)).unwrap_or(end);
        }
        let depth = indent(self.texts[i]);
        let mut stop = i + 1;
        for j in i + 1..end {
            let same_fence = self.fences[j] != 0 && self.fences[j] == self.fences[j - 1];
            let blank = is_blank(self.texts[j]);
            if same_fence || (!blank && (indent(self.texts[j]) > depth || self.goes_on(j))) {
                stop = j + 1;
            } else if !blank {
                break;
            }
        }
        stop
    }

    /// Whether line `j` is a paragraph's, and goes on from the line before it.
    fn goes_on(&self, j: usize) -> bool {
        let (line, before) = (self.texts[j], self.texts[j - 1]);
        let prose = self.fences[j] == 0 && self.fences[j - 1] == 0;
        prose && !is_blank(line) && !is_blank(before) && !is_item(line) && !is_heading(line)
    }

    /// Take the `len` lines from `new` on as a part, if they are once in each text, and so is one
    /// of them by itself.
    fn pair(&mut self, new: usize, len: usize, weight: u64) -> bool {
        if is_blank(self.texts[new]) {
            return false;
        }
        let lines = &self.new[new..new + len];
        let ticked = if len == 1 && self.fences[new] == 0 { other_tick(self.texts[new]) } else { None };
        let only = |text: &[u64], at: &HashMap<u64, Vec<usize>>| {
            let starts = [Some(lines[0]), ticked].into_iter().flatten().filter_map(|hash| at.get(&hash)).flatten().copied();
            let mut found = starts.filter(|&i| len == 1 || text[i..].starts_with(lines));
            found.next().filter(|_| found.next().is_none())
        };
        let (Some(old), Some(_)) = (only(self.old, &self.old_at), only(self.new, &self.new_at)) else { return false };
        // Lines that are each there more often can come to stand like this elsewhere.
        let once = |hash: &u64| [&self.old_at, &self.new_at].iter().all(|at| at.get(hash).is_some_and(|at| at.len() == 1));
        let known = len == 1 || lines.iter().any(once);
        let used = &mut self.used[old..old + len];
        if !known || used.contains(&true) {
            return false;
        }
        used.fill(true);
        self.runs.push(Run { old, new, len, weight });
        true
    }
}
