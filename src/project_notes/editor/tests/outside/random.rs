//! A pane under random use, with an agent changing its file.
//!
//! The user's words are `m1`, `m2`, …, the agent's `t1`, `t2`, …, each written once, so where a
//! word is and whether it is still there can be told. A seed is in every message.

use std::collections::HashSet;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

/// The words of `text` that are the agent's. A merge can leave one touching what was typed
/// beside it, so they are found wherever they are.
fn agent_words(text: &str) -> HashSet<String> {
    let digits = |from: &str| from.chars().take_while(char::is_ascii_digit).collect::<String>();
    text.match_indices('t').map(|(i, _)| digits(&text[i + 1..])).filter(|n| !n.is_empty()).map(|n| format!("t{n}")).collect()
}

/// How many times the agent's `word` is in `text`.
fn times(text: &str, word: &str) -> usize {
    text.split(|c: char| !c.is_ascii_alphanumeric()).flat_map(|w| w.split('m')).filter(|w| *w == word).count()
}

struct Pane {
    e: Editor,
    /// What the file holds, and the edit count when the text was last that.
    file: String,
    saved_at: u64,
    written: u32,
    /// The agent's words that the user may take out: by an edit of their own, or because the
    /// agent did once.
    cut: HashSet<String>,
    /// Whether the text is ever saved. A step from before the last save takes theirs where the
    /// two clash, and the merge goes by lines: after a save, an undo can take out agent words
    /// (split "a t1" after "a", save, the agent appends to "a", undo: t1 is gone). So there,
    /// undo and redo aren't held to keeping them.
    saves: bool,
}

impl Pane {
    fn new(saves: bool) -> Pane {
        let file = "# Note\nfirst line\n\n- [ ] task\nlast line".to_string();
        Pane { e: Editor::new(&file), file, saved_at: 0, written: 0, cut: HashSet::new(), saves }
    }

    fn word(&mut self, of: char) -> String {
        self.written += 1;
        format!("{of}{}", self.written)
    }

    /// A column between the words of `line`, so no word is ever cut in two.
    fn gap(&self, rng: &mut Rng, line: usize) -> usize {
        let chars: Vec<char> = self.e.lines[line].chars().collect();
        let gaps: Vec<usize> = (0..=chars.len()).filter(|&i| i == chars.len() || chars[i] == ' ').collect();
        gaps[rng.below(gaps.len())]
    }

