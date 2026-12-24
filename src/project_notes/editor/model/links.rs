//! Links in a line's text: where `[text](address)` and a bare `https://` address end, and what
//! opening one opens.

use std::ops::Range;

const BARE: &str = "https://";

/// What a link can open: a web page or a mail. Notes are written by agents too, so a link never
/// opens a file or starts another program.
const OPENS: [&str; 3] = ["https://", "http://", "mailto:"];

/// `[text](address)` at `i` of `chars[..hi]`: the text's range, the address's, and where the link
/// ends. The address can have brackets of its own (`…/Rust_(film)`) when they pair up.
pub fn bracketed(chars: &[char], i: usize, hi: usize) -> Option<(Range<usize>, Range<usize>, usize)> {
    let close = (i + 1..hi).find(|&j| chars[j] == ']')?;
    if close == i + 1 || close + 1 >= hi || chars[close + 1] != '(' {
        return None;
    }
    let from = close + 2;
    let mut depth = 0;
    let paired = (from..hi).find(|&j| {
        match chars[j] {
            '(' => depth += 1,
            ')' if depth == 0 => return true,
            ')' => depth -= 1,
            _ => {}
        }
        false
    });
    let end = paired.or_else(|| (from..hi).find(|&j| chars[j] == ')'))?;
    Some((i + 1..close, from..end, end + 1))
}

/// Where the bare `https://` address that starts at `i` of `chars[..hi]` ends, if one does. The
/// punctuation after an address in a sentence isn't its own.
pub fn bare_end(chars: &[char], i: usize, hi: usize) -> Option<usize> {
    let starts = BARE.chars().enumerate().all(|(k, c)| i + k < hi && chars[i + k].eq_ignore_ascii_case(&c));
    if !starts || (i > 0 && chars[i - 1].is_alphanumeric()) {
        return None;
    }
    let from = i + BARE.len();
    let ends = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^');
    let mut end = (from..hi).find(|&j| ends(chars[j])).unwrap_or(hi);
    if end < hi && chars[end] == '>' && chars[end - 1] == '-' {
        end -= 1; // the `-` of an arrow
    }
    let count = |end: usize, c: char| chars[from..end].iter().filter(|x| **x == c).count();
    while end > from {
        let own = match chars[end - 1] {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '~' => false,
            ')' => count(end, '(') >= count(end, ')'),
            ']' => count(end, '[') >= count(end, ']'),
            _ => true,
        };
        if own {
            break;
        }
        end -= 1;
    }
    // (`[` starts an IPv6 address.)
    (end > from && (chars[from].is_alphanumeric() || chars[from] == '[')).then_some(end)
}

/// What a link to `address` opens: the address without a `"title"` after it. `None` when it isn't
/// one that opens (see [`OPENS`]).
pub fn opens(address: &str) -> Option<String> {
    let address = address.split_whitespace().next()?;
    let known = |p: &str| address.len() > p.len() && address.get(..p.len()).is_some_and(|a| a.eq_ignore_ascii_case(p));
    OPENS.into_iter().any(known).then(|| address.to_owned())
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
        ] {
            assert_eq!(bare(text).as_deref(), Some(address), "{text:?}");
        }
        for text in ["https://", "https:// a", "https://.", "xhttps://a.example", "http://a.example", "https:/a.example"] {
            assert_eq!(bare(text), None, "{text:?}");
        }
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
}
