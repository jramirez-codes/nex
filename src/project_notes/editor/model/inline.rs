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
    /// `->`, shown as one `→`: `text` is shorter than `src`.
    pub arrow: bool,
}

const ARROW: [char; 2] = ['-', '>'];

impl Span {
    /// The chars it shows.
    pub fn shown_len(&self) -> usize {
        if self.arrow { 1 } else { self.src.len() }
    }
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
        if same && !last.arrow && last.src.end == src.start {
            last.text.extend(&chars[src.clone()]);
            last.src.end = src.end;
            return;
        }
    }
    out.push(Span {
        text: chars[src.clone()].iter().collect(),
        bold: s.bold,
        italic: s.italic,
        code: s.code,
        link: s.link,
        strike: s.strike,
        src,
        arrow: false,
    });
}

/// Pushes `src`, with each arrow in it as its own span. A `->` after `-` or `<` (`-->`, `<->`)
/// stays as typed.
fn push_text(out: &mut Vec<Span>, chars: &[char], src: Range<usize>, s: Style) {
    let mut run = src.start;
    let mut from = src.start;
    while let Some(j) = find(chars, from, src.end, &ARROW) {
        from = j + 2;
        if j > 0 && matches!(chars[j - 1], '-' | '<') {
            continue;
        }
        push(out, chars, run..j, s);
        out.push(Span {
            text: "→".into(), bold: s.bold, italic: s.italic, code: s.code, link: s.link, strike: s.strike, src: j..j + 2, arrow: true
        });
        run = j + 2;
    }
    push(out, chars, run..src.end, s);
}

fn alnum(chars: &[char], i: usize) -> bool {
    chars.get(i).is_some_and(|c| c.is_alphanumeric())
}

/// The index of the next `needle` in `chars[from..hi]`.
fn find(chars: &[char], from: usize, hi: usize, needle: &[char]) -> Option<usize> {
    (from..hi.saturating_sub(needle.len() - 1)).find(|&j| chars[j..j + needle.len()] == *needle)
}

/// What a [`Construct`] is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConstructKind {
    Bold,
    Italic,
    Code,
    Link,
    Strike,
}

/// One closed piece of inline syntax, in chars.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Construct {
    pub kind: ConstructKind,
    /// Its markers included.
    pub all: Range<usize>,
    pub content: Range<usize>,
}

/// Every construct [`spans`] reads in `text`, nested ones after their outer one.
pub fn constructs(text: &str) -> Vec<Construct> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    collect(&chars, 0, chars.len(), &mut out);
    out
}

/// The constructs of `chars[lo..hi]`, going into what [`parse`] goes into.
fn collect(chars: &[char], lo: usize, hi: usize, out: &mut Vec<Construct>) {
    let mut i = lo;
    while i < hi {
        match next(chars, i, hi) {
            Ok((content, end, kind)) => {
                out.push(Construct { kind, all: i..end, content: content.clone() });
                if kind != ConstructKind::Code {
                    collect(chars, content.start, content.end, out);
                }
                i = end;
            }
            Err(after) => i = after,
        }
    }
}

/// The construct starting at `i` (its content, its end, its kind), or else where to look
/// next. Shared by [`parse`] and [`constructs`], so they can't disagree.
fn next(chars: &[char], i: usize, hi: usize) -> Result<(Range<usize>, usize, ConstructKind), usize> {
    let c = chars[i];
    let found = match c {
        '`' => find(chars, i + 1, hi, &['`']).filter(|&j| j > i + 1).map(|j| (i + 1..j, j + 1, ConstructKind::Code)),
        '[' => link(chars, i, hi).map(|(t, end)| (t, end, ConstructKind::Link)),
        '*' | '_' => emphasis(chars, i, hi, Style::default())
            .map(|(t, end, style, _)| (t, end, if style.bold { ConstructKind::Bold } else { ConstructKind::Italic })),
        '~' => strike(chars, i, hi).map(|(t, end)| (t, end, ConstructKind::Strike)),
        _ => None,
    };
    // An unclosed `**` stays plain, both chars.
    let pair = (c == '*' || c == '_') && i + 1 < hi && chars[i + 1] == c;
    found.ok_or(i + if pair { 2 } else { 1 })
}

fn parse(chars: &[char], lo: usize, hi: usize, style: Style, out: &mut Vec<Span>) {
    let mut run = lo;
    let mut i = lo;
    while i < hi {
        let (content, end, kind) = match next(chars, i, hi) {
            Ok(found) => found,
            Err(after) => {
                i = after;
                continue;
            }
        };
        let inner = match kind {
            ConstructKind::Bold => Style { bold: true, ..style },
            ConstructKind::Italic => Style { italic: true, ..style },
            ConstructKind::Code => Style { code: true, ..style },
            ConstructKind::Link => Style { link: true, ..style },
            ConstructKind::Strike => Style { strike: true, ..style },
        };
        push_text(out, chars, run..i, style);
        if inner.code {
            push(out, chars, content, inner);
        } else {
            parse(chars, content.start, content.end, inner, out);
        }
        i = end;
        run = end;
    }
    push_text(out, chars, run..hi, style);
}

/// `[text](url)` at `i`: the text's range and where the link ends. Brackets in the text
/// balance, and a text holding a whole link makes this none: links don't nest.
fn link(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    let (text, end) = link_shape(chars, i, hi)?;
    (!holds_link(chars, text.start, text.end)).then_some((text, end))
}

