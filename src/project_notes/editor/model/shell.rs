//! What a code block's Run button runs: the commands of a shell block, without comments, or
//! those after the `$ ` prompts of a console session.

/// The languages whose blocks can be run.
const SHELLS: [&str; 4] = ["sh", "bash", "zsh", "console"];

/// The commands to run for a code block in language `lang` (the first word after its opening
/// fence) whose lines are `code`, joined with `\n`; `None` for a block that gets no Run button.
pub fn runnable(lang: &str, code: &[String]) -> Option<String> {
    if !SHELLS.iter().any(|s| lang.eq_ignore_ascii_case(s)) {
        return None;
    }
    let lines: Vec<String> = code.iter().map(|l| printable(l)).collect();
    let first = lines.iter().find(|l| !blank(l));
    let session = lang.eq_ignore_ascii_case("console") || first.is_some_and(|l| prompt(l).is_some());
    let mut kept = if session {
        session_commands(&lines)
    } else {
        let mut scanner = Scanner::default();
        lines.iter().filter_map(|l| scanner.line(l)).collect()
    };
    // Blank lines of a quote or heredoc left open would end the text in a newline.
    while kept.last().is_some_and(|l| l.is_empty()) {
        kept.pop();
    }
    (!kept.is_empty()).then(|| kept.join("\n"))
}

/// The commands of a session: what follows each prompt, with its continuation lines.
fn session_commands(lines: &[String]) -> Vec<&str> {
    let mut kept = Vec::new();
    let mut scanner = Scanner::default();
    for line in lines {
        let source = if scanner.unfinished() {
            match line.as_str() {
                ">" => "",
                l => l.strip_prefix("> ").unwrap_or(l),
            }
        } else if let Some(command) = prompt(line) {
            scanner = Scanner::default();
            command
        } else {
            continue;
        };
        kept.extend(scanner.line(source));
    }
    kept
}

/// The command on a `$ ` prompt line.
fn prompt(line: &str) -> Option<&str> {
    line.trim_start_matches(' ').strip_prefix("$ ")
}

/// `line` without control characters other than tab, so no hidden escape sequence gets to the
/// terminal.
fn printable(line: &str) -> String {
    line.chars().filter(|&c| c == '\t' || !c.is_control()).collect()
}

fn blank(line: &str) -> bool {
    line.chars().all(|c| c == ' ' || c == '\t')
}

fn ends_in_backslash(line: &str) -> bool {
    (line.len() - line.trim_end_matches('\\').len()) % 2 == 1
}

#[derive(Clone, Copy)]
enum Quote {
    Single,
    Double,
    /// `$'...'`, in which `\` escapes.
    Ansi,
}

/// A heredoc that was opened and has not ended.
struct Heredoc {
    delimiter: String,
    /// `<<-`: the closing line may be indented with tabs.
    strip_tabs: bool,
}

/// Goes through shell text line by line, keeping what it is inside of.
#[derive(Default)]
struct Scanner {
    quote: Option<Quote>,
    /// Opened heredocs, in the order their bodies come.
    heredocs: Vec<Heredoc>,
    /// The lines now are the first heredoc's body.
    in_body: bool,
    /// The last line ended in an unescaped backslash.
    continued: bool,
    /// Met nesting this doesn't follow: keep everything from here on as it is.
    verbatim: bool,
}

impl Scanner {
    /// Whether the next line belongs to the command so far.
    fn unfinished(&self) -> bool {
        self.continued || self.quote.is_some() || !self.heredocs.is_empty()
    }

