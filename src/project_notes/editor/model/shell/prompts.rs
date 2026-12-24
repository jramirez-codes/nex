//! Lines that start like a shell's prompt other than `$ `: after one, which lines are output
//! can't be told.
//!
//! The shape: a line has a prompt's sign (`$`, `%`, `#`, `>`, `❯`, …) where no command would
//! have one: as its first word, at the end of its first word, or a few words after a first
//! word that no command looks like (`user@host`, `(venv)`, a folder, `PS`).

/// How many words into a line a prompt's sign is looked for.
const WORDS: usize = 6;

/// Whether `line` starts like a prompt. `among_output` leaves out the signs that programs
/// print at a line's start too (`>`, `➜`, `✔`).
pub(super) fn other_prompt(line: &str, among_output: bool) -> bool {
    let line = line.trim_start_matches([' ', '\t']);
    if line.starts_with('#') {
        return false;
    }
    let mut words = line.split([' ', '\t']).filter(|w| !w.is_empty()).peekable();
    // `(venv)` and `(base)` before the prompt proper.
    let mut environment = false;
    while words.next_if(|w| named_group(w)).is_some() {
        environment = true;
    }
    let words: Vec<&str> = words.take(WORDS).collect();
    let Some(&first) = words.first() else {
        return false;
    };
    let rest = &words[1..];
    if matches!(first, "$" | "%" | "❯") || dollar_and_selector(first) {
        return true;
    }
    if !environment && !among_output && (matches!(first, ">" | ">>>") || symbol(first)) {
        return true;
    }
    // `bash-5.2$`, `host%`, `sh-5.1#`.
    if ends_in_sign(first) {
        return true;
    }
    // `C:\>`, `~/src>`, `PS C:\>`.
    let angled = |w: &&str| w.len() > 1 && w.ends_with('>');
    if angled(&first) && (first.contains(":\\") || first.starts_with(['~', '/'])) {
        return true;
    }
    if first.starts_with("PS>") || first == "PS" && rest.iter().any(angled) {
        return true;
    }
    // `user@host:~ $`, `[user@host dir]$`, fish's `user@host ~/d>`.
    let lone = |w: &&str| matches!(*w, "$" | "%" | "#");
    if first.contains('@') && !first.contains('=') && !first.starts_with(['\'', '"', '-', '$']) {
        let dir = |w: &&str| angled(w) && w.starts_with(['~', '/']);
        return rest.iter().any(|w| lone(w) || ends_in_sign(w) || dir(w));
    }
    // `~/src $`.
    if (first == "~" || first.starts_with("~/") || first.starts_with('/')) && rest.first().is_some_and(|w| matches!(*w, "$" | "%" | "❯")) {
        return true;
    }
    // `host:dir user$`.
    first.len() > 1 && first.contains(':') && !first.contains('=') && rest.iter().take(2).any(|w| ends_in_sign(w))
}

/// A word such as `bash-5.2$` or `host%`, which no command is: not `100%`, nor `X=a$`.
fn ends_in_sign(word: &str) -> bool {
    let Some(name) = word.strip_suffix(['$', '%', '#']) else {
        return false;
    };
    !name.is_empty()
        && !word.starts_with(['$', '\'', '"', '('])
        && !name.ends_with('\\')
        // Nor `ls;#`, a command with a comment.
        && !name.contains(['=', ';', '&', '|', '<'])
        && !name.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
}

/// `(venv)`, but not `((i++))` or `(ls)>`.
fn named_group(word: &str) -> bool {
    word.strip_prefix('(').and_then(|w| w.strip_suffix(')')).is_some_and(|name| !name.is_empty() && !name.contains(['(', ')']))
}

/// `$` with a variation selector, which shows as `$`.
fn dollar_and_selector(word: &str) -> bool {
    word.strip_prefix('$').is_some_and(|rest| rest.starts_with(|c| ('\u{fe00}'..='\u{fe0f}').contains(&c)))
}