    /// The agent reads the file, adds, rewords, removes or (with `moves`) moves a line, and
    /// writes it.
    fn agent(&mut self, rng: &mut Rng, moves: bool) {
        let mut lines: Vec<String> = self.file.split('\n').map(str::to_string).collect();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(lines.len());
            match rng.below(8) {
                0 if lines.len() > 1 => _ = lines.remove(at),
                1 if moves => {
                    let other = rng.below(lines.len());
                    lines.swap(at, other);
                }
                2..=4 => {
                    let word = self.word('t');
                    lines[at] = if rng.below(2) == 0 { format!("{} {word}", lines[at]) } else { format!("{word} {}", lines[at]) };
                }
                _ => {
                    let line = format!("{} {}", self.word('t'), self.word('t'));
                    lines.insert(at, line);
                }
            }
        }
        let theirs = lines.join("\n");
        // Where the agent takes out a word (or one of two of it: a clash keeps both lines), the
        // user's undo can bring it back, and undoing on from there takes it out again.
        let fewer = agent_words(&self.file).into_iter().filter(|w| times(&theirs, w) < times(&self.file, w));
        self.cut.extend(fewer);
        let unsaved = self.e.text() != self.file;
        self.e.take_outside(&self.file, self.saved_at, &theirs, &[]);
        self.file = theirs;
        if !unsaved && self.saves {
            self.saved_at = self.e.edit_count();
        }
    }

    /// The caret is at the end of a word that is nowhere else: after a change of the file it
    /// still is, unless the word went.
    fn agent_around_the_caret(&mut self, rng: &mut Rng, at: &str) {
        let line = rng.below(self.e.lines.len());
        let text = self.e.lines[line].clone();
        let words: Vec<&str> = text.split(' ').filter(|w| w.strip_prefix(['m', 't']).is_some_and(|n| n.parse::<u32>().is_ok())).collect();
        if words.is_empty() {
            return self.agent(rng, true);
        }
        let word = words[rng.below(words.len())].to_string();
        let end = |line: &str| {
            let spaced = format!(" {line} ");
            spaced.find(&format!(" {word} ")).map(|byte| line[..byte].chars().count() + word.len())
        };
        let col = end(&text).unwrap();
        let once = |lines: &[String]| lines.iter().flat_map(|l| l.split(' ')).filter(|w| *w == word).count() == 1;
        if !once(&self.e.lines) {
            return self.agent(rng, true);
        }
        self.e.set_caret(line, col);
        // A moved line is one taken out and one put in: the caret doesn't go with it.
        self.agent(rng, false);
        let found = self.e.lines.iter().enumerate().find_map(|(i, l)| Some((i, end(l)?)));
        if let Some((line, col)) = found.filter(|_| once(&self.e.lines)) {
            assert_eq!(self.e.caret(), (line, col), "{at}: the caret left {word}: {:?}", self.e.lines);
        }
    }

    fn step(&mut self, rng: &mut Rng, at: &str) {
        let had = agent_words(&self.e.text());
        let line = rng.below(self.e.lines.len());
        // Whether the step takes text out for itself.
        let mut cuts = false;
        let op = rng.below(14);
        match op {
            0 | 1 => self.agent(rng, true),
            2 => self.agent_around_the_caret(rng, at),
            3 | 4 => {
                let col = self.gap(rng, line);
                self.e.set_caret(line, col);
                let word = self.word('m');
                self.e.insert_text(&format!(" {word}"));
            }
            5 => {
                let col = self.gap(rng, line);
                self.e.set_caret(line, col);
                self.e.enter();
                cuts = true;
            }
            6 => {
                cuts = true;
                self.e.set_caret(line, 0);
                self.e.move_to(Pos::new(line, self.e.lines[line].chars().count()), true);
                let word = self.word('m');
                self.e.insert_text(&word);
            }
            7 => {
                self.e.set_caret(line, 0);
                self.e.move_lines(rng.below(2) == 0);
            }
            8 => {
                let before = self.e.snapshot();
                if crate::project_notes::editor::model::toggle_task(&mut self.e.lines, line) {
                    self.e.push_undo(before);
                    self.e.typing = false;
                    self.e.edits += 1;
                }
            }
            9 => {
                let col = self.gap(rng, line);
                self.e.set_caret(line, col);
                let to = rng.below(self.e.lines.len());
                let col = self.gap(rng, to);
                self.e.move_to(Pos::new(to, col), true);
            }
            10..=12 => {
                cuts = self.saves;
                if op == 12 { self.e.redo() } else { self.e.undo() }
            }
            _ if self.saves => (self.file, self.saved_at) = (self.e.text(), self.e.edit_count()),
            _ => {}
        }
        self.check(&had, cuts, at);
    }

    fn check(&mut self, had: &HashSet<String>, cuts: bool, at: &str) {
        let ids: HashSet<u64> = self.e.ids.iter().copied().collect();
        assert_eq!((ids.len(), self.e.ids.len()), (self.e.lines.len(), self.e.lines.len()), "{at}: ids");
        for pos in [Some(self.e.caret), self.e.anchor].into_iter().flatten() {
            let line = self.e.lines.get(pos.line);
            assert!(line.is_some_and(|l| pos.col <= l.chars().count()), "{at}: {pos:?} is out of the text");
        }
        let now = agent_words(&self.e.text());
        if cuts {
            self.cut.extend(had.difference(&now).cloned());
        }
        for word in agent_words(&self.file) {
            let line = self.file.split('\n').find(|l| agent_words(l).contains(&word));
            assert!(now.contains(&word) || self.cut.contains(&word), "{at}: {word} of {line:?} is gone from {:?}", self.e.lines);
        }
    }

    /// Undoing everything, then redoing it, ends where it started.
    fn there_and_back(&mut self, at: &str) {
        while !self.e.redo.is_empty() {
            self.e.redo();
        }
        let text = self.e.text();
        let mut steps = 0;
        while !self.e.undo.is_empty() {
            let had = agent_words(&self.e.text());
            self.e.undo();
            steps += 1;
            self.check(&had, self.saves, &format!("{at}, undo {steps}"));
        }
        while !self.e.redo.is_empty() {
            self.e.redo();
        }
        assert_eq!(self.e.text(), text, "{at}: there and back");
    }
}

fn run(seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut pane = Pane::new(seed % 2 == 0);
        for step in 0..80 {
            pane.step(&mut rng, &format!("seed {seed}, step {step}"));
        }
        pane.there_and_back(&format!("seed {seed}"));
    }
}

#[test]
fn random_use_with_an_agent_1() {
    run(0..100);
}

#[test]
fn random_use_with_an_agent_2() {
    run(100..200);
}

#[test]
fn random_use_with_an_agent_3() {
    run(200..300);
}
