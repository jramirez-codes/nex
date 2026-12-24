//! Blocks that a shell would take otherwise than they read: history expansion, blanks that
//! are no blanks, commands over a `\`, heredoc lines ending in one, and scripts left open.

use crate::project_notes::editor::model::shell::runnable;

fn run(lang: &str, text: &str) -> Option<String> {
    runnable(lang, &text.split('\n').map(String::from).collect::<Vec<_>>())
}

fn kept(text: &str) {
    assert_eq!(run("sh", text).as_deref(), Some(text), "{text:?}");
}

fn refused(lang: &str, text: &str) {
    assert_eq!(run(lang, text), None, "{text:?}");
}

#[test]
fn history_expansion_leaves_no_button() {
    for text in [
        "true && !echo",
        "ls && !rm",
        "make !test",
        "echo \"wow !make\"",
        "echo !!",
        "echo !$",
        "echo !-1",
        "echo !?x?",
        "echo !{echo}",
        "echo !\"x\"",
        "echo x!'y'",
        "echo \"!'\"",
        "echo ${x!echo}",
        "echo \"${x:-!rm}\"",
        "echo \"$(a !rm)\"",
        "echo `!rm`",
        "echo $!:x",
        "echo $!$x",
        "echo $$!x",
        "echo ${!1}",
        "ls [!1-9]",
        "ls [!-a]",
        "echo [!a b]",
        "[ !x ]",
        "echo $((!a))",
        "echo \"$(echo \"a\")\" !rm",
        "echo \"$(echo \"a\")\"\nls !rm",
        "echo a \\\n!rm",
        "echo \"a\n!rm\"",
        "^old^new",
        "true\n^ZZ^YY",
        "  ^ZZ^YY",
        "echo \"a\n^ZZ^YY\"",
        // zsh takes the closing `"` away.
        "echo \"done!\"",
        "echo \"!\"",
        "echo \"$!\"",
        "echo \"pid $!\"",
        "echo \"x!\"y",
        "echo x!\"\"",
        // zsh: event not found.
        "echo x!& ls",
        "echo x!&& ls",
        "echo x!| cat",
        "echo x!|| ls",
        "echo \"x!&\"",
        "echo \"x!|\"",
        "echo $!& ls",
        "echo $!| cat",
        "(echo x!)",
        "(echo $!)",
        "echo \"x!)\"",
        "echo x!<y",
        "echo x!>y",
        "echo x!}",
        "echo ${!x}",
        "echo \"${!x}\"",
        "echo ${!x[@]}",
        "echo ${!x*}",
        "ls [!a]",
        "ls [!a-z]",
        "ls [![:space:]]*",
        "echo [!]",
        "echo `echo x!`",
    ] {
        refused("sh", text);
        refused("console", &format!("$ {}", text.replace('\n', "\n> ")));
    }
}

#[test]
fn an_exclamation_mark_that_stands_for_itself_runs() {
    for text in [
        "! true",
        "if ! true; then :; fi",
        "[ a != b ]",
        "echo !(x)",
        "echo done!",
        "echo done!; ls",
        "echo done! now",
        "echo done!\tnow",
        "echo \"done! \"",
        "echo \"done!\nnext\"",
        "echo \"a!=b (x!;y)\"",
        "echo $!",
        "echo $!; ls",
        "echo \"$! \"",
        "echo $!}",
        "[ ! -f x ] && ls",
        "echo '!rm' $'!rm' 'done!' \"done\\!\"",
        "cat <<EOF\nsay \"hi!\" !& !| [!a] ${!x}\nEOF",
        "echo 'a\n!rm\n^a^b'",
        "echo \\!rm \"a\\!b\"",
        "cat <<EOF\n#!/bin/sh\nwow !x\n^a^b\nEOF",
        "cat > x <<'EOF'\n#!/usr/bin/env bash\nEOF",
    ] {
        kept(text);
    }
}

#[test]
fn blanks_that_are_none_leave_no_button() {
    refused("bash", "$\u{a0}ls\nwrote > out.txt");
    for c in [
        '\u{a0}',
        '\u{202f}',
        '\u{2000}',
        '\u{200a}',
        '\u{205f}',
        '\u{3000}',
        '\u{2800}',
        '\u{3164}',
        '\u{115f}',
        '\u{1160}',
        '\u{ffa0}',
        '\u{1680}',
        '\u{34f}',
        '\u{180b}',
        '\u{2065}',
        '\u{fff9}',
        '\u{1d173}',
    ] {
        refused("sh", &format!("echo 'a{c}b'"));
        refused("console", &format!("$ ls{c}-l"));
    }
}

#[test]
fn a_backslash_carries_where_the_command_stands() {
    kept("for f in a b; do \\\necho $f; \\\ndone");
    kept("if a; then \\\nb; \\\nfi");
    refused("console", "$ test -d x && \\\n> \n$ rm -rf y");
    refused("console", "$ test -d x && \\\n\n$ rm -rf y");
    refused("console", "$ a |\\\n> \n$ b");
    refused("sh", "test -d x && \\\n");
    // An `&&` cut in two is not put together again.
    refused("console", "$ a &\\\n> &\n$ b");
    // A heredoc's word after a `\` is not read.
    refused("sh", "cat << \\\nEOF\n# a\nEOF");
}

#[test]
fn a_heredoc_line_ending_in_a_backslash_takes_the_next_one() {
    // The first `EOF` is part of the body.
    kept("cat <<EOF\na\\\nEOF\n# b\nEOF");
    kept("cat <<-EOF\n\ta\\\n\tEOF\n# b\n\tEOF");
    kept("cat <<EOF\na\\\\\nEOF");
    kept("cat <<'EOF'\na\\\nEOF");
    kept("cat <<\\EOF\na\\\nEOF");
    refused("sh", "cat <<EOF\na\\\nEOF");
    // bash and zsh end it at a delimiter split in two, dash does not.
    refused("sh", "cat <<EOF\nEO\\\nF\n# b\nEOF");
    refused("sh", "cat <<EOF\n\\\nEOF\n# b\nEOF");
}

#[test]
fn a_script_it_cannot_follow_must_at_least_be_closed() {
    for text in [
        "echo \"$(echo \"a\"",
        "echo \"$(echo \"a\")",
        "echo `echo \"a\"",
        "echo ${x:-\"a\"",
        "echo \"$(echo \"a\")\" 'b",
        "echo \"$(echo \"a\")\" \\",
        "echo \"$(echo \"a\")\" $((1 +",
        "x=\"$(cat <<E\n\"a\"\nE\n)\"",
        "echo \"$(echo \"a\")\" &&",
        "echo \"$(echo \"a\")\" |",
        "x=\"$(cat \"f\")\"\nif true; then",
        "echo `echo \"a\"`\nfor f in a; do",
        "echo \"$(echo \"a\")\"; (",
    ] {
        refused("sh", text);
    }
    for text in [
        "cd \"$(dirname \"$0\")\"",
        "echo \"$(cat \"$f\" | wc -l)\"\nls",
        "v=\"${x:-\"a b\"}\"",
        "x=`echo \"a\"`",
        "echo \"$(echo ')')\" $'\\''",
        "for f in a; do echo \"$(basename \"$f\")\"; done",
        "(cd \"$(dirname \"$0\")\" && ls)",
    ] {
        kept(text);
    }
}