/// A word of signs beyond ASCII, such as `➜` or `»`: no command is named so.
fn symbol(word: &str) -> bool {
    word == "λ" || word.chars().all(|c| !c.is_ascii() && !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use crate::project_notes::editor::model::shell::runnable;

    fn run(lang: &str, text: &str) -> Option<String> {
        runnable(lang, &text.split('\n').map(String::from).collect::<Vec<_>>())
    }

    const PROMPTS: [&str; 31] = [
        "$\tls",
        "$\u{fe0f} ls",
        "$\u{fe00}ls",
        "% ls",
        "> ls",
        ">>> print(1)",
        "user@devbox:~$ ls",
        "root@devbox:/# ls",
        "user@devbox dir % ls",
        "user@devbox ~ $ ls",
        "user@devbox ~/d> ls",
        "[user@devbox dir]$ ls",
        "[root@devbox ~]# ls",
        "(venv) $ ls",
        "(base) user@devbox ~ % ls",
        "~/src $ ls",
        "/tmp % ls",
        "~/src> ls",
        "devbox:~ user$ ls",
        "bash-5.2$ ls",
        "sh-5.1# ls",
        "devbox% ls",
        "➜  dir git:(main) ✗ ls",
        "❯ ls",
        "λ ls",
        "» ls",
        "PS C:\\> dir",
        "PS> dir",
        "C:\\Users\\x> dir",
        "  % ls",
        "$",
    ];

    #[test]
    fn a_script_with_another_prompt_has_no_button() {
        for prompt in PROMPTS {
            for lang in ["sh", "bash", "zsh"] {
                let first = format!("{prompt}\necho wrote > out.txt");
                assert_eq!(run(lang, &first), None, "{first:?}");
                let later = format!("# c\n\nls\n{prompt}\necho wrote > out.txt");
                assert_eq!(run(lang, &later), None, "{later:?}");
            }
        }
    }

    #[test]
    fn a_console_block_runs_nothing_beside_another_prompt() {
        for prompt in PROMPTS {
            assert_eq!(run("console", &format!("{prompt}\nout")), None, "{prompt:?}");
            // `>` and signs such as `➜` are what programs print, too.
            if prompt.starts_with(['>', '➜', 'λ', '»']) {
                continue;
            }
            let mixed = format!("$ ls\nout\n{prompt}\n$ rm x");
            assert_eq!(run("console", &mixed), None, "{mixed:?}");
        }
    }

    #[test]
    fn what_programs_print_stays_output() {
        for out in [
            "> app@1.0.0 build",
            "➜  Local: http://localhost:5173/",
            "✔ done",
            "100% [====]",
            "45.5% 12#",
            "me@example-host.invalid wrote 3 files",
            "error: cost is 5 $",
            "# root",
        ] {
            let text = format!("$ ls\nfirst\n{out}\n$ pwd");
            assert_eq!(run("console", &text).as_deref(), Some("ls\npwd"), "{text:?}");
        }
    }

    #[test]
    fn ordinary_first_lines_run() {
        for text in [
            "(cd x && make)",
            "(cd x) > log",
            "((i++))",
            "( ls ) > f",
            "[ -f x ] && y",
            "[[ -n $x ]] && y",
            "$EDITOR file",
            "$(which x) y",
            "~/bin/x",
            "~/bin/x > log",
            "~/bin/x $HOME",
            "/usr/bin/env ls > f",
            "\"$HOME/x\"",
            "'a$' b",
            "%1",
            "X=50% make",
            "X=a$ make",
            "EMAIL=a@example-host.invalid make > log",
            ":> f",
            ": > f",
            "2> err ls",
            ">f",
            "echo 100% done",
            "echo a$ b % c > d",
            "ssh user@devbox ls > f",
            "make \\\n> log",
            "cat <<EOF\n% not a prompt\nuser@devbox:~$ x\nEOF",
            "echo 'a\n% b'",
        ] {
            assert_eq!(run("sh", text).as_deref(), Some(text), "{text:?}");
        }
    }
}
