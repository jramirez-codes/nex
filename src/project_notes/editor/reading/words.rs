//! The selection as the words of a reading.
//!
//! Hidden lines, code blocks, rules and blank lines are skipped, and so is markdown syntax: list,
//! heading and quote markers, emphasis marks, link addresses and a table's pipes and dashes.
//! Filler words (articles, pronouns, auxiliaries, prepositions and the like) and lone punctuation
//! stay in the text but the reading does not stop on them.

use std::ops::Range;

use crate::project_notes::editor::model::inline::{Span, spans};
use crate::project_notes::editor::model::table::{self, unescape_pipes};
use crate::project_notes::editor::model::{LineKind, Pos, marker_len};

/// Words passed over. Negatives (not, no, never, without, nor, don't, can't…) are left out on
/// purpose: missing one flips a sentence.
const FILLER: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "i", "me", "my", "we", "us", "our", "you", "your", "he", "him", "his", "she", "her", "it",
    "its", "they", "them", "their", "who", "whom", "whose", "which", "what", "am", "is", "are", "was", "were", "be", "been", "being", "has", "have",
    "had", "having", "do", "does", "did", "will", "would", "shall", "should", "can", "could", "may", "might", "must", "and", "or", "but", "so", "if",
    "than", "then", "as", "because", "while", "when", "where", "of", "in", "on", "at", "to", "from", "for", "with", "by", "into", "onto", "about",
    "over", "under", "between", "through", "during", "up", "down", "out", "off", "there", "here", "also", "just", "very", "too", "such", "some",
    "any", "all", "each", "both", "more", "most", "other", "own", "same", "i'm", "it's", "he's", "she's", "that's", "there's", "we're", "you're",
    "they're", "i've", "we've", "you've", "they've", "i'll", "we'll", "you'll", "they'll",
];

/// Words whose final dot does not end a sentence.
const ABBREVIATIONS: &[&str] = &["Mr.", "Mrs.", "Ms.", "Dr.", "Prof.", "St.", "vs.", "e.g.", "i.e."];

/// A sentence longer than this many chars ends at its next pause.
const LONG: usize = 160;

/// A sentence longer than this many chars ends at its next word.
const TOO_LONG: usize = 240;

/// A wrapped line is at least this long, unless the next one starts in lowercase.
const WRAPPED: usize = 60;

/// A word as found on its line, before sentences are known.
struct Token {
    line: usize,
    cols: Range<usize>,
    text: String,
    key: bool,
    /// The first word of a line that doesn't carry on from the one before.
    starts_block: bool,
}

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
        let mut tokens = tokens(lines, kinds, from, to, hidden).into_iter().peekable();
        let mut words: Vec<Word> = Vec::new();
        let mut sentences = Vec::new();
        let mut sentence = Vec::new();
        let mut len = 0;
        while let Some(token) = tokens.next() {
            len += token.text.chars().count() + 1;
            let end = ends_sentence(&token.text)
                || (len > LONG && token.text.ends_with([',', ';', ':', '—', '–']))
                || len > TOO_LONG
                || tokens.peek().is_none_or(|next| next.starts_block);
            sentence.push(token);
            if !end {
                continue;
            }
            len = 0;
            if !sentence.iter().any(|t| t.key) {
                if let Some(last) = sentence.iter_mut().rev().find(|t| t.text.contains(char::is_alphanumeric)) {
                    last.key = true;
                }
            }
            if sentence.iter().any(|t| t.key) {
                let first = words.len();
                let at = sentences.len();
                words.extend(sentence.drain(..).map(|t| Word {
                    weight: weight(&t.text, t.key),
                    line: t.line,
                    cols: t.cols,
                    sentence: at,
                    key: t.key,
                }));
                sentences.push(first..words.len());
            }
            sentence.clear();
        }
        if words.is_empty() {
            return None;
        }
        let mean = words.iter().map(|w| w.weight).sum::<f32>() / words.len() as f32;
        Some(Script { words, sentences, mean })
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

/// The words of the selection, line by line, each marked as filler or not.
fn tokens(lines: &[String], kinds: &[LineKind], from: Pos, to: Pos, hidden: impl Fn(usize) -> bool) -> Vec<Token> {
    let mut out = Vec::new();
    // The last line with words to show: its number, kind, and whether it may run on into the next.
    let mut before: Option<(usize, LineKind, bool)> = None;
    for (line, (source, &kind)) in lines.iter().zip(kinds).enumerate().take(to.line + 1).skip(from.line) {
        if hidden(line) || matches!(kind, LineKind::Fence | LineKind::Code | LineKind::Rule | LineKind::TableRule | LineKind::Blank) {
            continue;
        }
        let shown = shown(source, kind);
        let text: String = shown.iter().map(|(c, _)| c).collect();
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let lowercase = text.starts_with(char::is_lowercase);
        let joins = matches!(kind, LineKind::Paragraph | LineKind::Quote)
            && before.is_some_and(|(n, k, runs_on)| n + 1 == line && k == kind && (lowercase || runs_on));
        before = Some((line, kind, text.chars().count() >= WRAPPED && !ends_with_stop(text, ".!?:")));

        let mut starts_block = !joins;
        for run in shown.split(|(c, _)| c.is_whitespace()) {
            let (Some((_, first)), Some((_, last))) = (run.first(), run.last()) else {
                continue;
            };
            let cols = first.start..last.end;
            if (line == from.line && cols.end <= from.col) || (line == to.line && cols.start >= to.col) {
                continue;
            }
            let text: String = run.iter().map(|(c, _)| c).collect();
            let key = !is_filler(&text);
            out.push(Token { line, cols, text, key, starts_block });
            starts_block = false;
        }
    }
    out
}

