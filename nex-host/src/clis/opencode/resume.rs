//! OpenCode's command line, rewritten to pick a conversation up again: what starts or names
//! one (`--prompt`, `--session`, `--continue`, `run` with its message) is taken out, and the
//! rest is kept, so a prompt is never sent twice.
//!
//! A relative folder is taken out too: OpenCode moves into it, so it is what nex saves as the
//! folder to start in.

/// Subcommands that aren't a conversation (version 1's and 2's): run again as they were.
#[rustfmt::skip]
const OTHER_COMMANDS: &[&str] = &[
    "acp", "agent", "api", "attach", "auth", "completion", "console", "db", "debug", "export",
    "generate", "github", "import", "login", "machine", "mcp", "models", "pair", "plug", "plugin",
    "pr", "providers", "reload", "serve", "service", "session", "stats", "uninstall", "update",
    "upgrade", "web",
];

/// Options followed by a value, beside `--prompt` and `--session` (version 1's and 2's, of the
/// interface and `mini`). The letters are the ones that can stand together (`-cm a/b`).
const WITH_VALUE: &[&str] =
    &["--agent", "--completions", "--cors", "--hostname", "--log-level", "--mdns-domain", "--model", "--port", "--replay-limit", "--server"];
const LETTERS_WITH_VALUE: &str = "m";

/// The ones only `run` has. (Its `-w` takes one only after a `=`.)
const RUN_WITH_VALUE: &[&str] = &["--attach", "--command", "--dir", "--file", "--format", "--password", "--title", "--username", "--variant"];
const RUN_LETTERS_WITH_VALUE: &str = "fpu";

/// Of the options after `run`, the ones the interface takes as well: which server the
/// conversation is on, and logging.
const KEPT_FROM_RUN: &[&str] = &["--log-level", "--print-logs", "--server", "--standalone"];

/// Any other option is a yes or no, and takes one of these as its value when it is the next
/// word (`--auto false`).
const YES: &[&str] = &["1", "on", "true", "y", "yes"];
const NO: &[&str] = &["0", "n", "no", "off", "false"];

/// What a command line says, taken apart.
#[derive(Default)]
struct Line {
    /// Its options, the `mini` subcommand and an absolute folder, in order.
    keep: Vec<String>,
    /// The conversation it names.
    named: Option<String>,
    /// It continues the folder's latest.
    latest: bool,
    fork: bool,
    /// It is `run "MESSAGE"`: one message and its answer.
    run: bool,
}

/// Take `args` (without the program) apart; `None` for one of [`OTHER_COMMANDS`].
fn parse(args: &[String]) -> Option<Line> {
    let mut line = Line::default();
    let mut words = 0;
    let mut only_words = false;
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        if only_words || !arg.starts_with('-') || arg == "-" {
            words += 1;
            match arg.as_str() {
                a if words == 1 && !only_words && OTHER_COMMANDS.contains(&a) => return None,
                "run" if words == 1 && !only_words => line.run = true,
                "mini" if words == 1 && !only_words => line.keep.push(arg.clone()),
                a if !line.run && a.starts_with('/') => line.keep.push(arg.clone()),
                _ => {}
            }
        } else if arg == "--" {
            only_words = true;
        } else if arg.starts_with("--") {
            let (flag, inline) = arg.split_once('=').map_or((arg.as_str(), None), |(f, v)| (f, Some(v.to_string())));
            match flag {
                "--prompt" => drop(inline.or_else(|| args.next().cloned())),
                "--session" => line.named = inline.or_else(|| args.next().cloned()),
                "--continue" => line.latest = yes(inline.or_else(|| yes_or_no(&mut args))),
                "--fork" => line.fork = yes(inline.or_else(|| yes_or_no(&mut args))),
                _ => {
                    let valued = WITH_VALUE.contains(&flag) || line.run && RUN_WITH_VALUE.contains(&flag);
                    let value = match inline {
                        Some(_) => None,
                        None if valued => args.next().cloned(),
                        None => yes_or_no(&mut args),
                    };
                    // `run` has options of its own, which the interface doesn't take.
                    if !line.run || KEPT_FROM_RUN.contains(&flag) {
                        line.keep.push(arg.clone());
                        line.keep.extend(value);
                    }
                }
            }
        } else {
            letters(&arg[1..], &mut args, &mut line);
        }
    }
    line.named = line.named.filter(|n| !n.is_empty());
    Some(line)
}

type Words<'a> = std::iter::Peekable<std::slice::Iter<'a, String>>;

