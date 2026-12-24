//! What runs and what gets no Run button.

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

fn refused(lang: &str, text: &str) {
    assert_eq!(run(lang, text), None, "{text:?}");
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
    refused("sh", "\n  \n# one\n   # two\n");
    refused("console", "$ # one\n$ ");
}

#[test]
fn a_script_keeps_every_line() {
    kept("sh", "cd /tmp\n\nls\npwd\n");
    becomes("sh", "# list\nls   # all\nls;# x\n  # y", "\nls\nls;\n");
}

#[test]
fn hashes_that_are_no_comment_stay() {
    becomes("sh", "echo a\\  # c", "echo a\\ ");
    for text in
        ["echo a#b", "echo \"# no\"", "echo '# no'", "echo \\# no", "echo ${#x}", "echo $#", "echo \\ #x", "echo $'it\\'s # no'", "echo a\\\n#b"]
    {
        kept("sh", text);
    }
}

#[test]
fn an_apostrophe_in_a_comment_opens_no_quote() {
    becomes("sh", "# don't\nls # won't\npwd # x", "\nls\npwd");
}

#[test]
fn heredocs_are_kept_exactly() {
    let body = "cat <<EOF\n# line\n\n  EOF\nEOF";
    becomes("sh", &format!("{body}\n# after\nls"), &format!("{body}\n\nls"));
    kept("sh", "cat <<-EOF\n\t# a\n\n\tEOF");
    kept("sh", "cat <<'EOF'\n# a\n$ b\nEOF");
    kept("sh", "cat <<A <<\\B\n# a\nA\n\n# b\nB");
    kept("sh", "cat <<EOF \\\n  -n\n# a\nEOF");
    becomes("sh", "cat <<< EOF\n# c\nls", "cat <<< EOF\n\nls");
    becomes("sh", "cat <<\n# c\nls", "cat <<\n\nls");
}

#[test]
fn a_quoted_string_over_lines_is_kept() {
    kept("sh", "echo \"a # b\n\n# c\" 'd\n#e'");
}

#[test]
fn a_script_left_open_has_no_button() {
    for text in ["echo 'a", "a \\", "cat <<EOF\na", "echo $((1 +", "a &&", "if a\nthen b"] {
        refused("sh", text);
    }
}

#[test]
fn nothing_after_a_backslash_is_dropped_or_joined() {
    kept("sh", "rm -rf build \\\n\nls /srv");
    // zsh would hand `# why` to the command, and removing it is not for this line.
    refused("sh", "a \\\n  # why\n  b");
    refused("sh", "rm -rf build \\\n# why");
    refused("sh", "a \\\n  b # why");
}

#[test]
fn an_indented_session_drops_its_continuation_prompt() {
    becomes("console", "  $ cat a.txt \\\n  > important.txt", "cat a.txt \\\nimportant.txt");
    becomes("console", "\t$ echo 'a\n\t>\n\t> b'", "echo 'a\n\nb'");
    // Indented otherwise, the `>` may as well be a redirect.
    refused("console", "  $ cat a.txt \\\n> important.txt");
    refused("console", "$ cat a.txt \\\n  > important.txt");
}

#[test]
fn a_session_follows_a_command_to_its_end() {
    becomes("console", "$ test -d keep ||\n> mkdir keep\n$ rm -rf old", "test -d keep ||\nmkdir keep\nrm -rf old");
    for command in [
        "a &&\n> b",
        "a |\n> b",
        "a |&\n> b",
        "(\n> a\n> )",
        "{\n> a\n> }",
        "function f {\n> a\n> }",
        "f()\n> { a; }",
        "for x in 1 2\n> do\n> echo $x\n> done",
        "while true; do\n> a\n> done",
        "if a; then\n> b\n> else\n> c\n> fi",
        "case $x in\n> a) b;;\n> esac",
    ] {
        let sent = command.replace("\n> ", "\n");
        becomes("console", &format!("$ {command}\nout\n$ ls"), &format!("{sent}\nls"));
    }
    // Unfinished where the next prompt or the end comes: none of it runs.
    refused("console", "$ a &&\n$ b");
    refused("console", "$ ls\n$ a ||");
    refused("console", "$ if a\n$ ls");
    // Without the `> `, what follows an operator may be output.
    refused("console", "$ a &&\nb");
    refused("console", "$ echo {\n{\n}");
    // Mixed prompts, and a `> ` after what looks whole.
    refused("console", "$ a \\\n> b \\\nc");
    refused("console", "$ ls\n> not sure");
}