/// The chars a line shows, each with the source chars it stands for.
fn shown(line: &str, kind: LineKind) -> Vec<(char, Range<usize>)> {
    let mut out = Vec::new();
    // Adds the chars of `spans`, whose columns count from `at`.
    let add = |out: &mut Vec<(char, Range<usize>)>, spans: Vec<Span>, at: usize| {
        for span in spans {
            for (i, c) in span.text.chars().enumerate() {
                let src = if span.arrow { span.src.clone() } else { span.src.start + i..span.src.start + i + 1 };
                out.push((c, at + src.start..at + src.end));
            }
        }
    };
    if !kind.is_table() {
        let marker = marker_len(line, kind);
        let text: String = line.chars().skip(marker).collect();
        add(&mut out, spans(&text), marker);
        return out;
    }
    let mut end = None;
    for cell in table::cells(line).into_iter().filter(|c| !c.is_empty()) {
        // A space between cells keeps their words apart.
        if let Some(at) = end {
            out.push((' ', at..at));
        }
        let text: String = line.chars().skip(cell.start).take(cell.len()).collect();
        add(&mut out, unescape_pipes(spans(&text)), cell.start);
        end = Some(cell.end);
    }
    out
}

/// Whether the reading passes over `word`.
fn is_filler(word: &str) -> bool {
    let word = word.to_lowercase().replace('’', "'");
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    word.is_empty() || FILLER.contains(&word)
}

/// Whether `text` ends in one of `stops`, closing quotes and brackets aside.
fn ends_with_stop(text: &str, stops: &str) -> bool {
    text.trim_end_matches(['"', '\'', '”', '’', ')', ']']).ends_with(|c| stops.contains(c))
}

/// Whether a sentence ends after `word`.
fn ends_sentence(word: &str) -> bool {
    let mut chars = word.chars();
    let initial = matches!((chars.next(), chars.next(), chars.next()), (Some(c), Some('.'), None) if c.is_uppercase());
    ends_with_stop(word, ".!?…") && !initial && !ABBREVIATIONS.contains(&word)
}

