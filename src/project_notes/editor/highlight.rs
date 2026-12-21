//! Syntax colours for a note's fenced code blocks, from the Changes pane's highlighter
//! (`crate::git_diff::syntax`: syntect with two-face's syntaxes, coloured from the terminal
//! palette as the diff is). Each block's colours are kept with the parser's state at every
//! line, so an edit is re-read from the edited line only until the state is what it was
//! before. One layout reads at most [`LINE_BUDGET`] lines; the rest keep their old colours
//! until the next one ([`Highlights::pending`]).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use egui::Color32;

use crate::git_diff::syntax::{Stream, Token, syntax_for_lang};
use crate::git_diff::view::diff::token_color;
use crate::ui::theme::Theme;

/// One line's coloured stretches: char ranges of the line, each with its colour. Chars in no
/// range keep the code's plain colour.
pub type LineColors = Vec<(Range<usize>, Color32)>;

/// Every kind of token, to read off the colours a theme gives them.
const TOKENS: [Token; 10] = [
    Token::Keyword,
    Token::String,
    Token::Comment,
    Token::Number,
    Token::Constant,
    Token::Function,
    Token::Type,
    Token::Attribute,
    Token::Operator,
    Token::Punct,
];

/// The most lines one layout highlights (about 10 ms of Rust in an optimised build).
pub const LINE_BUDGET: usize = 64;

/// One line of a kept block.
struct Line {
    text: String,
    /// The parser's state before and after the line when it was last coloured.
    read: Option<(Arc<Stream>, Arc<Stream>)>,
}

/// A code block's colours, and what is needed to bring them up to date after an edit.
#[derive(Default)]
struct Block {
    /// The language as written.
    lang: String,
    /// A hash of the theme's token colours.
    theme: u64,
    lines: Vec<Line>,
    colors: Arc<Vec<LineColors>>,
}

impl Block {
    /// How many lines at the start and at the end `lines` shares with the block's.
    fn shared(&self, lines: &[String]) -> (usize, usize) {
        let head = self.lines.iter().zip(lines).take_while(|(a, b)| a.text == **b).count();
        let most = self.lines.len().min(lines.len()) - head;
        let tail = self.lines.iter().rev().zip(lines.iter().rev()).take(most).take_while(|(a, b)| a.text == **b).count();
        (head, tail)
    }

    /// Take `lines` as the block's text. Unchanged lines keep their state and colours.
    fn retext(&mut self, lines: &[String]) {
        let (head, tail) = self.shared(lines);
        let (old, new) = (head..self.lines.len() - tail, head..lines.len() - tail);
        if old.is_empty() && new.is_empty() {
            return;
        }
        Arc::make_mut(&mut self.colors).splice(old.clone(), new.clone().map(|_| LineColors::new()));
        self.lines.splice(old, lines[new].iter().map(|text| Line { text: text.clone(), read: None }));
    }
}

/// The colours of the code blocks of one note, kept per block.
#[derive(Default)]
pub struct Highlights {
    /// The blocks of the last layout not yet asked for in this one.
    kept: Vec<Block>,
    /// The blocks asked for since the last `end_layout`.
    asked: Vec<Block>,
    /// Lines highlighted since the last `end_layout`.
    spent: usize,
    /// Whether a block asked for since the last `end_layout` ran out of budget.
    behind: bool,
    /// Whether the last layout left lines to highlight.
    pending: bool,
    /// How many lines were ever highlighted, for the tests.
    #[cfg(test)]
    pub highlighted: usize,
}

impl Highlights {
    /// The colours of a code block in language `lang` (the word after its opening fence, as
    /// written: `rust`, `py`, `RS`), whose code lines are `lines` (fences left out): one
    /// entry per line. `None` when `lang` is empty or no grammar knows it: the block is plain
    /// monospace. Lines over the layout's budget keep what they had (none, if new).
    pub fn colors(&mut self, lang: &str, lines: &[String], t: &Theme) -> Option<Arc<Vec<LineColors>>> {
        let syntax = syntax_for_lang(lang)?;
        let mut hasher = DefaultHasher::new();
        format!("{:?}", TOKENS.map(|k| token_color(k, t))).hash(&mut hasher);
        let theme = hasher.finish();

        // The kept block this one was: the one sharing the most lines, if at least half.
        let mut best: Option<(usize, usize)> = None;
        for (i, b) in self.kept.iter().enumerate().filter(|(_, b)| b.lang == lang && b.theme == theme) {
            let (head, tail) = b.shared(lines);
            let same = head + tail;
            if same * 2 >= b.lines.len() && best.is_none_or(|(_, most)| same > most) {
                best = Some((i, same));
                if same == lines.len() && same == b.lines.len() {
                    break;
                }
            }
        }
        let mut block = match best {
            Some((i, _)) => self.kept.swap_remove(i),
            None => Block { lang: lang.to_string(), theme, ..Block::default() },
        };
        block.retext(lines);

        let mut state = Arc::new(Stream::new(syntax));
        for (i, line) in block.lines.iter_mut().enumerate() {
            if let Some((before, after)) = &line.read
                && *before == state
            {
                state = Arc::clone(after);
                continue;
            }
            if self.spent >= LINE_BUDGET {
                self.behind = true;
                break;
            }
            let mut stream = (*state).clone();
            let tokens = stream.line(&line.text);
            Arc::make_mut(&mut block.colors)[i] =
                tokens.into_iter().map(|(range, token)| (char_range(&line.text, &range), token_color(token, t))).collect();
            let after = Arc::new(stream);
            line.read = Some((state, Arc::clone(&after)));
            state = after;
            self.spent += 1;
            #[cfg(test)]
            {
                self.highlighted += 1;
            }
        }
        let colors = Arc::clone(&block.colors);
        self.asked.push(block);
        Some(colors)
    }

