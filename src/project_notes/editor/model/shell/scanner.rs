//! Goes through shell text line by line, keeping what it is inside of: enough to find the
//! comments and the end of a command, and to know when neither can be told.

#[derive(Clone, Copy)]
enum Quote {
    Single,
    Double,
    /// `$'...'`, in which `\` escapes.
    Ansi,
}

/// What a command has opened and not yet closed.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Paren,
    Brace,
    Fi,
    Done,
    Esac,
}

/// A heredoc that was opened and has not ended.
struct Heredoc {
    delimiter: String,
    /// `<<-`: the closing line may be indented with tabs.
    strip_tabs: bool,
}

#[derive(Default)]
pub(super) struct Scanner {
    quote: Option<Quote>,
    /// Opened heredocs, in the order their bodies come.
    heredocs: Vec<Heredoc>,
    /// The lines now are the first heredoc's body.
    in_body: bool,
    /// The last line ended in an unescaped backslash; whether a space was before it.
    continued: Option<bool>,
    /// Open parentheses of a `((`, where `<<` is a shift.
    arithmetic: usize,
    open: Vec<Open>,
    /// The command so far ends in `|`, `||`, `&&` or a function's `()`.
    operator: bool,
    /// Met something this doesn't follow: everything from there on is kept as it is.
    pub(super) lost: bool,
    /// Some of what was kept is, or may be, a comment, which zsh would run.
    pub(super) comment_stays: bool,
}

impl Scanner {
    /// The next line is a quote's or a heredoc's text.
    pub(super) fn in_text(&self) -> bool {
        self.in_body || self.quote.is_some()
    }

    /// Something is open that would take in whatever is typed next.
    pub(super) fn open_text(&self) -> bool {
        self.continued.is_some() || self.quote.is_some() || self.arithmetic > 0 || !self.heredocs.is_empty()
    }

    /// Whether the next line belongs to the command so far.
    pub(super) fn unfinished(&self) -> bool {
        self.open_text() || !self.open.is_empty() || self.operator
    }

