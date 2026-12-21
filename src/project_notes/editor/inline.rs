//! Inline markdown: `code`, **bold**, *italic* and [links](url) parsed into styled spans, and
//! the map between the rendered (shown) chars and the source's columns.

use std::ops::Range;

/// A run of shown text in one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// What is shown.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    /// `~~struck through~~`.
    pub strike: bool,
    /// Where `text` is in the source, in chars.
    pub src: Range<usize>,
}

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
    strike: bool,
}

/// `text` as styled spans. Markers that don't close stay as plain text.
pub fn spans(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    parse(&chars, 0, chars.len(), Style::default(), &mut out);
    out
}

fn push(out: &mut Vec<Span>, chars: &[char], src: Range<usize>, s: Style) {
    if src.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        let same = (last.bold, last.italic, last.code, last.link, last.strike) == (s.bold, s.italic, s.code, s.link, s.strike);
        if same && last.src.end == src.start {
            last.text.extend(&chars[src.clone()]);
            last.src.end = src.end;
            return;
        }
    }
    out.push(Span { text: chars[src.clone()].iter().collect(), bold: s.bold, italic: s.italic, code: s.code, link: s.link, strike: s.strike, src });
}

fn alnum(chars: &[char], i: usize) -> bool {
    chars.get(i).is_some_and(|c| c.is_alphanumeric())
}

/// The index of the next `needle` in `chars[from..hi]`.
fn find(chars: &[char], from: usize, hi: usize, needle: &[char]) -> Option<usize> {
    (from..hi.saturating_sub(needle.len() - 1)).find(|&j| chars[j..j + needle.len()] == *needle)
}

fn parse(chars: &[char], lo: usize, hi: usize, style: Style, out: &mut Vec<Span>) {
    let mut run = lo;
    let mut i = lo;
    while i < hi {
        let c = chars[i];
        // What this char starts, if anything: (content range, end of the construct, style).
        let found = match c {
            '`' => find(chars, i + 1, hi, &['`']).filter(|&j| j > i + 1).map(|j| (i + 1..j, j + 1, Style { code: true, ..style }, false)),
            '[' => link(chars, i, hi).map(|(t, end)| (t, end, Style { link: true, ..style }, true)),
            '*' | '_' => emphasis(chars, i, hi, style),
            '~' => strike(chars, i, hi).map(|(t, end)| (t, end, Style { strike: true, ..style }, false)),
            _ => None,
        };
        let Some((content, end, inner, plain)) = found else {
            if (c == '*' || c == '_') && i + 1 < hi && chars[i + 1] == c {
                i += 1; // an unclosed `**` stays plain, both chars
            }
            i += 1;
            continue;
        };
        push(out, chars, run..i, style);
        if inner.code || plain {
            push(out, chars, content, inner);
        } else {
            parse(chars, content.start, content.end, inner, out);
        }
        i = end;
        run = end;
    }
    push(out, chars, run..hi, style);
}

/// `[text](url)` at `i`: the text's range and where the link ends.
fn link(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    let close = find(chars, i + 1, hi, &[']'])?;
    if close == i + 1 || chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = find(chars, close + 2, hi, &[')'])?;
    Some((i + 1..close, end + 1))
}

/// `~~struck~~` at `i`: the content's range and where the construct ends.
fn strike(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    if chars.get(i + 1) != Some(&'~') || i + 2 >= hi || chars[i + 2].is_whitespace() {
        return None;
    }
    let mut from = i + 3;
    while let Some(j) = find(chars, from, hi, &['~', '~']) {
        if !chars[j - 1].is_whitespace() {
            return Some((i + 2..j, j + 2));
        }
        from = j + 1;
    }
    None
}

/// `**bold**` or `*italic*` (or the `_` forms) at `i`.
fn emphasis(chars: &[char], i: usize, hi: usize, style: Style) -> Option<(Range<usize>, usize, Style, bool)> {
    let m = chars[i];
    if m == '_' && i > 0 && alnum(chars, i - 1) {
        return None; // an `_` inside a word
    }
    let closes = |j: usize, len: usize| -> bool { !(m == '_' && alnum(chars, j + len)) };
    if chars.get(i + 1) == Some(&m) && i + 2 < hi {
        let mut from = i + 3;
        while let Some(mut j) = find(chars, from, hi, &[m, m]) {
            while j + 2 < hi && chars[j + 2] == m {
                j += 1; // `***`: the closing pair is the last two
            }
            if closes(j, 2) && !chars[j - 1].is_whitespace() && !chars[i + 2].is_whitespace() {
                return Some((i + 2..j, j + 2, Style { bold: true, ..style }, false));
            }
            from = j + 1;
        }
        return None;
    }
    if i + 1 >= hi || chars[i + 1].is_whitespace() || chars[i + 1] == m {
        return None;
    }
    let mut from = i + 2;
    while let Some(j) = find(chars, from, hi, &[m]) {
        let doubled = (j + 1 < hi && chars[j + 1] == m) || chars[j - 1] == m;
        if closes(j, 1) && !doubled && !chars[j - 1].is_whitespace() {
            return Some((i + 1..j, j + 1, Style { italic: true, ..style }, false));
        }
        from = j + 1;
    }
    None
}

