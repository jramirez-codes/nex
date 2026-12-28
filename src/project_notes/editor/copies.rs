//! The copies of each word in two texts, and those that outside changes took out: with them undo
//! tells whether a step holds words of mine that would be lost with it. Copies, not words: one
//! elsewhere in the note is no copy of the one I replaced.

use std::collections::HashMap;

use crate::project_notes::merge::unmarked;

/// The words of a line, without what is around them.
pub(super) fn words_of(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// The most pairs of lines [`pair`] compares.
const MAX_LOOKED: usize = 10_000;

/// Pair each of the lines `short` of `least` words or more, given by their words, with one of
/// `long` that is that line with more to it (see [`has_more`]). `of_short` and `of_long` have the
/// pairs, also those from before.
fn pair(least: usize, short: &[Vec<&str>], long: &[Vec<&str>], of_short: &mut [Option<usize>], of_long: &mut [Option<usize>]) {
    let mut with: HashMap<&str, Vec<usize>> = HashMap::new();
    for (j, words) in long.iter().enumerate().filter(|(j, _)| of_long[*j].is_none()) {
        words.iter().for_each(|w| with.entry(w).or_default().push(j));
    }
    // The longest first: a shorter one may be the start of its line too.
    let mut order: Vec<usize> = (0..short.len()).filter(|i| of_short[*i].is_none() && short[*i].len() >= least).collect();
    order.sort_by_key(|i| std::cmp::Reverse(short[*i].len()));
    let mut left = MAX_LOOKED;
    for i in order {
        let none = Vec::new();
        let near = short[i].iter().map(|w| with.get(w).unwrap_or(&none)).min_by_key(|near| near.len()).unwrap_or(&none);
        left = left.saturating_sub(near.len());
        if left == 0 {
            break;
        }
        let same = near.iter().copied().filter(|j| of_long[*j].is_none() && has_more(&short[i], &long[*j]));
        if let Some(j) = same.min_by_key(|j| long[*j].len()) {
            (of_short[i], of_long[j]) = (Some(j), Some(i));
        }
    }
}

/// Whether the line of the words `more` is that of `words` with more to it: it starts with them,
/// or has two or more, in their order, and not many besides.
fn has_more(words: &[&str], more: &[&str]) -> bool {
    let mut rest = more.iter();
    more.starts_with(words) || (words.len() >= 2 && more.len() < 3 * words.len() && words.iter().all(|w| rest.any(|m| m == w)))
}

/// What one text has beyond another.
pub(super) struct Beyond<'t, 'a> {
    /// Its lines the other lacks, each as often as it lacks it.
    pub(super) lines: Vec<&'t String>,
    /// The other's lines it lacks.
    others: Vec<&'a String>,
    /// Of each word of a line only one of them has, how many copies more than the other.
    more: HashMap<&'a str, i64>,
}

impl<'t: 'a, 'a> Beyond<'t, 'a> {
    pub(super) fn of(text: &'t [String], other: &'a [String]) -> Beyond<'t, 'a> {
        // Most of a note is the same in both.
        let head = text.iter().zip(other).take_while(|(a, b)| a == b).count();
        let (text, other) = (&text[head..], &other[head..]);
        let tail = text.iter().rev().zip(other.iter().rev()).take_while(|(a, b)| a == b).count();
        let (text, other) = (&text[..text.len() - tail], &other[..other.len() - tail]);

        let mut left: HashMap<&str, usize> = HashMap::new();
        for line in other {
            *left.entry(line).or_default() += 1;
        }
        let mut take = |line: &str| left.get_mut(line).filter(|n| **n > 0).map(|n| *n -= 1).is_some();
        let lines: Vec<&'t String> = text.iter().filter(|l| !take(l)).collect();
        let others: Vec<&'a String> = other.iter().filter(|l| take(l)).collect();

        let mut more = HashMap::new();
        for (line, by) in lines.iter().copied().map(|l| (l, 1)).chain(others.iter().copied().map(|l| (l, -1))) {
            words_of(line).for_each(|w| *more.entry(w).or_default() += by);
        }
        Beyond { lines, others, more }
    }

    /// Its [`lines`](Self::lines), each with the words that are gone with it: all, unless the other
    /// has that line with another mark or with more or fewer words; then those that one lacks. A
    /// line there stands for one here.
    pub(super) fn gone(&self) -> Vec<(&'t String, Vec<&'t str>)> {
        fn says(line: &str) -> Vec<&str> {
            words_of(unmarked(line)).collect()
        }
        let lines: Vec<Vec<&'t str>> = self.lines.iter().map(|l| says(l)).collect();
        let others: Vec<Vec<&str>> = self.others.iter().map(|l| says(l)).collect();
        let (mut there, mut taken) = (vec![None; lines.len()], vec![None; others.len()]);
        pair(1, &lines, &others, &mut there, &mut taken);
        // (One word of a line, by itself, is hardly that line.)
        pair(2, &others, &lines, &mut taken, &mut there);
        let gone = |(i, line): (usize, &&'t String)| match there[i] {
            Some(o) => (*line, lines[i].iter().copied().filter(|w| !others[o].contains(w)).collect()),
            None => (*line, words_of(line).collect()),
        };
        self.lines.iter().enumerate().map(gone).collect()
    }

    /// How many more copies of `word` it has; fewer when below 0.
    pub(super) fn copies(&self, word: &str) -> i64 {
        self.more.get(word).copied().unwrap_or(0)
    }

    /// The words it has more copies of, and how many.
    pub(super) fn words(&self) -> impl Iterator<Item = (&'a str, i64)> + '_ {
        self.more.iter().map(|(w, n)| (*w, *n)).filter(|(_, n)| *n > 0)
    }
}

/// The copies of words that outside changes took out of the file or, below 0, put in: by word,
/// each with the number of the change, oldest first.
#[derive(Default)]
pub(super) struct Taken(HashMap<String, Vec<(u64, i64)>>);

impl Taken {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Change `number` made `base` into `theirs`.
    pub(super) fn note(&mut self, number: u64, base: &[String], theirs: &[String]) {
        for (word, copies) in Beyond::of(base, theirs).more.into_iter().filter(|(_, n)| *n != 0) {
            self.0.entry(word.to_string()).or_default().push((number, copies));
        }
    }

    /// Forget the changes before number `first`: no step lacks them.
    pub(super) fn forget_before(&mut self, first: u64) {
        self.0.retain(|_, changes| {
            changes.retain(|(number, _)| *number >= first);
            !changes.is_empty()
        });
    }

    /// How many copies of `word` the changes from number `from` on took out, all in all; below 0,
    /// put in.
    pub(super) fn since(&self, from: u64, word: &str) -> i64 {
        let changes = self.0.get(word).map_or(&[][..], Vec::as_slice);
        changes.iter().rev().take_while(|(number, _)| *number >= from).map(|(_, n)| n).sum()
    }
}
