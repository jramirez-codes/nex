//! The copies of each word in two texts, and those that outside changes took out: with them undo
//! tells whether a step holds words of mine that would be lost with it. Copies, not words: one
//! elsewhere in the note is no copy of the one I replaced.

use std::collections::HashMap;

/// The words of a line, without what is around them.
pub(super) fn words_of(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// What one text has beyond another.
pub(super) struct Beyond<'t, 'a> {
    /// Its lines the other lacks, each as often as it lacks it.
    pub(super) lines: Vec<&'t String>,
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
        let others = other.iter().filter(|l| take(l));

        let mut more = HashMap::new();
        for (line, by) in lines.iter().copied().map(|l| (l, 1)).chain(others.map(|l| (l, -1))) {
            words_of(line).for_each(|w| *more.entry(w).or_default() += by);
        }
        Beyond { lines, more }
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