/// [`link`], whatever its text holds.
fn link_shape(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    let close = closing(chars, i, hi)?;
    if close == i + 1 || chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = find(chars, close + 2, hi, &[')'])?;
    Some((i + 1..close, end + 1))
}

/// Where the code span starting at `i` ends, when one does.
fn code_end(chars: &[char], i: usize, hi: usize) -> Option<usize> {
    let j = (chars[i] == '`').then(|| find(chars, i + 1, hi, &['`']))??;
    (j > i + 1).then_some(j + 1)
}

/// The `]` that balances the `[` at `open`; brackets in code don't count.
fn closing(chars: &[char], open: usize, hi: usize) -> Option<usize> {
    let (mut depth, mut i) = (0, open + 1);
    while i < hi {
        match chars[i] {
            '[' => depth += 1,
            ']' if depth == 0 => return Some(i),
            ']' => depth -= 1,
            _ => {}
        }
        i = code_end(chars, i, hi).unwrap_or(i + 1);
    }
    None
}

/// Whether there is a whole link in `chars[lo..hi]`. One that holds another doesn't count, but
/// then the other does: the shape is enough, and nothing is looked into level by level.
fn holds_link(chars: &[char], lo: usize, hi: usize) -> bool {
    if find(chars, lo, hi, &[']', '(']).is_none() {
        return false;
    }
    let mut i = lo;
    while i < hi {
        if chars[i] == '[' && link_shape(chars, i, hi).is_some() {
            return true;
        }
        i = code_end(chars, i, hi).unwrap_or(i + 1);
    }
    false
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
    spans.iter().map(|s| s.shown_len()).sum()
}

/// The source column of the shown char at `shown` (a char index in the rendered text; the
/// source's end when it is the end).
pub fn source_col(spans: &[Span], shown: usize) -> usize {
    let mut at = 0;
    for s in spans {
        if shown < at + s.shown_len() {
            return s.src.start + (shown - at);
        }
        at += s.shown_len();
    }
    spans.last().map_or(0, |s| s.src.end)
}

/// The shown char index of source column `col`: a column inside hidden syntax goes to the
/// next shown char, as does one between an arrow's `-` and `>`.
pub fn shown_col(spans: &[Span], col: usize) -> usize {
    let mut at = 0;
    for s in spans {
        if col < s.src.start {
            return at;
        }
        if col < s.src.end {
            return at + (col - s.src.start).min(s.shown_len());
        }
        at += s.shown_len();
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

    #[test]
    fn arrows() {
        let s = spans("a -> b");
        assert_eq!(s.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["a ", "→", " b"]);
        assert!(s[1].arrow);
        assert_eq!(s[1].src, 2..4);
        assert_eq!(shown_len(&s), 5);
        assert_eq!((0..=5).map(|n| source_col(&s, n)).collect::<Vec<_>>(), [0, 1, 2, 4, 5, 6]);
        assert_eq!((0..=6).map(|n| shown_col(&s, n)).collect::<Vec<_>>(), [0, 1, 2, 3, 3, 4, 5]);
    }

    #[test]
    fn arrows_next_to_each_other_and_in_styles() {
        let s = spans("->->");
        assert_eq!(s.iter().map(|s| (s.arrow, s.src.clone())).collect::<Vec<_>>(), [(true, 0..2), (true, 2..4)]);
        assert!(spans("**a->b**").iter().any(|s| s.arrow && s.bold));
        assert!(spans("~~->~~").iter().any(|s| s.arrow && s.strike));
        let s = spans("[a->b](u->v)");
        assert_eq!(s.iter().map(|s| (s.text.as_str(), s.link)).collect::<Vec<_>>(), [("a", true), ("→", true), ("b", true)]);
    }

    #[test]
    fn constructs_with_their_nesting() {
        use ConstructKind::*;
        let found = |t: &str| constructs(t).into_iter().map(|c| (c.kind, c.all, c.content)).collect::<Vec<_>>();
        assert_eq!(found("a **b *c*** d"), [(Bold, 2..11, 4..9), (Italic, 6..9, 7..8)]);
        assert_eq!(found("~~__x__~~"), [(Strike, 0..9, 2..7), (Bold, 2..7, 4..5)]);
        assert_eq!(found("***x***"), [(Bold, 0..7, 2..5), (Italic, 2..5, 3..4)]);
        assert_eq!(found("`**x**` [*y*](u)"), [(Code, 0..7, 1..6), (Link, 8..16, 9..12), (Italic, 9..12, 10..11)], "code is not gone into");
        assert_eq!(found("ä *ö*"), [(Italic, 2..5, 3..4)]);
        for t in ["**x", "****", "snake_case_name", "a ** b"] {
            assert!(found(t).is_empty(), "{t:?}");
        }
    }

    #[test]
    fn what_is_not_an_arrow() {
        let s = spans("`a->b`");
        assert_eq!(flat(&s), [("a->b", false, false, true, false)]);
        assert!(!s[0].arrow);
        for t in ["-->", "<->", "- >", "=>", "-", ">"] {
            let s = spans(t);
            assert_eq!(flat(&s), [(t, false, false, false, false)], "{t:?}");
            assert!(!s[0].arrow, "{t:?}");
        }
    }
}