/// The shown text's length in chars.
#[cfg(test)]
pub fn shown_len(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.src.len()).sum()
}

/// The source column of the shown char at `shown` (a char index in the rendered text; the
/// source's end when it is the end).
pub fn source_col(spans: &[Span], shown: usize) -> usize {
    let mut at = 0;
    for s in spans {
        if shown < at + s.src.len() {
            return s.src.start + (shown - at);
        }
        at += s.src.len();
    }
    spans.last().map_or(0, |s| s.src.end)
}

/// The shown char index of source column `col`: a column inside hidden syntax goes to the
/// next shown char.
pub fn shown_col(spans: &[Span], col: usize) -> usize {
    let mut at = 0;
    for s in spans {
        if col < s.src.start {
            return at;
        }
        if col < s.src.end {
            return at + (col - s.src.start);
        }
        at += s.src.len();
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(spans: &[Span]) -> Vec<(&str, bool, bool, bool, bool)> {
        spans.iter().map(|s| (s.text.as_str(), s.bold, s.italic, s.code, s.link)).collect()
    }

    #[test]
    fn bold_in_a_sentence() {
        let s = spans("a **b** c");
        assert_eq!(flat(&s), [("a ", false, false, false, false), ("b", true, false, false, false), (" c", false, false, false, false)]);
        assert_eq!((s[1].src.clone(), s[2].src.clone()), (4..5, 7..9));
        let col = |n| source_col(&s, n);
        assert_eq!((col(0), col(2), col(3), col(5)), (0, 4, 7, 9));
        assert_eq!((shown_col(&s, 4), shown_col(&s, 3), shown_col(&s, 6), shown_col(&s, 9)), (2, 2, 3, 5));
    }

    #[test]
    fn strikethrough_spans() {
        let s = spans("a ~~gone~~ b ~~open ~x~");
        assert_eq!(s.iter().map(|s| (s.text.as_str(), s.strike)).collect::<Vec<_>>(), [("a ", false), ("gone", true), (" b ~~open ~x~", false)]);
        assert_eq!(s[1].src, 4..8);
        let nested = spans("~~**x**~~");
        assert!(nested[0].strike && nested[0].bold);
    }

    #[test]
    fn code_italic_and_links() {
        let s = spans("x `y` z");
        assert_eq!(flat(&s), [("x ", false, false, false, false), ("y", false, false, true, false), (" z", false, false, false, false)]);
        assert_eq!(source_col(&s, 2), 3);
        let s = spans("[t](u)");
        assert_eq!(flat(&s), [("t", false, false, false, true)]);
        assert_eq!(s[0].src, 1..2);
        assert_eq!((source_col(&s, 0), source_col(&s, 1)), (1, 2));
        assert_eq!(flat(&spans("*a* and _b_"))[0], ("a", false, true, false, false));
        assert_eq!(flat(&spans("*a* and _b_"))[2], ("b", false, true, false, false));
        assert_eq!(flat(&spans("__b__"))[0], ("b", true, false, false, false));
        let nested = spans("**a *b***");
        assert_eq!(flat(&nested), [("a ", true, false, false, false), ("b", true, true, false, false)]);
        assert_eq!(flat(&spans("`**x**`")), [("**x**", false, false, true, false)], "no nesting in code");
    }

    #[test]
    fn what_does_not_close_is_plain() {
        for t in ["**x", "*x", "`x", "[x](y", "[x] (y)", "snake_case_name", "2 * 3 * 4", "a ** b", "``", "[](u)"] {
            let s = spans(t);
            assert_eq!(flat(&s), [(t, false, false, false, false)], "{t:?}");
            assert_eq!(s[0].src, 0..t.chars().count());
        }
        assert!(spans("").is_empty());
        assert_eq!(source_col(&[], 3), 0);
        assert_eq!(shown_len(&spans("a **b**")), 3);
    }
}
