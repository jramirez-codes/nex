//! Tokenizers.

use crate::savings::Tokenizer;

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
    fn rounds_up() {
        assert_eq!(CharsDiv4.count(""), 0);
        assert_eq!(CharsDiv4.count("a"), 1);
        assert_eq!(CharsDiv4.count("abcd"), 1);
        assert_eq!(CharsDiv4.count("abcde"), 2);
        assert_eq!(CharsDiv4.count("éééé"), 1);
    }
}