/// The next word, if it is a yes or a no.
fn yes_or_no(args: &mut Words) -> Option<String> {
    args.next_if(|a| YES.contains(&a.as_str()) || NO.contains(&a.as_str())).cloned()
}

/// Whether an option given with `value` (or none) is on.
fn yes(value: Option<String>) -> bool {
    value.is_none_or(|v| !NO.contains(&v.as_str()))
}

/// Take in short options written together: `-c`, `-cs ID`, `-sID`, `-s=ID`.
fn letters(all: &str, args: &mut Words, line: &mut Line) {
    let mut keep = String::from("-");
    for (i, c) in all.char_indices() {
        let rest = &all[i + c.len_utf8()..];
        let after_equals = rest.strip_prefix('=');
        let rest = after_equals.unwrap_or(rest);
        let mut value = || if rest.is_empty() { args.next().cloned() } else { Some(rest.to_string()) };
        if c == 's' {
            line.named = value();
            break;
        } else if c == 'c' {
            let given = after_equals.map(str::to_string);
            line.latest = yes(given.or_else(|| rest.is_empty().then(|| yes_or_no(args)).flatten()));
            if after_equals.is_some() {
                break;
            }
        } else if line.run && c == 'w' && after_equals.is_some() {
            break;
        } else if LETTERS_WITH_VALUE.contains(c) || line.run && RUN_LETTERS_WITH_VALUE.contains(c) {
            let value = value();
            if !line.run {
                line.keep.push(format!("{keep}{c}"));
                line.keep.extend(value);
            }
            return;
        } else {
            keep.push(c);
        }
    }
    if keep.len() > 1 && !line.run {
        line.keep.push(keep);
    }
}

/// `argv` (its first `n` words the program) picking up conversation `id`, else the one it
/// names itself, else its folder's latest. A `--fork` of the one it names is a new
/// conversation, whose id isn't known: the folder's latest is the best guess at it.
pub(super) fn resume(argv: &[String], n: usize, id: Option<&str>) -> Option<Vec<String>> {
    let (program, args) = argv.split_at(n);
    let line = parse(args)?;
    let mut out = program_again(program);
    out.extend(line.keep);
    match id.map(str::to_string).or(line.named.filter(|_| !line.fork)) {
        Some(id) => out.extend(["--session".to_string(), id]),
        None => out.push("--continue".to_string()),
    }
    Some(out)
}

/// `argv` (its first `n` words the program) to run again as it was before its first turn,
/// but for what it would send by itself.
pub(super) fn relaunch(argv: &[String], n: usize) -> Vec<String> {
    let (program, args) = argv.split_at(n);
    let mut out = program_again(program);
    let Some(line) = parse(args) else {
        out.extend_from_slice(args);
        return out;
    };
    let names_one = line.named.is_some() || line.latest;
    out.extend(line.keep);
    match line.named {
        Some(id) => out.extend(["--session".to_string(), id]),
        None if line.latest => out.push("--continue".to_string()),
        None => {}
    }
    if line.fork && names_one && !line.run {
        out.push("--fork".to_string());
    }
    out
}

/// The conversation `argv` (its first `n` words the program) starts on, as far as it says.
pub(super) fn session_named(argv: &[String], n: usize) -> Option<String> {
    let line = parse(&argv[n..])?;
    line.named.filter(|_| !line.fork)
}

