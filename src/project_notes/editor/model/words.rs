//! Where words start and end, in a line.

use std::ops::Range;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The column of the start of the word before `col` (skipping spaces first).
pub fn word_left(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut i = col.min(chars.len());
    while i > 0 && chars[i - 1].is_whitespace() {
        i -= 1;
    }
    if i > 0 {
        let word = is_word(chars[i - 1]);
        while i > 0 && !chars[i - 1].is_whitespace() && is_word(chars[i - 1]) == word {
            i -= 1;
        }
    }
    i
}

/// The column of the end of the word after `col` (skipping spaces first).
pub fn word_right(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut i = col.min(chars.len());
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i < chars.len() {
        let word = is_word(chars[i]);
        while i < chars.len() && !chars[i].is_whitespace() && is_word(chars[i]) == word {
            i += 1;
        }
    }
    i
}

/// The word (or run of spaces, or punctuation) holding `col`, as a column range.
pub fn word_at(line: &str, col: usize) -> Range<usize> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return 0..0;
    }
    let i = col.min(chars.len() - 1);
    let class = |c: char| {
        if c.is_whitespace() {
            0
        } else if is_word(c) {
            1
        } else {
            2
        }
    };
    let k = class(chars[i]);
    let mut a = i;
    while a > 0 && class(chars[a - 1]) == k {
        a -= 1;
    }
    let mut b = i + 1;
    while b < chars.len() && class(chars[b]) == k {
        b += 1;
    }
    a..b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(word_left("hello big world", 15), 10);
        assert_eq!(word_left("hello big world", 10), 6);
        assert_eq!(word_left("a, b", 3), 1);
        assert_eq!(word_right("hello big", 0), 5);
        assert_eq!(word_right("hello big", 5), 9);
        assert_eq!(word_at("hello big", 7), 6..9);
        assert_eq!(word_at("hello big", 5), 5..6);
        assert_eq!(word_at("", 0), 0..0);
    }
}
