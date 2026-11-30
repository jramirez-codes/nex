//! Tokenizers: [`Cl100k`] counts with tiktoken's cl100k_base, falling back to the
//! [`CharsDiv4`] estimate if it can't be loaded.

use std::sync::OnceLock;

use tiktoken_rs::CoreBPE;

use crate::savings::Tokenizer;

static CL100K: OnceLock<Option<CoreBPE>> = OnceLock::new();

/// The cl100k_base encoding, loaded on first use, once per process.
fn cl100k() -> Option<&'static CoreBPE> {
    CL100K.get_or_init(|| tiktoken_rs::cl100k_base().ok()).as_ref()
}

/// The tokens `bpe` finds in `text`, or the [`CharsDiv4`] estimate without one.
fn count_with(bpe: Option<&CoreBPE>, text: &str) -> usize {
    match bpe {
        Some(bpe) => bpe.encode_ordinary(text).len(),
        None => CharsDiv4.count(text),
    }
}

/// tiktoken's cl100k_base.
pub struct Cl100k;

impl Tokenizer for Cl100k {
    fn name(&self) -> &'static str {
        if cl100k().is_some() { "cl100k_base" } else { CharsDiv4.name() }
    }

    fn count(&self, text: &str) -> usize {
        count_with(cl100k(), text)
    }
}

/// An estimate: characters divided by 4, rounded up.
pub struct CharsDiv4;

impl Tokenizer for CharsDiv4 {
    fn name(&self) -> &'static str {
        "chars/4"
    }

    fn count(&self, text: &str) -> usize {
        text.chars().count().div_ceil(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cl100k_counts() {
        assert_eq!(Cl100k.name(), "cl100k_base");
        assert_eq!(Cl100k.count(""), 0);
        assert_eq!(Cl100k.count("hello world"), 2);
        let code: String = "pub fn add(a: usize, b: usize) -> usize {\n    a + b\n}\n".chars().cycle().take(1000).collect();
        let tokens = Cl100k.count(&code);
        assert!(tokens < code.chars().count());
        assert_ne!(tokens, CharsDiv4.count(&code));
    }

    #[test]
    fn falls_back_to_chars_div_4() {
        for text in ["", "a", "hello world", "éééé", "fn main() {}\n"] {
            assert_eq!(count_with(None, text), CharsDiv4.count(text));
        }
    }

    #[test]
    fn rounds_up() {
        assert_eq!(CharsDiv4.count(""), 0);
        assert_eq!(CharsDiv4.count("a"), 1);
        assert_eq!(CharsDiv4.count("abcd"), 1);
        assert_eq!(CharsDiv4.count("abcde"), 2);
        assert_eq!(CharsDiv4.count("éééé"), 1);
    }
}