/// The program to run again. The snap's runs as `/snap/<name>/<revision>/bin/opencode`: a path
/// that goes with a later update, and that skips the snap's own wrapper. `/snap/bin/<name>` is
/// what was typed.
fn program_again(program: &[String]) -> Vec<String> {
    let mut out = program.to_vec();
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
            ("opencode -c", Some("ses_1"), "opencode --session ses_1"),
            ("opencode --session=ses_0", Some("ses_1"), "opencode --session ses_1"),
            ("opencode /w --standalone -m a/b", Some("ses_1"), "opencode /w --standalone -m a/b --session ses_1"),
            ("opencode mini --prompt hello", Some("ses_1"), "opencode mini --session ses_1"),
            ("/snap/opencode/331/bin/opencode", Some("ses_1"), "/snap/bin/opencode --session ses_1"),
            // `run`, after options too, with the conversation it names.
            ("opencode run hello", None, "opencode --continue"),
            ("opencode --print-logs run fix it", None, "opencode --print-logs --continue"),
            ("opencode --log-level info run --format json fix", None, "opencode --log-level info --continue"),
            ("opencode run -s ses_A x", None, "opencode --session ses_A"),
            ("opencode run --agent plan /x", None, "opencode --continue"),
            ("opencode run -w=fixes DOIT", None, "opencode --continue"),
            ("opencode run -w fixes -s ses_A", None, "opencode --session ses_A"),
            ("opencode run -fsrc/x DOIT", None, "opencode --continue"),
            ("opencode run --title -s DOIT", None, "opencode --continue"),
            ("opencode run --file -s --format json -m a/b x", None, "opencode --continue"),
            // Which server it is on stays, and what `run` may do by itself doesn't.
            ("opencode run --server http://h -s ses_A --auto x", None, "opencode --server http://h --session ses_A"),
            ("opencode run --standalone x", None, "opencode --standalone --continue"),
            // A yes or no is the value of the option before it.
            ("opencode --auto false", None, "opencode --auto false --continue"),
            ("opencode --yolo off sub", Some("ses_1"), "opencode --yolo off --session ses_1"),
            ("opencode --auto=false", None, "opencode --auto=false --continue"),
            // A value isn't a subcommand.
            ("opencode --server run --auto", None, "opencode --server run --auto --continue"),
            // It has moved into a relative folder.
            ("opencode sub", Some("ses_1"), "opencode --session ses_1"),
            ("opencode . --auto", None, "opencode --auto --continue"),
            // Letters together, and `--`.
            ("opencode -cs ses_0", Some("ses_1"), "opencode --session ses_1"),
            ("opencode -sses_0", None, "opencode --session ses_0"),
            ("opencode -cm a/b", None, "opencode -m a/b --continue"),
            ("opencode --auto -- /w", Some("ses_1"), "opencode --auto /w --session ses_1"),
            ("opencode -- run", Some("ses_1"), "opencode --session ses_1"),
            // The fork is another conversation than the one named.
            ("opencode -s ses_0 --fork", None, "opencode --continue"),
            ("opencode -s ses_0 --fork", Some("ses_1"), "opencode --session ses_1"),
        ] {
            assert_eq!(resume(&v(was), 1, id), Some(v(want)), "{was}");
        }
        let two = [v("opencode --prompt"), vec!["two words\nand lines".into()]].concat();
        assert_eq!(resume(&two, 1, None), Some(v("opencode --continue")));
        assert_eq!(resume(&v("node /x/opencode --auto"), 2, None), Some(v("node /x/opencode --auto --continue")));
    }

    #[test]
    fn other_subcommands_are_not_conversations() {
        for other in [
            "opencode serve --port 1",
            "opencode auth login",
            "opencode login",
            "opencode console",
            "opencode generate",
            "opencode --log-level error serve",
            "opencode --print-logs true serve",
        ] {
            assert_eq!(resume(&v(other), 1, Some("ses_1")), None);
            assert_eq!(relaunch(&v(other), 1), v(other));
        }
    }

    #[test]
    fn before_its_first_turn_it_is_started_as_it_was() {
        for (was, want) in [
            ("/snap/opencode/331/bin/opencode --auto", "/snap/bin/opencode --auto"),
            ("/snap/opencode_two/x1/bin/opencode", "/snap/bin/opencode_two"),
            ("/snap/other/3/usr/bin/x", "/snap/other/3/usr/bin/x"),
            ("/usr/bin/opencode", "/usr/bin/opencode"),
            ("opencode /w --prompt hello --auto", "opencode /w --auto"),
            ("opencode --prompt=hello", "opencode"),
            ("opencode --auto run fix it", "opencode --auto"),
            ("opencode sub -c", "opencode --continue"),
            ("opencode --continue false --auto no", "opencode --auto no"),
            ("opencode --continue=false", "opencode"),
            ("opencode -c false", "opencode"),
            ("opencode -c true", "opencode --continue"),
            ("opencode -s ses_0 --fork false", "opencode --session ses_0"),
            ("opencode mini -s ses_0 --fork", "opencode mini --session ses_0 --fork"),
        ] {
            assert_eq!(relaunch(&v(was), 1), v(want), "{was}");
        }
    }

    #[test]
    fn the_conversation_it_starts_on() {
        assert_eq!(session_named(&v("opencode --auto -s ses_0"), 1).as_deref(), Some("ses_0"));
        assert_eq!(session_named(&v("opencode -s ses_0 --fork"), 1), None, "that one is new");
        assert_eq!(session_named(&v("opencode -c"), 1), None);
        assert_eq!(session_named(&v("opencode serve"), 1), None);
    }
}