    /// A layout is done: forget the blocks it didn't ask for (gone), so what is kept never
    /// outgrows the note, and give the next one a fresh budget.
    pub fn end_layout(&mut self) {
        self.kept = std::mem::take(&mut self.asked);
        self.pending = std::mem::take(&mut self.behind);
        self.spent = 0;
    }

    /// Whether the last layout left lines to highlight: lay out again for them.
    pub fn pending(&self) -> bool {
        self.pending
    }
}

/// The char range of `line` that the byte range `bytes` covers.
fn char_range(line: &str, bytes: &Range<usize>) -> Range<usize> {
    let chars = |upto: usize| line.char_indices().take_while(|(i, _)| *i < upto).count();
    chars(bytes.start)..chars(bytes.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_diff::syntax::syntax_for;

    /// Each line's spans as the diff pane reads them, from the start of the block.
    fn fresh(code: &[String], t: &Theme) -> Vec<LineColors> {
        let mut stream = Stream::new(syntax_for("x.rs", None).unwrap());
        code.iter()
            .map(|line| {
                stream
                    .line(line)
                    .into_iter()
                    .map(|(r, k)| {
                        let start = line[..r.start].chars().count();
                        (start..start + line[r.start..r.end].chars().count(), token_color(k, t))
                    })
                    .collect()
            })
            .collect()
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|s| s.to_string()).collect()
    }

    fn theme() -> Theme {
        Theme::from_config(&crate::config::Config::default())
    }

    #[test]
    fn rust_block_matches_the_diff_panes_spans() {
        let code = lines(&["fn main() {", "    let é = \"hi\"; // c", "}"]);
        let t = theme();
        let got = Highlights::default().colors("rust", &code, &t).unwrap();
        let want = fresh(&code, &t);
        assert_eq!(*got, want);
        assert!(got.iter().any(|l| !l.is_empty()));
    }

    #[test]
    fn languages_resolve_or_give_none() {
        let code = lines(&["x = 1"]);
        let t = theme();
        let mut h = Highlights::default();
        assert!(h.colors("py", &code, &t).is_some());
        assert!(h.colors("RS", &code, &t).is_some());
        assert!(h.colors("nosuchlang", &code, &t).is_none());
        assert!(h.colors("", &code, &t).is_none());
    }

    /// One layout of one rust block.
    fn lay(h: &mut Highlights, code: &[String], t: &Theme) -> Arc<Vec<LineColors>> {
        let colors = h.colors("rust", code, t).unwrap();
        h.end_layout();
        colors
    }

    #[test]
    fn a_line_is_read_again_only_when_it_or_the_state_before_it_changes() {
        let t = theme();
        let a = lines(&["let a = 1;", "let b = 2;", "let c = 3;"]);
        let mut h = Highlights::default();
        lay(&mut h, &a, &t);
        lay(&mut h, &a, &t);
        assert_eq!(h.highlighted, 3);
        let b = lines(&["let a = 1;", "let b = 20;", "let c = 3;"]);
        assert_eq!(*lay(&mut h, &b, &t), fresh(&b, &t));
        assert_eq!(h.highlighted, 4);
    }

    #[test]
    fn a_long_change_is_highlighted_over_several_layouts() {
        let t = theme();
        let mut code = vec!["let a = 1;".to_string(); LINE_BUDGET * 3];
        let mut h = Highlights::default();
        for _ in 0..3 {
            lay(&mut h, &code, &t);
        }
        assert!(!h.pending());
        let old = lay(&mut h, &code, &t);
        // An opening comment changes every line after it.
        code[0] = "/*".to_string();
        let before = h.highlighted;
        let first = lay(&mut h, &code, &t);
        assert_eq!(h.highlighted - before, LINE_BUDGET);
        assert!(h.pending());
        assert_eq!(first.last(), old.last(), "the rest keep their colours meanwhile");
        lay(&mut h, &code, &t);
        let done = lay(&mut h, &code, &t);
        assert!(!h.pending());
        assert_eq!(*done, fresh(&code, &t));
    }

    #[test]
    fn a_block_not_asked_for_is_dropped() {
        let t = theme();
        let a = lines(&["let a = 1;"]);
        let b = lines(&["let b = 2;"]);
        let mut h = Highlights::default();
        h.colors("rust", &a, &t);
        h.colors("rust", &b, &t);
        h.end_layout();
        lay(&mut h, &a, &t);
        assert_eq!(h.kept.len(), 1);
        lay(&mut h, &b, &t);
        assert_eq!(h.highlighted, 3);
    }
}