    /// Go past a line; what of it is to be run.
    pub(super) fn line<'a>(&mut self, line: &'a str) -> &'a str {
        if self.in_body {
            self.body(line);
            return line;
        }
        if self.lost {
            self.comment_stays |= may_comment(line);
            return line;
        }
        let kept = self.code(line);
        self.in_body = !self.lost && !self.heredocs.is_empty() && self.quote.is_none() && self.arithmetic == 0 && self.continued.is_none();
        kept
    }

    /// A line of a heredoc's body, which may be the one that ends it.
    fn body(&mut self, line: &str) {
        let heredoc = &self.heredocs[0];
        let end = if heredoc.strip_tabs { line.trim_start_matches('\t') } else { line };
        if end == heredoc.delimiter {
            self.heredocs.remove(0);
            self.in_body = !self.heredocs.is_empty();
        }
    }

    /// Scan a line of commands; the line without its comment.
    fn code<'a>(&mut self, line: &'a str) -> &'a str {
        let joined = self.continued.take();
        let mut word_start = joined != Some(false);
        // Where a word here would name a command, or be a keyword.
        let mut command = joined.is_none() && self.quote.is_none();
        // The end of the last escaped char, which trimming must not reach into.
        let mut escaped = 0;
        let mut i = 0;
        while let Some(c) = line[i..].chars().next() {
            let (before, rest) = line.split_at(i);
            let mut step = c.len_utf8();
            let mut starts_word = false;
            let was_command = command;
            if self.quote.is_none() && !matches!(c, ' ' | '\t' | '#') {
                command = false;
                self.operator = false;
            }
            match (self.quote, c) {
                (Some(Quote::Single | Quote::Ansi), '\'') | (Some(Quote::Double), '"') => self.quote = None,
                (Some(Quote::Single), _) => {}
                (_, '\\') => match rest[1..].chars().next() {
                    Some(next) => {
                        step += next.len_utf8();
                        escaped = i + step;
                    }
                    None => self.continued = Some(word_start),
                },
                (Some(Quote::Ansi), _) => {}
                (_, '`') => step = self.step_over(rest, 1, '`'),
                (_, '$') if rest.starts_with("$$") => step = 2,
                (_, '$') if rest.starts_with("${") => step = self.step_over(rest, 2, '}'),
                (_, '$') if rest.starts_with("$[") => self.give_up(rest),
                (Some(Quote::Double), '$') if rest.starts_with("$((") => self.give_up(rest),
                (Some(Quote::Double), '$') if rest.starts_with("$(") => step = self.step_over(rest, 2, ')'),
                (Some(Quote::Double), _) => {}
                (None, '$') if rest.starts_with("$'") => {
                    self.quote = Some(Quote::Ansi);
                    step = 2;
                }
                (None, '\'') => self.quote = Some(Quote::Single),
                (None, '"') => self.quote = Some(Quote::Double),
                (None, '#') if word_start => {
                    // In arithmetic or a pattern it may be none; after a `\` it can't go.
                    if self.arithmetic > 0 || before.ends_with(['(', ')']) {
                        self.give_up(rest);
                    } else if joined.is_some() {
                        self.comment_stays = true;
                    } else {
                        let end = before.trim_end_matches([' ', '\t']).len();
                        return &line[..end.max(escaped)];
                    }
                    return line;
                }
                (None, '(') if self.arithmetic > 0 => self.arithmetic += 1,
                (None, ')') if self.arithmetic > 0 => {
                    self.arithmetic -= 1;
                    if self.arithmetic == 1 {
                        // Without a second `)` it was two subshells, not arithmetic.
                        if rest.starts_with("))") {
                            self.arithmetic = 0;
                            step = 2;
                        } else {
                            self.give_up(rest);
                        }
                    }
                }
                (None, '<') if self.arithmetic > 0 => {}
                (None, '(') if rest.starts_with("((") => {
                    self.arithmetic = 2;
                    step = 2;
                }
                (None, '(') => {
                    self.open.push(Open::Paren);
                    (starts_word, command) = (true, true);
                }
                (None, ')') => {
                    self.close(Open::Paren);
                    // `name()` still needs its body.
                    let name = before.trim_end().strip_suffix('(');
                    self.operator = name.is_some_and(|n| !n.ends_with(['=', '$', '<', '>']));
                    (starts_word, command) = (true, true);
                }
                (None, '<') if rest.starts_with("<<<") => step = 3,
                (None, '<') if rest.starts_with("<<") => step = self.open_heredoc(rest),
                (None, '|') => {
                    self.operator = !before.ends_with('>');
                    (starts_word, command) = (true, true);
                }
                (None, '&') => {
                    self.operator = before.ends_with(['&', '|']);
                    (starts_word, command) = (true, true);
                }
                (None, ';') => (starts_word, command) = (true, true),
                (None, ' ' | '\t') => starts_word = true,
                (None, _) if word_start => {
                    let end = rest.find([' ', '\t', ';', '&', '|', '(', ')', '<', '>']);
                    let word = &rest[..end.unwrap_or(rest.len())];
                    if let Some(next) = self.keyword(word, was_command) {
                        step = word.len();
                        command = next;
                    }
                }
                (None, _) => {}
            }
            if self.lost {
                break;
            }
            word_start = starts_word;
            i += step;
        }
        line
    }

    /// Take in a word that opens or closes part of a command; whether a command follows it.
    fn keyword(&mut self, word: &str, command: bool) -> Option<bool> {
        // A `{` counts anywhere: `function f {`.
        if word == "{" {
            self.open.push(Open::Brace);
            return Some(true);
        }
        if !command {
            return None;
        }
        match word {
            "if" => self.open.push(Open::Fi),
            "while" | "until" => self.open.push(Open::Done),
            "for" | "select" => {
                self.open.push(Open::Done);
                return Some(false);
            }
            "case" => {
                self.open.push(Open::Esac);
                return Some(false);
            }
            "fi" => self.close(Open::Fi),
            "done" => self.close(Open::Done),
            "esac" => self.close(Open::Esac),
            "}" => self.close(Open::Brace),
            "then" | "do" | "else" | "elif" | "!" | "time" => {}
            _ => return None,
        }
        Some(true)
    }

    fn close(&mut self, what: Open) {
        if self.open.last() == Some(&what) {
            self.open.pop();
        }
    }

    /// Step over the substitution `rest` starts with, `skip` bytes of opening and then up to
    /// `close`, if it is plain enough to hold no quoting of its own.
    fn step_over(&mut self, rest: &str, skip: usize, close: char) -> usize {
        match plain(&rest[skip..], close) {
            Some(len) => skip + len,
            None => {
                self.give_up(rest);
                skip
            }
        }
    }

    /// Stop following, at `rest` of a line.
    fn give_up(&mut self, rest: &str) {
        self.lost = true;
        self.comment_stays |= may_comment(rest);
        self.quote = None;
        self.arithmetic = 0;
        self.heredocs.clear();
    }

    /// Read the `<<` or `<<-` that `rest` starts with and its word; the bytes they take.
    fn open_heredoc(&mut self, rest: &str) -> usize {
        let strip_tabs = rest[2..].starts_with('-');
        let operator = 2 + usize::from(strip_tabs);
        let word = rest[operator..].trim_start_matches([' ', '\t']);
        let (delimiter, len) = delimiter(word);
        if len == 0 || word.starts_with('#') {
            return operator;
        }
        self.heredocs.push(Heredoc { delimiter, strip_tabs });
        rest.len() - word.len() + len
    }
}

/// The bytes up to and including `close`, if nothing before it needs following.
fn plain(body: &str, close: char) -> Option<usize> {
    let braces = close == '}';
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            _ if c == close => return Some(i + 1),
            '\\' if braces => {
                chars.next();
            }
            '\\' | '\'' | '"' | '`' | '(' | '{' => return None,
            '#' | '<' if !braces => return None,
            _ => {}
        }
    }
    None
}

/// Whether there is a `#` in `text` that could start a comment.
fn may_comment(text: &str) -> bool {
    text.match_indices('#').any(|(i, _)| {
        let before = &text[..i];
        before.is_empty() || before.ends_with([' ', '\t', ';', '&', '|', '(', ')', '`', '<', '>'])
    })
}

/// The word `text` starts with, without its quotes and backslashes, and the bytes it takes.
fn delimiter(text: &str) -> (String, usize) {
    let mut word = String::new();
    let mut quote = None;
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None => match c {
                '\'' | '"' => quote = Some(c),
                '\\' => word.extend(chars.next().map(|(_, next)| next)),
                ' ' | '\t' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => return (word, i),
                _ => word.push(c),
            },
        }
    }
    (word, text.len())
}