/// How long `word` is held: by its length if it matters, and longer at a stop or a pause.
fn weight(word: &str, key: bool) -> f32 {
    let base = if key { word.chars().count() + 2 } else { 2 };
    let pause = if ends_with_stop(word, ".!?…") {
        6
    } else if word.ends_with([',', ';', ':']) {
        3
    } else {
        0
    };
    (base + pause) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_notes::editor::model::{classify, lines_of};

    const ALL: (Pos, Pos) = (Pos { line: 0, col: 0 }, Pos { line: usize::MAX - 1, col: usize::MAX });

    fn script_in(text: &str, from: Pos, to: Pos, hidden: impl Fn(usize) -> bool) -> Option<Script> {
        let lines = lines_of(text);
        let kinds = classify(&lines);
        Script::of(&lines, &kinds, from, to, hidden)
    }

    fn script(text: &str) -> Script {
        script_in(text, ALL.0, ALL.1, |_| false).unwrap()
    }

    fn texts(text: &str, script: &Script) -> Vec<String> {
        let lines = lines_of(text);
        script.words.iter().map(|w| lines[w.line].chars().skip(w.cols.start).take(w.cols.len()).collect()).collect()
    }

    /// The words of the selection, as they are in the source.
    fn words(text: &str, from: Pos, to: Pos) -> Vec<String> {
        script_in(text, from, to, |_| false).map(|s| texts(text, &s)).unwrap_or_default()
    }

    fn all(text: &str) -> Vec<String> {
        words(text, ALL.0, ALL.1)
    }

    fn keys(text: &str) -> Vec<String> {
        let s = script(text);
        texts(text, &s).into_iter().zip(&s.words).filter(|(_, w)| w.key).map(|(t, _)| t).collect()
    }

    fn sentences(text: &str) -> usize {
        script(text).sentences.len()
    }

    #[test]
    fn filler_is_passed_over_and_negatives_are_not() {
        assert_eq!(keys("The cat is not on a mat"), ["cat", "not", "mat"]);
        assert_eq!(keys("never without don’t"), ["never", "without", "don’t"]);
        assert_eq!(keys("The it’s \"the,\" — → | end"), ["end"]);
    }

    #[test]
    fn markers_are_in_no_word() {
        let text = "# Plan\n- [ ] call **Bob** now\n> quoted\n1. first";
        assert_eq!(all(text), ["Plan", "call", "Bob", "now", "quoted", "first"]);
        let cols: Vec<_> = script(text).words.iter().map(|w| w.cols.clone()).collect();
        assert_eq!(cols, [2..6, 6..10, 13..16, 19..22, 2..8, 3..8]);
    }

    #[test]
    fn inline_markdown() {
        let s = script("**bo**ld");
        assert_eq!((s.words.len(), s.words[0].cols.clone()), (1, 2..8));
        assert_eq!(all("see [the docs](http://x.y) `cargo run`"), ["see", "the", "docs", "cargo", "run"]);
        assert_eq!(all("a -> b"), ["a", "->", "b"]);
        assert_eq!(sentences("a -> b"), 1);
        assert_eq!(keys("go -> b"), ["go", "b"]);
    }

    #[test]
    fn code_rules_and_nothing() {
        assert_eq!(all("one\n```\ntwo\n```\n---\n\nthree"), ["one", "three"]);
        assert!(script_in("```\ntwo\n```", ALL.0, ALL.1, |_| false).is_none());
        assert!(script_in("one   two", Pos::new(0, 3), Pos::new(0, 6), |_| false).is_none());
        assert!(script_in("— | ...", ALL.0, ALL.1, |_| false).is_none());
        assert_eq!(all("One. — \nTwo"), ["One.", "Two"]);
    }

    #[test]
    fn a_table_is_read_cell_by_cell() {
        let text = "|Name|Done|\n|---|---|\n| x\\|y **bo**ld |  | z |\n|a|b|";
        assert_eq!(all(text), ["Name", "Done", "x\\|y", "bo**ld", "z", "a", "b"]);
        let s = script(text);
        let cols: Vec<_> = s.words.iter().map(|w| (w.line, w.cols.clone())).collect();
        assert_eq!(cols, [(0, 1..5), (0, 6..10), (2, 2..6), (2, 9..15), (2, 21..22), (3, 1..2), (3, 3..4)]);
        assert_eq!(s.sentences.len(), 3);
    }

    #[test]
    fn hidden_lines_are_skipped() {
        let text = "one\ntwo\nthree";
        let s = script_in(text, ALL.0, ALL.1, |l| l == 1).unwrap();
        assert_eq!(texts(text, &s), ["one", "three"]);
    }

    #[test]
    fn selection_edges() {
        let text = "alpha beta gamma\ndelta epsilon";
        assert_eq!(words(text, Pos::new(0, 8), Pos::new(1, 2)), ["beta", "gamma", "delta"]);
        assert_eq!(words(text, Pos::new(0, 5), Pos::new(0, 11)), ["beta"]);
        assert_eq!(words(text, Pos::new(0, 10), Pos::new(1, 6)), ["gamma", "delta"]);
    }

    #[test]
    fn splitting_sentences() {
        assert_eq!(sentences("One two. Three four."), 2);
        assert_eq!(sentences("He said \"go.\" Then left"), 2);
        assert_eq!(sentences("Dr. Who left."), 1);
        assert_eq!(sentences("J. Smith, e.g. this one."), 1);
        assert_eq!(sentences("- one\n- two"), 2);
        assert_eq!(sentences("# Title\ntext"), 2);
        assert_eq!(sentences("Short line\nwraps here"), 1);
        assert_eq!(sentences("Short line\nStarts anew"), 2);
        assert_eq!(sentences("> quoted words\n>\n> more"), 2);
        let long = "This line is long enough to have been wrapped by hand somewhere\nHere it goes on.";
        assert_eq!(sentences(long), 1);
        assert_eq!(sentences(&"word ".repeat(60)), 2);
        assert_eq!(sentences(&"word, ".repeat(50)), 2);
    }

    #[test]
    fn every_sentence_has_a_stop() {
        assert_eq!(keys("It is."), ["is."]);
    }

    #[test]
    fn weights_and_holds() {
        let w: Vec<f32> = script("cat horses cat. cat, the").words.iter().map(|w| w.weight).collect();
        assert_eq!(w, [5.0, 8.0, 12.0, 9.0, 2.0]);

        let s = script("The quick brown fox, it jumps. Over the lazy dog.");
        let first = s.key_from(0).unwrap();
        let total: f64 = std::iter::successors(Some(first), |i| s.key_from(i + 1)).map(|i| s.hold(i, 300)).sum();
        let mean = s.words.iter().map(|w| w.weight).sum::<f32>() / s.words.len() as f32;
        let weights: f32 = s.words[first..].iter().map(|w| w.weight).sum();
        assert!((total - f64::from(weights / mean) * 0.2).abs() < 1e-6);
        assert!((s.hold(first, 600) * 2.0 - s.hold(first, 300)).abs() < 1e-9);
    }

    #[test]
    fn columns_count_chars() {
        let s = script("Élan vital — ça va");
        let cols: Vec<_> = s.words.iter().map(|w| w.cols.clone()).collect();
        assert_eq!(cols, [0..4, 5..10, 11..12, 13..15, 16..18]);
    }
}
