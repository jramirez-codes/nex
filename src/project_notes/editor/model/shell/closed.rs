//! For a script the scanner gave up on: whether everything it opens is closed, so that
//! running it leaves no shell waiting for the rest.

use crate::project_notes::editor::model::shell::scanner::Scanner;

/// Whether `lines` end with nothing open.
pub(super) fn closed(lines: &[&str]) -> bool {
    let Some(skeleton) = skeleton(&lines.join("\n")) else {
        return false;
    };
    // What is left has no nesting to lose the scanner: it can tell an open `if` or `&&`.
    let mut scanner = Scanner::default();
    for line in skeleton.split('\n') {
        scanner.line(line);
    }
    !scanner.lost && !scanner.unfinished()
}

/// `text` with each quoted string and substitution as a `_`; `None` if one of them stays
/// open, or there is a heredoc, whose end can't be told here.
fn skeleton(text: &str) -> Option<String> {
    let mut left = String::new();
    // What is open, innermost last: a quote, `(`, `{` or a backtick. `A` is `$'`.
    let mut open: Vec<char> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let top = open.last().copied();
        match (top, c) {
            (Some('\''), '\'') | (Some('A'), '\'') | (Some('"'), '"') | (Some('`'), '`') => {
                open.pop();
            }
            (Some('\''), _) => {}
            (_, '\\') => {
                // A `\` with nothing after it waits for the next line.
                let next = chars.next()?;
                if top.is_none() {
                    left.extend([c, next]);
                }
            }
            (Some('A'), _) => {}
            (_, '`') => push(&mut open, &mut left, '`'),
            (_, '$') => match chars.peek() {
                Some(&next @ ('(' | '{')) => {
                    chars.next();
                    push(&mut open, &mut left, next);
                }
                Some('\'') if top != Some('"') => {
                    chars.next();
                    push(&mut open, &mut left, 'A');
                }
                Some('$') => {
                    chars.next();
                }
                _ if top.is_none() => left.push(c),
                _ => {}
            },
            (Some('"'), _) => {}
            (_, '\'' | '"') => push(&mut open, &mut left, c),
            (_, '<') if chars.peek() == Some(&'<') => {
                chars.next();
                chars.next_if_eq(&'<')?;
                if top.is_none() {
                    left.push_str("<<<");
                }
            }
            // A subshell of the script itself stays for the scanner.
            (None, _) => left.push(c),
            (_, '(') => open.push(c),
            (Some('('), ')') | (Some('{'), '}') => {
                open.pop();
            }
            _ => {}
        }
    }
    open.is_empty().then_some(left)
}

fn push(open: &mut Vec<char>, left: &mut String, what: char) {
    if open.is_empty() {
        left.push('_');
    }
    open.push(what);
}