#[test]
fn plain_braces_are_followed() {
    becomes("sh", "l=${line%% #*}\n# c\nls", "l=${line%% #*}\n\nls");
    becomes("sh", "echo \"${ROOT}\" # c", "echo \"${ROOT}\"");
    becomes("sh", "cd \"$(pwd)\" `date` # c", "cd \"$(pwd)\" `date`");
    refused("sh", "echo ${x:-\"a\"} # c");
}

#[test]
fn a_session_it_cannot_follow_has_no_button() {
    refused("console", "$ cat <<EOF > \"${x:-\"d\"}/f\"\n> a\n> EOF\n$ ls");
    refused("console", "$ echo \"$(echo \"a\")\"\n$ ls");
    becomes("console", "$ cat <<EOF > \"${DIR}/f\"\n> a\n> EOF\n$ ls", "cat <<EOF > \"${DIR}/f\"\na\nEOF\nls");
}

#[test]
fn a_session_may_open_with_comments() {
    becomes("bash", "# make it\n\n$ ls\nwrote > out.txt", "ls");
    becomes("bash", "\t$ ls\nout", "ls");
    // A `> ` line right under the command is its rest, or output: not to be guessed.
    refused("bash", "# make it\n$ ls\n> out.txt");
}

#[test]
fn a_prompt_further_down_a_script_is_not_guessed_at() {
    refused("bash", "ls\n$ pwd");
    refused("sh", "make\n  $ ./run\nout > log");
}

#[test]
fn comments_that_cannot_be_removed_leave_no_button() {
    refused("sh", "echo \"$(echo \"a\")\"\n# old way; rm -rf build");
    refused("sh", "echo \"$(echo \"a # b\")\"");
    refused("sh", "x=`echo \"a\"` # c");
    refused("sh", "(a)# c");
    kept("sh", "echo \"$(echo \"a\")\"\nls a#b");
    becomes("sh", "cd \"${ROOT}\"\n# old way; rm -rf build", "cd \"${ROOT}\"\n");
}

#[test]
fn a_shift_in_arithmetic_opens_no_heredoc() {
    for command in ["echo $((1<<2))", "echo $((1 << n))", "((x <<= 2))", "echo $(((2*(3))<<1))", "echo $(( $((1)) << 2 ))"] {
        let text = format!("$ {command}\n4\n$ ls");
        becomes("console", &text, &format!("{command}\nls"));
    }
    becomes("console", "$ echo $((1 +\n> 1<<n))\n2", "echo $((1 +\n1<<n))");
    becomes("sh", "echo $((1<<2))\n# c\nls", "echo $((1<<2))\n\nls");
    kept("sh", "(cat <<EOF\n# a\nEOF\n)");
    kept("sh", "((n<<=1)); cat <<EOF\n# a\nEOF");
    // Two subshells, not arithmetic.
    refused("console", "$ ((cat <<EOF) && x)\n> # a\n> EOF");
}

#[test]
fn hidden_characters_leave_no_button() {
    for c in ['\u{202e}', '\u{2066}', '\u{200b}', '\u{200d}', '\u{feff}'] {
        refused("sh", &format!("echo a{c}b"));
    }
}

#[test]
fn control_characters_are_removed() {
    becomes("sh", "ls\u{1b}[201~\r\n\tpwd", "ls[201~\n\tpwd");
}

