//! Links in a line's text: where `[text](address)` and a bare `https://` address end, and what
//! opening one opens (an address written without a scheme, like `example.com`, as `https://`).

use std::ops::Range;

const BARE: &str = "https://";

/// What a link can open: a web page or a mail. Notes are written by agents too, so a link never
/// opens a file or starts another program.
const OPENS: [&str; 3] = ["https://", "http://", "mailto:"];

/// `[text](address)` at `i` of `chars[..hi]`: the text's range, the address's, and where the link
/// ends. The text can have links or images of its own (a badge), and so can the address have
/// paired brackets (`…/Rust_(film)`), be in `<…>`, and have a `"title"` after it.
pub fn bracketed(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, Range<usize>, usize)> {
    let mut depth = 0;
    let close = (i + 1..hi).find(|&j| {
        match chars[j] {
            '[' => depth += 1,
            ']' if depth == 0 => return true,
            ']' => depth -= 1,
            _ => {}
        }
        false
    })?;
    if close == i + 1 || close + 1 >= hi || chars[close + 1] != '(' {
        return None;
    }
    let from = close + 2;
    let (address, end) = destination(chars, from, hi).or_else(|| {
        let end = (from..hi).find(|&j| chars[j] == ')')?;
        Some((from..end, end))
    })?;
    Some((i + 1..close, address, end + 1))
}

/// The address that starts at `from`, after a link's `(`, and where its `)` is. `None` when what is
/// there isn't one well-formed address.
fn destination(chars: &[char], from: usize, hi: usize) -> Option<(Range<usize>, usize)> {
    let skip_space = |from: usize| (from..hi).find(|&j| !chars[j].is_whitespace());
    let from = skip_space(from)?;
    let (address, rest) = if chars[from] == '<' {
        let end = (from + 1..hi).find(|&j| matches!(chars[j], '<' | '>')).filter(|&j| chars[j] == '>')?;
        (from + 1..end, end + 1)
    } else {
        let mut depth = 0;
        let end = (from..hi).find(|&j| {
            match chars[j] {
                '(' => depth += 1,
                ')' if depth == 0 => return true,
                ')' => depth -= 1,
                c => return c.is_whitespace(),
            }
            false
        })?;
        // (Whitespace in brackets still open: they don't pair up.)
        if depth > 0 {
            return None;
        }
        (from..end, end)
    };
    let mut end = skip_space(rest)?;
    if end > rest && matches!(chars[end], '"' | '\'') {
        let quote = chars[end];
        end = skip_space((end + 1..hi).find(|&j| chars[j] == quote)? + 1)?;
    }
    (chars[end] == ')').then_some((address, end))
}

/// Whether `c` ends a bare address wherever it stands: a space, what no address holds, and the
/// quotes, brackets and stops of other scripts, which often have no space after them.
fn ends_address(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^' | '«' | '»' | '¡' | '¿')
        || matches!(c, '\u{2010}'..='\u{205e}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301f}')
        || matches!(c, '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff3d}' | '\u{ff5b}'..='\u{ff65}')
}

/// Whether the char at `j` is a hyphen or en dash inside a name (`Michelson–Morley`), which an
/// address can hold. (An em dash goes between words of a sentence.)
fn joins(chars: &[char], j: usize, hi: usize) -> bool {
    matches!(chars[j], '\u{2010}'..='\u{2013}') && j + 1 < hi && chars[j - 1].is_alphanumeric() && chars[j + 1].is_alphanumeric()
}

/// Where the bare `https://` address that starts at `i` of `chars[..hi]` ends, if one does. The
/// punctuation after an address in a sentence isn't its own, nor is a `**` or `~~`.
pub fn bare_end(chars: &[char], i: usize, hi: usize) -> Option<usize> {
    let starts = BARE.chars().enumerate().all(|(k, c)| i + k < hi && chars[i + k].eq_ignore_ascii_case(&c));
    if !starts || (i > 0 && chars[i - 1].is_ascii_alphanumeric()) {
        return None;
    }
    let from = i + BARE.len();
    // (`[` starts an IPv6 address.)
    if from >= hi || !(chars[from].is_alphanumeric() || chars[from] == '[') {
        return None;
    }
    let marks = |j: usize| matches!(chars[j], '*' | '~') && j + 1 < hi && chars[j + 1] == chars[j];
    let mut end = (from..hi).find(|&j| (ends_address(chars[j]) && !joins(chars, j, hi)) || marks(j)).unwrap_or(hi);
    if end < hi && chars[end] == '>' && chars[end - 1] == '-' {
        end -= 1; // the `-` of an arrow
    }
    // How many more of each closing bracket there are than of its opening one.
    let extra = |open: char, close: char| chars[from..end].iter().map(|c| i32::from(*c == close) - i32::from(*c == open)).sum::<i32>();
    let (mut round, mut square) = (extra('(', ')'), extra('[', ']'));
    while end > from {
        match chars[end - 1] {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '~' => {}
            ')' if round > 0 => round -= 1,
            ']' if square > 0 => square -= 1,
            _ => break,
        }
        end -= 1;
    }
    (end > from).then_some(end)
}

