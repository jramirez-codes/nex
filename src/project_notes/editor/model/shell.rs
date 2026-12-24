//! What a code block's Run button runs: a script's lines without their comments, or the
//! commands after the `$ ` prompts of a console session. Where that can't be told for sure,
//! the block has no Run button.

mod closed;
mod prompts;
#[cfg(test)]
mod refusals;
mod scanner;
#[cfg(test)]
mod tests;

use crate::project_notes::editor::model::shell::closed::closed;
use crate::project_notes::editor::model::shell::prompts::other_prompt;
use crate::project_notes::editor::model::shell::scanner::Scanner;

/// The languages whose blocks can be run.
const SHELLS: [&str; 4] = ["sh", "bash", "zsh", "console"];

/// The commands to run for a code block in language `lang` (the first word after its opening
/// fence) whose lines are `code`, joined with `\n`; `None` for a block that gets no Run button.
pub fn runnable(lang: &str, code: &[String]) -> Option<String> {
    if !SHELLS.iter().any(|s| lang.eq_ignore_ascii_case(s)) {
        return None;
    }
    // What runs has to be what shows.
    if code.iter().any(|l| l.contains(hidden)) {
        return None;
    }
    let lines: Vec<String> = code.iter().map(|l| printable(l)).collect();
    let first = lines.iter().find(|l| {
        let l = l.trim_start();
        !l.is_empty() && !l.starts_with('#')
    });
    let session = lang.eq_ignore_ascii_case("console") || first.is_some_and(|l| prompt(l).is_some());
    let kept = if session { session_commands(&lines)? } else { script(&lines)? };
    (!kept.iter().all(|l| blank(l))).then(|| kept.join("\n"))
}

/// Every line of a script, in order, without the comments.
fn script(lines: &[String]) -> Option<Vec<&str>> {
    let mut scanner = Scanner::default();
    let mut kept = Vec::with_capacity(lines.len());
    for line in lines {
        // A prompt among a script's lines: which of them are output can't be told.
        if !scanner.in_text() && (prompt(line).is_some() || !scanner.joined() && other_prompt(line, false)) {
            return None;
        }
        kept.push(scanner.line(line));
        if scanner.refuse {
            return None;
        }
    }
    // Left open, the shell would take whatever is typed next as part of it.
    // What isn't followed must at least close what it opens.
    let whole = if scanner.lost { closed(&kept) } else { !scanner.unfinished() };
    whole.then_some(kept)
}

/// The commands of a session, each with its continuation lines: all of them or none.
fn session_commands(lines: &[String]) -> Option<Vec<&str>> {
    let mut kept = Vec::new();
    let mut lines = lines.iter().peekable();
    while let Some(line) = lines.next() {
        let Some((indent, first)) = prompt(line) else {
            // Taken for output, another prompt's commands would be left out.
            if other_prompt(line, true) {
                return None;
            }
            continue;
        };
        let mut scanner = Scanner::default();
        let mut command = vec![scanner.line(first)];
        // Whether the continuation lines have the `> ` prompt: all or none do.
        let mut prompted = None;
        while scanner.unfinished() && !scanner.lost && !scanner.refuse {
            let next = lines.next()?;
            if prompt(next).is_some() {
                return None;
            }
            let (has_prompt, text) = continuation(next, indent)?;
            // Only a quote, a heredoc or a `\` is followed without the `> `: elsewhere a
            // bare line may be where the output starts.
            if prompted.is_some_and(|p| p != has_prompt) || (!has_prompt && !scanner.open_text()) {
                return None;
            }
            prompted = Some(has_prompt);
            command.push(scanner.line(text));
        }
        // A `> ` line right after a command that looks whole may well be the rest of it.
        let more = lines.peek().is_some_and(|l| {
            let l = l.trim_start();
            l == ">" || l.starts_with("> ")
        });
        if scanner.lost || scanner.refuse || more {
            return None;
        }
        if command.len() > 1 || !blank(command[0]) {
            kept.extend(command);
        }
    }
    Some(kept)
}

/// A `$ ` prompt line's indentation and command.
fn prompt(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start_matches([' ', '\t']);
    let command = rest.strip_prefix("$ ")?;
    Some((&line[..line.len() - rest.len()], command))
}

/// A continuation line of a command whose prompt is `indent` deep: whether it has the `> `
/// prompt, and its text. `None` for a `>` that may be a prompt or a redirect.
fn continuation<'a>(line: &'a str, indent: &str) -> Option<(bool, &'a str)> {
    let rest = line.strip_prefix(indent);
    if rest == Some(">") {
        return Some((true, ""));
    }
    if let Some(text) = rest.and_then(|r| r.strip_prefix("> ")) {
        return Some((true, text));
    }
    let text = rest.unwrap_or(line);
    (!text.trim_start().starts_with('>')).then_some((false, text))
}

/// `line` without control characters other than tab, so no hidden escape sequence gets to the
/// terminal.
fn printable(line: &str) -> String {
    line.chars().filter(|&c| c == '\t' || !c.is_control()).collect()
}

/// Characters that make text show as something else: bidi controls, characters of no width,
/// and blanks a shell takes for letters.
fn hidden(c: char) -> bool {
    matches!(c,
        // Of no width, or turning the text around.
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{feff}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e007f}'
        // Blank, but no blank to a shell.
        | '\u{a0}' | '\u{115f}' | '\u{1160}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}'
        | '\u{205f}' | '\u{2800}' | '\u{3000}' | '\u{3164}' | '\u{ffa0}')
}

fn blank(line: &str) -> bool {
    line.chars().all(|c| c == ' ' || c == '\t')
}