/// Xorshift: enough to make blocks, and the same ones every run.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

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
fn a_script_loses_and_joins_no_line() {
    const FRAGMENTS: [&str; 29] = [
        "'", "\"", "#", " ", "<<EOF", "<<-", "EOF", "\\", "$ ", "> ", "$(", "${", "}", "`", "$'", "ls", "a", ";", "é", "\t", "\u{1b}", "\r", "<<<",
        "((", "))", "(", ")", "&&", "do",
    ];
    let mut ran = 0;
    for seed in 1..=20_000u64 {
        let mut rng = Rng::new(seed);
        let lang = rng.pick(&["sh", "bash", "zsh"]);
        let code: Vec<String> = (0..rng.below(7)).map(|_| (0..rng.below(6)).map(|_| rng.pick(&FRAGMENTS)).collect()).collect();
        let shown: Vec<String> = code.iter().map(|l| l.replace(['\u{1b}', '\r'], "")).collect();
        // Sessions are the next test's.
        if shown.iter().any(|l| l.trim_start().starts_with("$ ")) {
            continue;
        }
        let Some(result) = runnable(lang, &code) else {
            continue;
        };
        ran += 1;
        let at = format!("seed {seed}: {code:?} -> {result:?}");
        let sent: Vec<&str> = result.split('\n').collect();
        assert_eq!(sent.len(), shown.len(), "{at}");
        for (sent, line) in sent.iter().zip(&shown) {
            let removed = line.strip_prefix(sent);
            assert!(removed.is_some_and(|r| r.is_empty() || r.trim_start().starts_with('#')), "{at}");
        }
    }
    assert!(ran > 1500, "{ran}");
}

#[test]
fn a_session_is_run_whole_and_never_its_output() {
    // A command as shown after its prompts, and as sent.
    const COMMANDS: [(&[&str], &[&str]); 10] = [
        (&["ls"], &["ls"]),
        (&["ls # c"], &["ls"]),
        (&["a &&", "b"], &["a &&", "b"]),
        (&["a ||", "", "b"], &["a ||", "", "b"]),
        (&["cat <<EOF", "# x", "EOF"], &["cat <<EOF", "# x", "EOF"]),
        (&["for x in 1; do", "a", "done"], &["for x in 1; do", "a", "done"]),
        (&["echo 'q", "r'"], &["echo 'q", "r'"]),
        (&["(", "ls", ")"], &["(", "ls", ")"]),
        (&["echo $((1<<2))"], &["echo $((1<<2))"]),
        (&["if a", "then b", "fi"], &["if a", "then b", "fi"]),
    ];
    for seed in 1..=2000u64 {
        let mut rng = Rng::new(seed);
        let (mut code, mut sent) = (Vec::new(), Vec::new());
        for _ in 0..=rng.below(5) {
            let indent = rng.pick(&["", "  ", "\t"]);
            let (shown, commands) = rng.pick(&COMMANDS);
            for (k, line) in shown.iter().enumerate() {
                let sign = if k == 0 { "$" } else { ">" };
                code.push(format!("{indent}{sign} {line}"));
            }
            sent.extend_from_slice(commands);
            for _ in 0..rng.below(3) {
                code.push(rng.pick(&["OUT", "  OUT <<EOF", "OUT 'x \\", "# OUT", ""]).into());
            }
        }
        let at = format!("seed {seed}: {code:?}");
        assert_eq!(runnable("console", &code), Some(sent.join("\n")), "{at}");
        // Cut short, it runs the whole commands left or nothing.
        code.truncate(rng.below(code.len()));
        if let Some(result) = runnable("console", &code) {
            assert!(sent.join("\n").starts_with(&result), "{at}: {result:?}");
            assert!(!result.ends_with(['&', '|', '(']), "{at}: {result:?}");
            assert!(!result.ends_with("do"), "{at}: {result:?}");
        }
    }
}
