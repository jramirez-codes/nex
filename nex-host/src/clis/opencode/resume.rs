//! OpenCode's command line, rewritten to pick a conversation up again: what starts or names
//! one (`--prompt`, `--session`, `--continue`) is taken out, and everything else is kept, so
//! a prompt is never sent twice.

/// Subcommands that aren't a conversation (version 1's and 2's): run again as they were.
#[rustfmt::skip]
const OTHER_COMMANDS: &[&str] = &[
    "acp", "agent", "api", "attach", "auth", "completion", "db", "debug", "export", "github",
    "import", "machine", "mcp", "models", "pair", "plug", "plugin", "pr", "providers", "reload",
    "serve", "service", "session", "stats", "uninstall", "update", "upgrade", "web",
];

/// `argv` (its first `n` words the program) picking up conversation `id`, else the one it
/// names itself, else its folder's latest.
pub(super) fn resume(argv: &[String], n: usize, id: Option<&str>) -> Option<Vec<String>> {
    let (program, args) = argv.split_at(n);
    let command = args.first().map_or("", String::as_str);
    if OTHER_COMMANDS.contains(&command) {
        return None;
    }
    let mut out = relaunch(program);
    let mut named = None;
    // `run "PROMPT"` is one prompt and its answer, with flags of its own: its conversation is
    // picked up in the interface instead.
    let mut args = if command == "run" { [].iter() } else { args.iter() };
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with('-') => (f, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        match flag {
            "--prompt" => {
                let _ = inline.or_else(|| args.next().cloned());
            }
            "--session" | "-s" => named = inline.or_else(|| args.next().cloned()),
            "--continue" | "-c" | "--fork" => {}
            _ => out.push(arg.clone()),
        }
    }
    match id.map(str::to_string).or(named).filter(|i| !i.is_empty()) {
        Some(id) => out.extend(["--session".to_string(), id]),
        None => out.push("--continue".to_string()),
    }
    Some(out)
}

/// `argv` to run again as it was, but for `--prompt`, which it sends by itself: never twice.
/// The snap's program runs as `/snap/<name>/<revision>/bin/opencode`: a path that goes with a
/// later update, and that skips the snap's own wrapper. `/snap/bin/<name>` is what was typed.
pub(super) fn relaunch(argv: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut args = argv.iter();
    while let Some(arg) = args.next() {
        if arg == "--prompt" {
            args.next();
        } else if !arg.starts_with("--prompt=") {
            out.push(arg.clone());
        }
    }
    if let Some(program) = out.first_mut()
        && let ["", "snap", name, _, "bin", "opencode"] = program.split('/').collect::<Vec<_>>()[..]
    {
        *program = format!("/snap/bin/{name}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn a_conversation_is_picked_up_and_no_prompt_sent_twice() {
        for (was, id, want) in [
            ("opencode", None, "opencode --continue"),
            ("opencode", Some("ses_1"), "opencode --session ses_1"),
            ("opencode --prompt hello", Some("ses_1"), "opencode --session ses_1"),
            ("opencode --prompt=hello --auto", None, "opencode --auto --continue"),
            ("opencode -s ses_0 --fork", None, "opencode --session ses_0"),
            ("opencode -c", Some("ses_1"), "opencode --session ses_1"),
            ("opencode --session=ses_0", Some("ses_1"), "opencode --session ses_1"),
            ("opencode /w --standalone -m a/b", Some("ses_1"), "opencode /w --standalone -m a/b --session ses_1"),
            ("opencode mini --prompt hello", Some("ses_1"), "opencode mini --session ses_1"),
            ("opencode run hello", None, "opencode --continue"),
            ("/snap/opencode/331/bin/opencode", Some("ses_1"), "/snap/bin/opencode --session ses_1"),
        ] {
            assert_eq!(resume(&v(was), 1, id), Some(v(want)), "{was}");
        }
        let two = [v("opencode --prompt"), vec!["two words\nand lines".into()]].concat();
        assert_eq!(resume(&two, 1, None), Some(v("opencode --continue")));
        assert_eq!(resume(&v("node /x/opencode --auto"), 2, None), Some(v("node /x/opencode --auto --continue")));
    }

    #[test]
    fn other_subcommands_are_not_conversations() {
        assert_eq!(resume(&v("opencode serve --port 1"), 1, Some("ses_1")), None);
        assert_eq!(resume(&v("opencode auth login"), 1, None), None);
    }

    #[test]
    fn the_snap_is_started_by_its_own_name() {
        assert_eq!(relaunch(&v("/snap/opencode/331/bin/opencode --auto")), v("/snap/bin/opencode --auto"));
        assert_eq!(relaunch(&v("/snap/opencode_two/x1/bin/opencode")), v("/snap/bin/opencode_two"));
        assert_eq!(relaunch(&v("opencode /w --prompt hello --auto")), v("opencode /w --auto"));
        assert_eq!(relaunch(&v("opencode --prompt=hello")), v("opencode"));
        for same in ["/snap/bin/opencode", "opencode", "/usr/bin/opencode", "/snap/other/3/usr/bin/x"] {
            assert_eq!(relaunch(&v(same)), v(same));
        }
    }
}
