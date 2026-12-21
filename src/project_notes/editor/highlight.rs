//! Syntax colours for a note's fenced code blocks, from the Changes pane's highlighter
//! (`crate::git_diff::syntax`: syntect with two-face's syntaxes, coloured from the terminal
//! palette as the diff is). Each block's colours are kept, and made again only when that
//! block's language or text changes, never every frame.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use egui::Color32;

use crate::git_diff::syntax::{Token, highlight_lines, syntax_for_lang};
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

/// What a block's colours depend on: its language as written, and a hash of its text and of
/// the theme's token colours (so a theme change makes them again).
type Key = (String, u64);

/// The colours of the code blocks of one note, kept per block.
#[derive(Default)]
pub struct Highlights {
    /// The colours of each block seen in the last layouts.
    kept: HashMap<Key, Arc<Vec<LineColors>>>,
    /// The blocks asked for since the last `end_layout`.
    asked: HashSet<Key>,
    /// How many blocks were coloured from scratch, for the tests.
    #[cfg(test)]
    computed: usize,
}

impl Highlights {
    /// The colours of a code block in language `lang` (the word after its opening fence, as
    /// written: `rust`, `py`, `RS`), whose code lines are `lines` (fences left out): one
    /// entry per line. `None` when `lang` is empty or no grammar knows it: the block is plain
    /// monospace. Kept from the last call for the same `lang` and `lines`.
    pub fn colors(&mut self, lang: &str, lines: &[String], t: &Theme) -> Option<Arc<Vec<LineColors>>> {
        let syntax = syntax_for_lang(lang)?;
        let mut hasher = DefaultHasher::new();
        lines.join("\n").hash(&mut hasher);
        format!("{:?}", TOKENS.map(|k| token_color(k, t))).hash(&mut hasher);
        let key = (lang.to_string(), hasher.finish());
        self.asked.insert(key.clone());
        if let Some(found) = self.kept.get(&key) {
            return Some(Arc::clone(found));
        }
        let texts: Vec<&str> = lines.iter().map(String::as_str).collect();
        let colored: Vec<LineColors> = highlight_lines(syntax, &texts)
            .into_iter()
            .zip(lines)
            .map(|(tokens, line)| tokens.into_iter().map(|(range, token)| (char_range(line, &range), token_color(token, t))).collect())
            .collect();
        let colored = Arc::new(colored);
        #[cfg(test)]
        {
            self.computed += 1;
        }
        self.kept.insert(key, Arc::clone(&colored));
        Some(colored)
    }

    /// A layout is done: forget the blocks it didn't ask for (edited or gone), so what is kept
    /// never outgrows the note.
    pub fn end_layout(&mut self) {
        let asked = std::mem::take(&mut self.asked);
        self.kept.retain(|key, _| asked.contains(key));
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
        let texts: Vec<&str> = code.iter().map(String::as_str).collect();
        let want: Vec<LineColors> = highlight_lines(syntax_for("x.rs", None).unwrap(), &texts)
            .into_iter()
            .zip(&code)
            .map(|(tokens, line)| {
                tokens
                    .into_iter()
                    .map(|(r, k)| {
                        let start = line[..r.start].chars().count();
                        (start..start + line[r.start..r.end].chars().count(), token_color(k, &t))
                    })
                    .collect()
            })
            .collect();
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

    #[test]
    fn a_block_is_computed_once_per_text_change() {
        let t = theme();
        let a = lines(&["let a = 1;"]);
        let b = lines(&["let b = 2;"]);
        let mut h = Highlights::default();
        h.colors("rust", &a, &t);
        h.colors("rust", &b, &t);
        h.end_layout();
        assert_eq!(h.computed, 2);
        let b2 = lines(&["let b = 3;"]);
        h.colors("rust", &a, &t);
        h.colors("rust", &b2, &t);
        h.end_layout();
        assert_eq!(h.computed, 3);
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
        h.colors("rust", &a, &t);
        h.end_layout();
        assert_eq!(h.kept.len(), 1);
        h.colors("rust", &b, &t);
        assert_eq!(h.computed, 3);
    }
}