/// For each char, where the link that starts there ends (0: none does). Emphasis doesn't close
/// inside a link.
pub fn ends(chars: &[char]) -> Vec<usize> {
    let mut out = vec![0; chars.len()];
    let mut i = 0;
    while i < chars.len() {
        let end = match chars[i] {
            '[' => bracketed(chars, i, chars.len()).map(|(_, _, end)| end),
            'h' | 'H' => bare_end(chars, i, chars.len()),
            _ => None,
        };
        // Code comes before links.
        let code = (chars[i] == '`').then(|| (i + 1..chars.len()).find(|&j| chars[j] == '`')).flatten();
        out[i] = end.unwrap_or(0);
        i = end.or(code.map(|j| j + 1)).unwrap_or(i + 1);
    }
    out
}

/// What the link whose address is at `at` in `line` opens (see [`opens`]). In `<…>` an address can
/// have spaces.
pub fn opens_at(line: &str, at: Range<usize>) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let address: String = chars.get(at.clone())?.iter().collect();
    if at.start > 0 && chars[at.start - 1] == '<' {
        return opens(&address.trim().replace(char::is_whitespace, "%20"));
    }
    opens(&address)
}

/// What a link to `address` opens: the address without a `"title"` after it, and `https://` in
/// front of one written without a scheme that starts with a web host (`example.com/page`). `None`
/// when it isn't one that opens (see [`OPENS`]).
fn opens(address: &str) -> Option<String> {
    let address = address.split_whitespace().next()?;
    let known = |p: &str| address.len() > p.len() && address.get(..p.len()).is_some_and(|a| a.eq_ignore_ascii_case(p));
    if OPENS.into_iter().any(known) {
        return Some(address.to_owned());
    }
    web_host(address).then(|| format!("{BARE}{address}"))
}

/// Ends of names that are a file's far more often than a web host's: `[plan](plan.md)` is a
/// file next to the note, which a link never opens, not a site.
const FILE_ENDS: [&str; 34] = [
    "md", "markdown", "txt", "rs", "py", "js", "ts", "tsx", "jsx", "json", "toml", "yaml", "yml", "html", "htm", "css", "png", "jpg", "jpeg", "gif",
    "svg", "webp", "pdf", "sh", "lock", "csv", "log", "zip", "gz", "tar", "mp4", "webm", "mov", "go",
];

