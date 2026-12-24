//! Lines that start like a shell's prompt other than `$ `: after one, which lines are output
//! can't be told.
//!
//! What the first word is decides. A prompt's sign (`$`, `%`, `❯`, …), a word that ends in one,
//! and `user@host` are never a command, whatever follows. A folder is one only where a sign
//! stands in the next few words, as `~/bin/x` may be a program. `(venv)` before it changes
//! nothing. Among a session's output, what a program may print needs a sign, too.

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
    // (curl heads its progress with `% Total    % Received`.)
    if among_output && first == "%" && rest.first() == Some(&"Total") {
        return false;
    }
    if matches!(first, "$" | "%" | "❯") || dollar_and_selector(first) {
        return true;
    }
    if symbol(first) && (!among_output || environment && matches!(first, "➜" | "λ" | "»")) {
        return true;
    }
    // (`(ls) > f` is a command.)
    if matches!(first, ">" | ">>>") && !environment && !among_output {
        return true;
    }
    // `bash-5.2$`, `host%`, `sh-5.1#`, and git's branch: `repo (main)$`, `repo (main) $`.
    if ends_in_sign(first) || branch_and_sign(first) && !first.ends_with('>') || rest.iter().any(|w| branch_and_sign(w)) {
        return true;
    }
    if !among_output && (rest.contains(&"❯") || words.windows(2).any(|w| named_group(w[0]) && matches!(w[1], "$" | "%" | "#" | "➜"))) {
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
    let signed = || rest.iter().any(|w| signs(w));
    if user_at_host(first) {
        return !among_output || signed();
    }
    // `/ #`, `~/src (main) $`. A folder that can only be one is no command either.
    if first.starts_with('/') || first == "~" || first.starts_with("~/") {
        let folder = first == "~" || first.ends_with('/');
        return folder && !among_output || signed();
    }
    // `host:dir user$`.
    first.len() > 1 && first.contains(':') && !first.contains('=') && rest.iter().take(2).any(|w| ends_in_sign(w))
}

/// `user@host…` or `[user@host…`, but not `a=b@c`, `"$x@y"` or `/opt/python@3/bin/x`.
fn user_at_host(word: &str) -> bool {
    let name = word.strip_prefix('[').unwrap_or(word).split_once('@').map(|(name, _)| name);
    name.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '\\' | '+')))
}

/// Whether `word`, after a folder or `user@host`, is a prompt's sign or ends in one. A `>` alone
/// is a redirect.
fn signs(word: &str) -> bool {
    matches!(word, "$" | "%" | "#")
        || word.ends_with(['❯', '➜'])
        || ends_in_sign(word)
        // fish: `user@host ~/d>`.
        || word.len() > 1 && word.ends_with('>') && word.starts_with(['~', '/']) && !word.contains('<')
}

/// git's branch with the sign, as in `repo (main)$ `. (At a line's start, `(ls)> f` is a command.)
fn branch_and_sign(word: &str) -> bool {
    word.strip_suffix(['$', '%', '#', '>', '❯', '➜'])
        // (`[user@host repo (main)]$`.)
        .map(|w| w.strip_suffix(']').unwrap_or(w))
        .is_some_and(|w| named_group(w) && !w.trim_matches(['(', ')']).chars().all(|c| c.is_ascii_digit() || c == '.'))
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

    const PROMPTS: [&str; 57] = [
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
        "user@devbox:~/repo (main)$ ls",
        "user@devbox:~/repo (main) $ ls",
        "user@devbox ~/src ❯ ls",
        "user@devbox ~/src (main)> ls",
        "[user@devbox repo (main)]$ ls",
        "(base) user@devbox:~/repo (main)$ ls",
        "(base) ➜  ~ ls",
        "(venv) ➜  dir git:(main) ls",
        "(venv) ❯ ls",
        "(venv) λ ls",
        "(venv) ~/src (main) $ ls",
        "(venv) / # ls",
        "/ # ls",
        "/ $ ls",
        "/app # ls",
        "/app ➜ ls",
        "~ # ls",
        "~ ❯ ls",
        "~/src (main) $ ls",
        "~/src (main)> ls",
        "~/src main ❯ ls",
        "~/src git:(main) ➜ ls",
        "repo (main)$ ls",
        "(main)$ ls",
        "root@0a1b2c3d:/app# ls",
        "DOMAIN\\user@devbox:~$ ls",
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
            "user@devbox's password:",
            "  % Total    % Received % Xferd  Average Speed",
            "100  1256  100  1256    0     0   3451      0 --:--:-- --:--:-- --:--:--  3451",
            "/dev/disk1  50G  20G  30G  40% /",
            "/usr/bin/x",
            "~/src is a folder",
            "(1/3) ✔ done",
            "main (50%) 3 left",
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
            "(ls)> f",
            "~/bin/x --width=50% 50%",
            "/opt/python@3/bin/python x",
            "/usr/bin/x 2> err",
            "/usr/bin/x <in >out",
            "\"user@devbox\" x",
        ] {
            assert_eq!(run("sh", text).as_deref(), Some(text), "{text:?}");
        }
    }

    /// Without a sign they are no command in a script; between a session's commands, output.
    #[test]
    fn what_can_only_be_a_folder_or_a_login_is_no_command() {
        for line in ["user@devbox ls", "[user@devbox] ls", "~ ls", "/ ls", "/app/ ls"] {
            assert_eq!(run("sh", &format!("ls\n{line}")), None, "{line:?}");
            assert_eq!(run("console", &format!("$ ls\n{line}")).as_deref(), Some("ls"), "{line:?}");
        }
        // A program by its full path, with a comment that has a space, can't be told from one.
        assert_eq!(run("sh", "/usr/bin/x # note"), None);
        assert_eq!(run("sh", "/usr/bin/x #note").as_deref(), Some("/usr/bin/x"));
        // curl's table is output only among output.
        assert_eq!(run("sh", "% Total    % Received"), None);
        assert_eq!(run("console", "$ ls\n% total 5"), None);
    }
}
