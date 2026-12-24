//! Inline markdown: `code`, **bold**, *italic*, [links](url) and bare `https://` addresses
//! parsed into styled spans, and the map between the rendered (shown) chars and the source's columns.

use std::ops::Range;

use crate::project_notes::editor::model::links;

/// A run of shown text in one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// What is shown.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Part of a link: where its address starts and ends in the source. A bare address is its
    /// own text.
    pub link: Option<(usize, usize)>,
    /// `~~struck through~~`.
    pub strike: bool,
    /// Where `text` is in the source, in chars.
    pub src: Range<usize>,
    /// `->`, shown as one `→` (or, in a table, `\|` as one `|`): `text` is shorter than `src`.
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
    link: Option<(usize, usize)>,
    strike: bool,
}

/// `text` as styled spans. Markers that don't close stay as plain text.
pub fn spans(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let links = links::ends(&chars);
    parse(&chars, &links, 0, chars.len(), Style::default(), &mut out);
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

/// The next `needle` in `chars[from..hi]` that isn't inside a link (`links` is [`links::ends`]).
fn find_outside(chars: &[char], links: &[usize], from: usize, hi: usize, needle: &[char]) -> Option<usize> {
    let mut i = from;
    while i + needle.len() <= hi {
        if links[i] > i {
            i = links[i];
        } else if chars[i..i + needle.len()] == *needle {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

/// What a [`Construct`] is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConstructKind {
    Bold,
    Italic,
    Code,
    Link,
    /// A bare `https://` address: a link that is all content, with no markers.
    Address,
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
    let links = links::ends(&chars);
    collect(&chars, &links, 0, chars.len(), false, &mut out);
    out
}

/// The constructs of `chars[lo..hi]`, going into what [`parse`] goes into.
fn collect(chars: &[char], links: &[usize], lo: usize, hi: usize, in_link: bool, out: &mut Vec<Construct>) {
    let mut i = lo;
    while i < hi {
        match next(chars, links, i, hi, in_link) {
            Ok(Found { content, end, kind, .. }) => {
                out.push(Construct { kind, all: i..end, content: content.clone() });
                if !matches!(kind, ConstructKind::Code | ConstructKind::Address) {
                    collect(chars, links, content.start, content.end, in_link || kind == ConstructKind::Link, out);
                }
                i = end;
            }
            Err(after) => i = after,
        }
    }
}

/// The construct [`next`] found.
struct Found {
    content: Range<usize>,
    end: usize,
    kind: ConstructKind,
    /// Where a link's address is.
    address: Option<(usize, usize)>,
}

/// The construct starting at `i`, or else where to look next. Shared by [`parse`] and
/// [`constructs`], so they can't disagree. `links` is [`links::ends`]: where the link starting at
/// each char ends. `in_link` is within a link's text, where only an image (a badge) is one more.
fn next(chars: &[char], links: &[usize], i: usize, hi: usize, in_link: bool) -> Result<Found, usize> {
    let c = chars[i];
    let of = |kind| move |(content, end)| Found { content, end, kind, address: None };
    let found = match c {
        '`' => find(chars, i + 1, hi, &['`']).filter(|&j| j > i + 1).map(|j| (i + 1..j, j + 1)).map(of(ConstructKind::Code)),
        '[' if !in_link || (i > 0 && chars[i - 1] == '!') => {
            links::bracketed(chars, i, hi).map(|(content, a, end)| Found { content, end, kind: ConstructKind::Link, address: Some((a.start, a.end)) })
        }
        // (In a link's text it is that link's, and still no place for emphasis.)
        'h' | 'H' => links::bare_end(chars, i, hi).map(|end| Found { content: i..end, end, kind: ConstructKind::Address, address: Some((i, end)) }),
        '*' | '_' => emphasis(chars, links, i, hi, Style::default())
            .map(|(t, end, style, _)| of(if style.bold { ConstructKind::Bold } else { ConstructKind::Italic })((t, end))),
        '~' => strike(chars, links, i, hi).map(of(ConstructKind::Strike)),
        _ => None,
    };
    // An unclosed `**` stays plain, both chars.
    let pair = (c == '*' || c == '_') && i + 1 < hi && chars[i + 1] == c;
    found.ok_or(i + if pair { 2 } else { 1 })
}

fn parse(chars: &[char], links: &[usize], lo: usize, hi: usize, style: Style, out: &mut Vec<Span>) {
    let mut run = lo;
    let mut i = lo;
    while i < hi {
        let Found { content, end, kind, address } = match next(chars, links, i, hi, style.link.is_some()) {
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
            // An image in a link's text is part of that link.
            ConstructKind::Link | ConstructKind::Address => Style { link: style.link.or(address), ..style },
            ConstructKind::Strike => Style { strike: true, ..style },
        };
        push_text(out, chars, run..i, style);
        match kind {
            ConstructKind::Code => push(out, chars, content, inner),
            ConstructKind::Address => push_text(out, chars, content, inner),
            _ => parse(chars, links, content.start, content.end, inner, out),
        }
        i = end;
        run = end;
    }
    push_text(out, chars, run..hi, style);
}

/// `~~struck~~` at `i`: the content's range and where the construct ends.
fn strike(chars: &[char], links: &[usize], i: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    if chars.get(i + 1) != Some(&'~') || i + 2 >= hi || chars[i + 2].is_whitespace() {
        return None;
    }
    let mut from = links[i + 2].max(i + 3);
    while let Some(j) = find_outside(chars, links, from, hi, &['~', '~']) {
        if !chars[j - 1].is_whitespace() {
            return Some((i + 2..j, j + 2));
        }
        from = j + 1;
    }
    None
}

/// `**bold**` or `*italic*` (or the `_` forms) at `i`.
fn emphasis(chars: &[char], links: &[usize], i: usize, hi: usize, style: Style) -> Option<(Range<usize>, usize, Style, bool)> {
    let m = chars[i];
    if m == '_' && i > 0 && alnum(chars, i - 1) {
        return None; // an `_` inside a word
    }
    let closes = |j: usize, len: usize| -> bool { !(m == '_' && alnum(chars, j + len)) };
    if chars.get(i + 1) == Some(&m) && i + 2 < hi {
        let mut from = links[i + 2].max(i + 3);
        while let Some(mut j) = find_outside(chars, links, from, hi, &[m, m]) {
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
    let mut from = links[i + 1].max(i + 2);
    while let Some(j) = find_outside(chars, links, from, hi, &[m]) {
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
        spans.iter().map(|s| (s.text.as_str(), s.bold, s.italic, s.code, s.link.is_some())).collect()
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
    fn links_know_their_address() {
        let of = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            let link = |s: &Span| s.link.map(|(a, b)| (s.text.clone(), chars[a..b].iter().collect::<String>()));
            spans(text).iter().filter_map(link).collect::<Vec<_>>()
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(of("é [t](https://a.b/c_(d)) x"), [pair("t", "https://a.b/c_(d)")]);
        assert_eq!(of("[t](a(b) x"), [pair("t", "a(b")], "brackets that don't pair up");
        assert_eq!(of("**see https://a.b/c_d_e**."), [pair("https://a.b/c_d_e", "https://a.b/c_d_e")]);
        assert_eq!(of("[https://a.b](https://c.d)"), [pair("https://a.b", "https://c.d")], "one link, not two");
        assert_eq!(of("_see https://a.b/x_/y_"), [pair("https://a.b/x_/y", "https://a.b/x_/y")], "emphasis doesn't cut it");
        for (text, address) in [
            ("_https://a.b/Rust_(film)_", "https://a.b/Rust_(film)"),
            ("_https://a.b/x_/y_", "https://a.b/x_/y"),
            ("*[a*b](https://a.b)*", "https://a.b"),
            ("**[a**b](https://a.b)**", "https://a.b"),
            ("~~[a~~b](https://a.b)~~", "https://a.b"),
        ] {
            assert_eq!(of(text).iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>(), [address], "{text:?}");
            assert!(spans(text).iter().all(|s| s.italic || s.bold || s.strike), "{text:?} is one piece");
        }
        assert!(spans("_see https://a.b/x_/y_").iter().all(|s| s.italic));
        assert!(spans("**[t](https://a.b)**です")[0].bold);
        assert_eq!(of("[![b](https://c.d/b.svg)](https://c.d/run)"), [pair("!", "https://c.d/run"), pair("b", "https://c.d/run")], "a badge");
        let two = of("[a](https://a.b/x(y) and [b](https://c.d) too)");
        assert_eq!(two, [pair("a", "https://a.b/x(y"), pair("b", "https://c.d")]);
        assert!(of("`https://a.b` `[t](https://a.b)`").is_empty(), "code stays plain");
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
        assert_eq!(s.iter().map(|s| (s.text.as_str(), s.link.is_some())).collect::<Vec<_>>(), [("a", true), ("→", true), ("b", true)]);
    }

    #[test]
    fn constructs_with_their_nesting() {
        use ConstructKind::*;
        let found = |t: &str| constructs(t).into_iter().map(|c| (c.kind, c.all, c.content)).collect::<Vec<_>>();
        assert_eq!(found("a **b *c*** d"), [(Bold, 2..11, 4..9), (Italic, 6..9, 7..8)]);
        assert_eq!(found("~~__x__~~"), [(Strike, 0..9, 2..7), (Bold, 2..7, 4..5)]);
        assert_eq!(found("***x***"), [(Bold, 0..7, 2..5), (Italic, 2..5, 3..4)]);
        assert_eq!(found("`**x**` [*y*](u)"), [(Code, 0..7, 1..6), (Link, 8..16, 9..12), (Italic, 9..12, 10..11)], "code is not gone into");
        assert_eq!(found("**https://a.b/c_d** x"), [(Bold, 0..19, 2..17), (Address, 2..17, 2..17)]);
        assert_eq!(found("[https://a.b](u)"), [(Link, 0..16, 1..12), (Address, 1..12, 1..12)]);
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