    /// Go past a line; what of it is to be run, if anything.
    fn line<'a>(&mut self, line: &'a str) -> Option<&'a str> {
        if self.in_body {
            self.body(line);
            return Some(line);
        }
        if self.verbatim {
            self.continued = ends_in_backslash(line);
            return Some(line);
        }
        let quoted = self.quote.is_some();
        let kept = self.code(line);
        if self.verbatim {
            self.continued = ends_in_backslash(line);
        }
        self.in_body = !self.heredocs.is_empty() && self.quote.is_none() && !self.continued;
        (quoted || !blank(kept)).then_some(kept)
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
        let joined = std::mem::take(&mut self.continued);
        let mut word_start = true;
        // The end of the last escaped char, which trimming must not reach into.
        let mut escaped = 0;
        // Inside `((` and `))`, where `<<` is a shift. Only within a line: `((a) && b)` is two
        // subshells, which must not take the lines after it along.
        let mut arithmetic = false;
        let mut i = 0;
        while let Some(c) = line[i..].chars().next() {
            let rest = &line[i..];
            let mut step = c.len_utf8();
            let mut starts_word = false;
            match (self.quote, c) {
                (Some(Quote::Single), '\'') | (Some(Quote::Ansi), '\'') | (Some(Quote::Double), '"') => self.quote = None,
                (Some(Quote::Single), _) => {}
                (_, '\\') => match rest[1..].chars().next() {
                    Some(next) => {
                        step += next.len_utf8();
                        escaped = i + step;
                    }
                    None => self.continued = true,
                },
                (Some(Quote::Ansi), _) => {}
                (_, '`') => self.give_up(),
                (_, '$') if rest.starts_with("$$") => step = 2,
                (Some(Quote::Double), '$') if rest.starts_with("$(") || rest.starts_with("${") => self.give_up(),
                (Some(Quote::Double), _) => {}
                (None, '$') if rest.starts_with("$'") => {
                    self.quote = Some(Quote::Ansi);
                    step = 2;
                }
                (None, '\'') => self.quote = Some(Quote::Single),
                (None, '"') => self.quote = Some(Quote::Double),
                (None, '#') if word_start && (!joined || line[..i].ends_with([' ', '\t'])) => {
                    let before = line[..i].trim_end_matches([' ', '\t']).len();
                    return &line[..before.max(escaped)];
                }
                (None, '(') if rest.starts_with("((") => {
                    arithmetic = true;
                    step = 2;
                }
                (None, ')') if arithmetic && rest.starts_with("))") => {
                    arithmetic = false;
                    step = 2;
                }
                (None, '<') if arithmetic => {}
                (None, '<') if rest.starts_with("<<<") => step = 3,
                (None, '<') if rest.starts_with("<<") => step = self.open_heredoc(rest),
                (None, ' ' | '\t' | ';') => starts_word = true,
                (None, _) => {}
            }
            if self.verbatim {
                break;
            }
            word_start = starts_word;
            i += step;
        }
        line
    }

    fn give_up(&mut self) {
        self.verbatim = true;
        self.quote = None;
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

#[cfg(test)]
mod tests {
    use crate::project_notes::editor::model::shell::runnable;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(String::from).collect()
    }

    fn run(lang: &str, text: &str) -> Option<String> {
        runnable(lang, &lines(text))
    }

    fn kept(lang: &str, text: &str) {
        assert_eq!(run(lang, text).as_deref(), Some(text), "{text:?}");
    }

    fn becomes(lang: &str, text: &str, commands: &str) {
        assert_eq!(run(lang, text).as_deref(), Some(commands), "{text:?}");
    }

    #[test]
    fn only_shell_languages_run() {
        for lang in ["sh", "bash", "zsh", "console", "Bash"] {
            becomes(lang, "$ ls", "ls");
        }
        for lang in ["rust", "text", "fish", ""] {
            assert_eq!(run(lang, "ls"), None, "{lang}");
        }
    }

    #[test]
    fn a_block_with_nothing_to_run_has_no_button() {
        assert_eq!(runnable("sh", &[]), None);
        assert_eq!(run("sh", "\n  \n# one\n   # two\n"), None);
    }

    #[test]
    fn lines_stay_in_order() {
        becomes("sh", "cd /tmp\n\nls\npwd", "cd /tmp\nls\npwd");
    }

    #[test]
    fn comments_go_but_other_hashes_stay() {
        becomes("sh", "# list\nls   # all\nls;# x", "ls\nls;");
        becomes("sh", "echo a\\  # c", "echo a\\ ");
        becomes("sh", "a \\\n  # why\n  b", "a \\\n  b");
        for text in
            ["echo a#b", "echo \"# no\"", "echo '# no'", "echo \\# no", "echo ${#x}", "echo $#", "echo \\ #x", "echo $'it\\'s # no'", "echo a\\\n#b"]
        {
            kept("sh", text);
        }
    }

    #[test]
    fn an_apostrophe_in_a_comment_opens_no_quote() {
        becomes("sh", "# don't\nls # won't\npwd # x", "ls\npwd");
    }

    #[test]
    fn heredocs_are_kept_exactly() {
        let body = "cat <<EOF\n# line\n\n  EOF\nEOF";
        becomes("sh", &format!("{body}\n# after\nls"), &format!("{body}\nls"));
        kept("sh", "cat <<-EOF\n\t# a\n\n\tEOF");
        kept("sh", "cat <<'EOF'\n# a\nEOF");
        kept("sh", "cat <<A <<\\B\n# a\nA\n\n# b\nB");
        kept("sh", "cat <<EOF \\\n  -n\n# a\nEOF");
        becomes("sh", "cat <<< EOF\n# c\nls", "cat <<< EOF\nls");
        becomes("sh", "cat <<\n# c\nls", "cat <<\nls");
    }

    #[test]
    fn a_shift_in_arithmetic_opens_no_heredoc() {
        for command in ["echo $((1<<2))", "echo $((1 << n))", "((x <<= 2))"] {
            let text = format!("$ {command}\n4\n$ ls");
            becomes("console", &text, &format!("{command}\nls"));
        }
        becomes("console", "$ ((true) && ls)\nfile\n$ pwd", "((true) && ls)\npwd");
        kept("sh", "((true) && ls)\ncat <<EOF\n# a\nEOF");
        becomes("sh", "echo $((1<<2))\n# c\nls", "echo $((1<<2))\nls");
        kept("sh", "(cat <<EOF\n# a\nEOF\n)");
        kept("sh", "((n<<=1)); cat <<EOF\n# a\nEOF");
    }

    #[test]
    fn a_quoted_string_over_lines_is_kept() {
        kept("sh", "echo \"a # b\n\n# c\" 'd\n#e'");
    }

    #[test]
    fn nesting_it_does_not_follow_is_kept_as_it_is() {
        kept("sh", "echo \"$(echo \"a # b\")\"");
        kept("sh", "echo \"${x:- #}\" # c\n\n# d");
        kept("sh", "echo `date` # c");
    }

    #[test]
    fn a_session_runs_only_its_prompts() {
        let text = "$ ls # all\nfile\n> not this\n  $ pwd\n/home/user\n# whoami";
        becomes("console", text, "ls\npwd");
        becomes("bash", "\n$ ls\nfile", "ls");
        assert_eq!(run("console", "ls\n# root"), None);
    }

    #[test]
    fn a_session_command_can_go_over_lines() {
        becomes("console", "$ a \\\n> b \\\nc\nout", "a \\\nb \\\nc");
        becomes("console", "$ echo 'x\n>\n> y'\nout", "echo 'x\n\ny'");
        becomes("console", "$ cat <<EOF\n> # a\n> EOF\n# a\n$ ls", "cat <<EOF\n# a\nEOF\nls");
        becomes("console", "$ echo `date`\nMonday", "echo `date`");
        becomes("console", "$ echo \"$(a)\" \\\n> b\nout\n$ ls # c", "echo \"$(a)\" \\\nb\nls");
    }

    #[test]
    fn control_characters_are_removed() {
        becomes("sh", "ls\u{1b}[201~\r\n\tpwd", "ls[201~\n\tpwd");
    }

    /// Xorshift: enough to make blocks, and the same ones every run.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
        }

        fn pick<T: Copy>(&mut self, of: &[T]) -> T {
            of[self.below(of.len())]
        }
    }

    #[test]
    fn any_block_gives_clean_commands() {
        const FRAGMENTS: [&str; 26] = [
            "'", "\"", "#", " ", "<<EOF", "<<-", "EOF", "\\", "$ ", "> ", "$(", "${", "`", "$'", "ls", "a", ";", "é", "日本", "\t", "\u{1b}", "\r",
            "\u{85}", "<<<", "((", "))",
        ];
        const LANGS: [&str; 7] = ["sh", "bash", "zsh", "console", "Console", "rust", ""];
        for seed in 1..=2000u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let lang = rng.pick(&LANGS);
            let code: Vec<String> = (0..rng.below(7)).map(|_| (0..rng.below(6)).map(|_| rng.pick(&FRAGMENTS)).collect()).collect();
            let result = runnable(lang, &code);
            let at = format!("seed {seed}: {lang:?} {code:?} -> {result:?}");
            if lang == "rust" || lang.is_empty() {
                assert_eq!(result, None, "{at}");
                continue;
            }
            if let Some(text) = &result {
                assert!(!text.is_empty() && !text.ends_with('\n'), "{at}");
                let clean = |c: char| c == '\n' || c == '\t' || !c.is_control();
                assert!(text.chars().all(clean), "{at}");
            }
            let prompted = |l: &String| l.trim_start_matches(' ').starts_with("$ ");
            let console = lang.eq_ignore_ascii_case("console");
            if console && !code.iter().any(prompted) {
                // A control char before the prompt is removed, which can uncover one.
                if !code.iter().any(|l| l.contains(char::is_control)) {
                    assert_eq!(result, None, "{at}");
                }
            }
            let plain = |l: &String| !l.trim().is_empty() && !l.contains('#') && !l.contains(char::is_control);
            let session = console || code.first().is_some_and(prompted);
            if !session && !code.is_empty() && code.iter().all(plain) {
                assert_eq!(result, Some(code.join("\n")), "{at}");
            }
        }
    }
}
