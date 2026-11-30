//! Restoring a Claude Code pane picks up the same conversation: its command is rewritten to
//! `claude --resume <id>`, with the id from the session file of the process that ran there
//! (see [`super::session`]). Anything unexpected falls back to the id in the command line,
//! then to `claude --continue` (the folder's latest conversation).

use super::session::valid_id;

/// Flags carried over to the resumed command, each followed by a value.
const VALUE_FLAGS: &[&str] = &[
    "--model",
    "--fallback-model",
    "--permission-mode",
    "--settings",
    "--setting-sources",
    "--agent",
    "--system-prompt",
    "--system-prompt-file",
    "--append-system-prompt",
    "--append-system-prompt-file",
];
/// Flags carried over, each followed by any number of values (up to the next flag).
const LIST_FLAGS: &[&str] = &["--add-dir", "--mcp-config", "--allowedTools", "--allowed-tools", "--disallowedTools", "--disallowed-tools"];
/// Flags carried over that take no value.
const BOOL_FLAGS: &[&str] = &["--dangerously-skip-permissions", "--verbose", "--ide", "--chrome", "--strict-mcp-config"];
/// Flags naming a conversation, each followed by its id.
const ID_FLAGS: &[&str] = &["--resume", "-r", "--session-id"];
/// Flags left out without a value: the resumed conversation takes `--continue`'s place.
const DROPPED_FLAGS: &[&str] = &["-c", "--continue"];
/// Print mode: a one-off that answers its prompt and ends. Restoring a pane leaves it out;
/// an agent running one is never put to sleep (see [`resume_all`]).
const PRINT_FLAGS: &[&str] = &["-p", "--print"];

/// A command line's arguments after the program, taken apart.
struct Args {
    /// The settings that carry over.
    kept: Vec<String>,
    /// The conversation it names.
    named: Option<String>,
    /// It has a flag none of the lists above knows: resuming would drop it.
    unknown: bool,
    /// It runs in print mode.
    print: bool,
}

fn parse(args: &[String]) -> Args {
    let mut out = Args { kept: Vec::new(), named: None, unknown: false, print: false };
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        // After `--`, everything is the prompt.
        if arg == "--" {
            break;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        if ID_FLAGS.contains(&flag) {
            // Its value is optional (`-r` alone picks one): a flag after it is a flag.
            let value = inline.or_else(|| args.next_if(|a| !a.starts_with('-')).cloned());
            if let Some(v) = value.filter(|v| valid_id(v)) {
                out.named = Some(v);
            }
        } else if VALUE_FLAGS.contains(&flag) {
            if let Some(v) = inline.or_else(|| args.next().cloned()) {
                out.kept.push(flag.to_string());
                out.kept.push(v);
            }
        } else if LIST_FLAGS.contains(&flag) {
            out.kept.push(flag.to_string());
            // `--add-dir=a` is that one value; `--add-dir a b` takes all up to the next flag.
            match inline {
                Some(v) => out.kept.push(v),
                None => {
                    while let Some(v) = args.next_if(|a| !a.starts_with('-')) {
                        out.kept.push(v.clone());
                    }
                }
            }
        } else if BOOL_FLAGS.contains(&flag) {
            out.kept.push(flag.to_string());
        } else if PRINT_FLAGS.contains(&flag) {
            out.print = true;
        } else if flag.starts_with('-') && !DROPPED_FLAGS.contains(&flag) {
            out.unknown = true;
        }
        // Anything else is the prompt: dropped.
    }
    out
}

/// `argv` rewritten to resume conversation `id` (from the running process), else the id the
/// command line already named, else the folder's latest one. The prompt and `-p` are
/// dropped so restoring doesn't send the first message again; its settings carry over (a
/// flag this doesn't know is dropped too: see [`resume_all`]). `argv` must be Claude Code's.
pub fn resume_argv(argv: &[String], id: Option<&str>) -> Vec<String> {
    resumed(argv, id).0
}

/// [`resume_argv`], but only when every setting carries over and it's a conversation to go
/// back to: `None` if `argv` has a flag it doesn't know (it would be dropped: a
/// `--disallowedTools` it doesn't know of, say), runs in print mode (`-p`: a one-off, which
/// ending would cut short), or isn't Claude Code's.
pub fn resume_all(argv: &[String], id: Option<&str>) -> Option<Vec<String>> {
    crate::clis::CLAUDE.program_len(argv)?;
    let (out, cut) = resumed(argv, id);
    (!cut).then_some(out)
}