/// Whether `address`, which has no scheme, starts with a web host: dotted labels of letters,
/// digits and `-`, the last all letters and not a file's ending (unless it starts with `www.`),
/// then maybe a port, and then nothing or a path, query or fragment.
fn web_host(address: &str) -> bool {
    let host = address.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match host.split_once(':') {
        Some((name, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => name,
        Some(_) => return false,
        None => host,
    };
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let Some(last) = labels.last() else { return false };
    labels.len() >= 2
        && labels.iter().all(label_ok)
        && last.len() >= 2
        && last.chars().all(|c| c.is_ascii_alphabetic())
        && (host.to_ascii_lowercase().starts_with("www.") || !FILE_ENDS.contains(&last.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(text: &str) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        let i = text.find("http").map(|b| text[..b].chars().count())?;
        bare_end(&chars, i, chars.len()).map(|end| chars[i..end].iter().collect())
    }

    #[test]
    fn a_bare_address_ends_where_the_sentence_goes_on() {
        for (text, address) in [
            ("https://a.example", "https://a.example"),
            ("see https://a.example/b.", "https://a.example/b"),
            ("é (https://a.example/b), c", "https://a.example/b"),
            ("https://a.example/Rust_(film)", "https://a.example/Rust_(film)"),
            ("https://a.example/?q=1&r=2#top!", "https://a.example/?q=1&r=2#top"),
            ("[https://a.example]", "https://a.example"),
            ("<https://a.example>", "https://a.example"),
            ("https://a.example/x->y", "https://a.example/x"),
            ("**https://a.example**", "https://a.example"),
            ("https://[::1]:80/", "https://[::1]:80/"),
            ("“https://a.example/b”", "https://a.example/b"),
            ("https://a.example/b… and", "https://a.example/b"),
            ("看https://a.example/b。再看", "https://a.example/b"),
            ("（https://a.example/b）", "https://a.example/b"),
            ("https://a.example/é/日本", "https://a.example/é/日本"),
            ("https://a.example/b**です", "https://a.example/b"),
            ("https://a.example/Michelson–Morley_x", "https://a.example/Michelson–Morley_x"),
            ("https://a.example/b – and", "https://a.example/b"),
            ("https://a.example/b– and", "https://a.example/b"),
            ("https://a.example/b—and", "https://a.example/b"),
        ] {
            assert_eq!(bare(text).as_deref(), Some(address), "{text:?}");
        }
        for text in ["https://", "https:// a", "https://.", "xhttps://a.example", "http://a.example", "https:/a.example"] {
            assert_eq!(bare(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_long_run_of_brackets_is_trimmed_in_one_go() {
        let text = format!("https://a.example/{}", ")".repeat(200_000));
        assert_eq!(bare(&text).as_deref(), Some("https://a.example/"));
    }

    #[test]
    fn a_bracketed_link_ends_where_its_address_does() {
        for (text, label, address, rest) in [
            ("[a](https://a.example/x(y) and [b](https://b.example) too)", "a", "https://a.example/x(y", " and [b](https://b.example) too)"),
            ("[a](https://a.example/x_(y)) b)", "a", "https://a.example/x_(y)", " b)"),
            ("[a](https://a.example \"t (1)\") b", "a", "https://a.example", " b"),
            ("[a](<https://a.example/b c> 't') b", "a", "https://a.example/b c", " b"),
            ("[a](<https://a.example/b>)", "a", "https://a.example/b", ""),
            ("[![i](https://a.example/i.svg)](https://a.example/run)!", "![i](https://a.example/i.svg)", "https://a.example/run", "!"),
            ("[a]() b", "a", "", " b"),
            ("[a](<https://a.example/x) then [b](<https://b.example>) end", "a", "<https://a.example/x", " then [b](<https://b.example>) end"),
        ] {
            let chars: Vec<char> = text.chars().collect();
            let of = |r: Range<usize>| chars[r].iter().collect::<String>();
            let (l, a, end) = bracketed(&chars, 0, chars.len()).expect(text);
            assert_eq!((of(l).as_str(), of(a).as_str(), of(end..chars.len()).as_str()), (label, address, rest), "{text:?}");
        }
    }

    #[test]
    fn an_address_in_angle_brackets_can_have_spaces() {
        assert_eq!(opens_at("[a](<https://a.example/b c>)", 5..26).as_deref(), Some("https://a.example/b%20c"));
        assert_eq!(opens_at("[a](https://a.example/b c)", 4..25).as_deref(), Some("https://a.example/b"));
        assert_eq!(opens_at("[a](u)", 4..50), None);
    }

    #[test]
    fn only_web_and_mail_addresses_open() {
        for address in ["https://a.example", "http://localhost:3000", "mailto:a@b.example", "HTTPS://a.example"] {
            assert_eq!(opens(address).as_deref(), Some(address));
        }
        assert_eq!(opens(" https://a.example \"A title\"").as_deref(), Some("https://a.example"));
        for address in ["", "u", "https://", "file:///etc/passwd", "javascript:x", "../plan.md", "-x", "é"] {
            assert_eq!(opens(address), None, "{address:?}");
        }
    }

    #[test]
    fn an_address_without_a_scheme_opens_when_it_starts_with_a_web_host() {
        for (address, url) in [
            ("example.com", "https://example.com"),
            ("www.example.com/a?b=1#c", "https://www.example.com/a?b=1#c"),
            ("docs.a-b.example/page", "https://docs.a-b.example/page"),
            ("example.com:8080/x", "https://example.com:8080/x"),
            ("Example.COM", "https://Example.COM"),
            ("www.notes.md", "https://www.notes.md"),
        ] {
            assert_eq!(opens(address).as_deref(), Some(url), "{address:?}");
        }
        for address in [
            "plan.md",
            "notes/plan.md",
            "./example.com",
            "/etc/hosts",
            "~/x.com",
            "localhost:3000",
            "a..example.com",
            "-a.example.com",
            "a.example.c0m",
            "a.example.c",
            "example.com:x",
            "1.2.3.4",
            "README.MD",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert_eq!(opens(address), None, "{address:?}");
        }
    }
}
