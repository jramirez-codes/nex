//! The selection as the words of a reading.

use std::ops::Range;

use crate::project_notes::editor::model::{LineKind, Pos};

/// A word of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub line: usize,
    /// Its chars in the source line, without the markdown around it.
    pub cols: Range<usize>,
    /// The sentence it is in, an index into [`Script::sentences`].
    pub sentence: usize,
    /// It matters: the reading stops on it. The others are passed over.
    pub key: bool,
    /// How long it is held, relative to the other words.
    pub weight: f32,
}

/// The words of a selection, in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    /// Never empty.
    pub words: Vec<Word>,
    /// Ranges of `words`, one after another and none empty, each with a word that matters.
    pub sentences: Vec<Range<usize>>,
    /// The words' average weight, so the chosen speed holds for any text.
    mean: f32,
}

impl Script {
    /// The words of `lines` (of `kinds`) from `from` to `to`, leaving out the lines that are
    /// `hidden`. `None` when there is none to read.
    pub fn of(lines: &[String], kinds: &[LineKind], from: Pos, to: Pos, hidden: impl Fn(usize) -> bool) -> Option<Script> {
        // Stand-in: every run of non-spaces is a word that matters, and a line is a sentence.
        let _ = (kinds, from.col, to.col);
        let mut words = Vec::new();
        let mut sentences = Vec::new();
        for line in (from.line..=to.line).filter(|l| !hidden(*l)) {
            let first = words.len();
            let chars: Vec<char> = lines[line].chars().collect();
            let mut col = 0;
            for run in chars.split(|c| c.is_whitespace()) {
                if !run.is_empty() {
                    words.push(Word { line, cols: col..col + run.len(), sentence: sentences.len(), key: true, weight: 1.0 });
                }
                col += run.len() + 1;
            }
            if words.len() > first {
                sentences.push(first..words.len());
            }
        }
        (!words.is_empty()).then_some(Script { words, sentences, mean: 1.0 })
    }

    /// The first word that matters from word `from` on.
    pub fn key_from(&self, from: usize) -> Option<usize> {
        (from..self.words.len()).find(|i| self.words[*i].key)
    }

    /// How long word `at` stays lit at `wpm`, in seconds: its own time and that of the words
    /// passed over on the way to the next that matters.
    pub fn hold(&self, at: usize, wpm: u32) -> f64 {
        let next = self.key_from(at + 1).unwrap_or(self.words.len());
        let units: f32 = self.words[at..next].iter().map(|w| w.weight).sum();
        f64::from(units / self.mean) * 60.0 / f64::from(wpm)
    }
}