/// The resumed command line, and whether it loses more than the prompt (a flag it doesn't
/// know, or print mode).
fn resumed(argv: &[String], id: Option<&str>) -> (Vec<String>, bool) {
    let n = crate::clis::CLAUDE.program_len(argv).unwrap_or(1).min(argv.len());
    let mut out: Vec<String> = argv[..n].to_vec();
    let args = parse(&argv[n..]);
    match id.filter(|i| valid_id(i)).map(str::to_string).or(args.named) {
        Some(id) => out.extend(["--resume".to_string(), id]),
        None => out.push("--continue".to_string()),
    }
    out.extend(args.kept);
    (out, args.unknown || args.print)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    const ID: &str = "f216e068-1eb3-47fc-a19f-b8739e6274e7";

    #[test]
    fn recognizes_claude_code() {
        let is_claude = |argv: &[String]| crate::clis::CLAUDE.program_len(argv).is_some();
        assert!(is_claude(&v(&["claude"])));
        assert!(is_claude(&v(&["/home/u/.local/bin/claude", "--model", "opus"])));
        assert!(is_claude(&v(&["node", "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"])));
        assert!(is_claude(&v(&["/usr/bin/node", "/home/u/.npm/bin/claude"])));
        assert!(!is_claude(&v(&["node", "server.js"])));
        assert!(!is_claude(&v(&["claude-monitor"])));
        assert!(!is_claude(&[]));
    }

    #[test]
    fn rewrites_to_resume() {
        assert_eq!(resume_argv(&v(&["claude"]), Some(ID)), v(&["claude", "--resume", ID]));
        assert_eq!(resume_argv(&v(&["claude"]), None), v(&["claude", "--continue"]));
        // The prompt and print mode are dropped, settings carry over.
        assert_eq!(
            resume_argv(&v(&["claude", "--model", "opus", "-p", "fix the bug", "--dangerously-skip-permissions"]), Some(ID)),
            v(&["claude", "--resume", ID, "--model", "opus", "--dangerously-skip-permissions"])
        );
        assert_eq!(resume_argv(&v(&["claude", "--model=opus"]), Some(ID)), v(&["claude", "--resume", ID, "--model", "opus"]));
        // The running process's id wins over one in the command line; that one is the fallback.
        let old = "0e0b5e34-4ef7-4649-8c9d-009ff74902eb";
        assert_eq!(resume_argv(&v(&["claude", "--resume", old]), Some(ID)), v(&["claude", "--resume", ID]));
        assert_eq!(resume_argv(&v(&["claude", "-r", old]), None), v(&["claude", "--resume", old]));
        assert_eq!(resume_argv(&v(&["claude", "--continue"]), None), v(&["claude", "--continue"]));
        // A node shim keeps its interpreter.
        assert_eq!(resume_argv(&v(&["node", "/x/claude", "hi"]), Some(ID)), v(&["node", "/x/claude", "--resume", ID]));
        // Garbage ids are ignored.
        assert_eq!(resume_argv(&v(&["claude"]), Some("$(rm -rf ~)")), v(&["claude", "--continue"]));
    }

    #[test]
    fn every_setting_carries_over() {
        // As `nex-host spawn` starts one with the user's own settings: those, the task, then
        // what lets it report back.
        let spawned = v(&[
            "claude",
            "--append-system-prompt",
            "be brief",
            "--disallowedTools",
            "Bash(rm:*)",
            "WebFetch",
            "--strict-mcp-config",
            "<nex-message>do it</nex-message>",
            "--allowedTools",
            "Bash(nex-host:*)",
        ]);
        let want = v(&[
            "claude",
            "--resume",
            ID,
            "--append-system-prompt",
            "be brief",
            "--disallowedTools",
            "Bash(rm:*)",
            "WebFetch",
            "--strict-mcp-config",
            "--allowedTools",
            "Bash(nex-host:*)",
        ]);
        assert_eq!(resume_all(&spawned, Some(ID)), Some(want));
        assert_eq!(resume_all(&v(&["claude", "--disallowedTools=Bash"]), None), Some(v(&["claude", "--continue", "--disallowedTools", "Bash"])));
        // An inline value is the only one: the prompt after it stays the prompt.
        assert_eq!(resume_all(&v(&["claude", "--add-dir=../lib", "fix it"]), None), Some(v(&["claude", "--continue", "--add-dir", "../lib"])));
        assert_eq!(resume_all(&v(&["claude", "--continue", "hi"]), None), Some(v(&["claude", "--continue"])));
        // `-r`'s id is optional: the flag after it is still one.
        assert_eq!(
            resume_all(&v(&["claude", "-r", "--disallowedTools", "X"]), Some(ID)),
            Some(v(&["claude", "--resume", ID, "--disallowedTools", "X"]))
        );
        assert_eq!(resume_all(&v(&["claude", "-r", "--brand-new-flag"]), Some(ID)), None);
    }

    #[test]
    fn a_setting_it_would_drop_means_no_resume_at_all() {
        assert_eq!(resume_all(&v(&["claude", "--brand-new-flag", "x"]), Some(ID)), None);
        assert_eq!(resume_argv(&v(&["claude", "--brand-new-flag", "x"]), Some(ID)), v(&["claude", "--resume", ID]), "restoring a pane still does");
        assert_eq!(resume_all(&v(&["my-claude-wrapper", "--model", "opus"]), Some(ID)), None, "not Claude Code's command line");
        assert_eq!(resume_all(&v(&["claude", "--", "--not-a-flag"]), None), Some(v(&["claude", "--continue"])));
        // Print mode answers one prompt and ends: never cut short to sleep.
        assert_eq!(resume_all(&v(&["claude", "-p", "fix it"]), Some(ID)), None);
        assert_eq!(resume_all(&v(&["claude", "--print", "fix it"]), Some(ID)), None);
        assert_eq!(resume_argv(&v(&["claude", "-p", "fix it"]), Some(ID)), v(&["claude", "--resume", ID]), "restoring a pane drops it");
    }
}
