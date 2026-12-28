//! `nex-host`'s command line: each subcommand with what it was given ([`Command`]), the
//! options of `run` and `launch` ([`Launch`]), and what `nex-host help` prints ([`HELP`]).
//! `main.rs` runs what's parsed here; the agents' commands parse their own options.

use std::io;

use super::{Args, bad};

pub const HELP: &str = "nex-host keeps coding agents running after the nex pane they were started in closes.

  nex-host run [--name N] [--cwd DIR] -- CMD ...   start an agent and show it here
  nex-host launch [--kind K] [--name N] [--cwd DIR] [--cols C --rows R] -- CMD ...
                                                   start one in the background; prints its id
  nex-host attach ID                               show it here (closing the terminal leaves it running)
  nex-host subagent ID SUB                         follow sub-agent SUB of agent ID (Claude Code's Task tool,
                                                   a thread Codex spawned): its transcript, live, read-only
  nex-host list [--json]                           what's running
  nex-host watch                                   the list as JSON lines, whenever it changes
  nex-host kill ID                                 end one
  nex-host forget ID                               drop an exited one from the list
  nex-host shim install|remove|status              make `claude`, `codex`, `pi` and `opencode` typed
                                                   in nex's ssh panes start through nex-host
  nex-host connect                                 pass one connection to the daemon through
                                                   stdin and stdout (nex's own ssh client uses it)

Agents working together (nex-host skill prints the manual for agents):
  nex-host spawn NAME [--kind claude|codex|pi|opencode] [--role R] [--cwd DIR] [--worktree] TASK [-- CMD ...]
                                                   start an agent on a task; it reports back with done
  nex-host send TO TEXT [--ask | --task] [--reply-to ID] [--files a,b] [--pr N|URL] [--force]
                                                   message an agent (typed into its input)
  nex-host done TEXT [--verdict approved|changes|failed] [--files a,b] [--pr N|URL] [--to TO]
                                                   report on your task to whoever gave it
  nex-host recv [--from WHO] [--reply-to ID] [--kind K] [--timeout 10m] [--json]
                                                   wait for a message to you (for scripts)
  nex-host read WHO [--lines N]                    an agent's screen as text
  nex-host pipe NAME TASK [--bg] | pipe ls         run a pipeline (.nex/pipelines/NAME.toml)
  nex-host worktree ls | prune [--all] [--dry-run] the worktrees --worktree made; prune removes
                                                   the unused, clean ones whose branch is merged
  nex-host note ls | new TITLE | show NAME | edit NAME [--file F | -] [--append]
                                                   the folder's project notes (.nex/notes), shown in nex
  nex-host skill [install|remove]                  the manual, or install it for Claude Code, Codex,
                                                   Pi and OpenCode
  nex-host savings [--json]                        symdex's token-savings dashboard (`symdex savings`)
  TO / WHO: an id, a name, @parent, @children, @task or user. TEXT `-`: read from stdin.

Everything lives in ~/.nex (or $NEX_HOME); remove that folder to remove nex-host.";

pub const USAGE: &str = "usage: nex-host run|launch|attach|subagent|list|spawn|send|done|recv|read|pipe|note|worktree|skill|savings|watch|kill|forget|shim|connect|--version (see nex-host help)";

/// A subcommand, with what it was given.
#[derive(Debug, PartialEq)]
pub enum Command<'a> {
    /// No subcommand at all.
    Usage,
    Version,
    Help,
    Daemon,
    /// `run` (shown here) or `launch` (in the background).
    Launch {
        opts: Launch,
        here: bool,
    },
    Attach(&'a str),
    /// `subagent ID SUB`: follow sub-agent SUB of agent ID.
    Subagent(&'a str, &'a str),
    List {
        json: bool,
    },
    Spawn(&'a [String]),
    Send(&'a [String]),
    Done(&'a [String]),
    Recv(&'a [String]),
    Read(&'a [String]),
    Pipe(&'a [String]),
    PipeRun(&'a [String]),
    Worktree(&'a [String]),
    Note(&'a [String]),
    Skill(&'a [String]),
    /// `savings ARGS…`: `symdex savings ARGS…`.
    Savings(&'a [String]),
    Watch,
    Connect,
    Shim(Shim),
    Kill(&'a str),
    Forget(&'a str),
    Unknown(&'a str),
}

/// What `shim` does.
#[derive(Debug, PartialEq)]
pub enum Shim {
    Install,
    Remove,
    Status,
}

impl<'a> Command<'a> {
    pub fn parse(args: &'a [String]) -> io::Result<Command<'a>> {
        let Some((cmd, rest)) = args.split_first() else { return Ok(Command::Usage) };
        Ok(match cmd.as_str() {
            "--version" | "-V" | "version" => Command::Version,
            "help" | "--help" | "-h" => Command::Help,
            "daemon" => Command::Daemon,
            c @ ("launch" | "run") => Command::Launch { opts: Launch::parse(rest)?, here: c == "run" },
            "attach" => Command::Attach(one_id(rest)?),
            "subagent" => match rest {
                [id, sub] => Command::Subagent(id, sub),
                _ => return Err(bad("usage: nex-host subagent ID SUB")),
            },
            "list" | "ls" => Command::List { json: rest.iter().any(|a| a == "--json") },
            "spawn" => Command::Spawn(rest),
            "send" => Command::Send(rest),
            "done" => Command::Done(rest),
            "recv" => Command::Recv(rest),
            "read" => Command::Read(rest),
            "pipe" => Command::Pipe(rest),
            "pipe-run" => Command::PipeRun(rest),
            "worktree" | "worktrees" => Command::Worktree(rest),
            "note" | "notes" => Command::Note(rest),
            "skill" => Command::Skill(rest),
            "savings" => Command::Savings(rest),
            "watch" => Command::Watch,
            "connect" => Command::Connect,
            "shim" => Command::Shim(match rest.first().map(String::as_str) {
                Some("install") => Shim::Install,
                Some("remove") => Shim::Remove,
                Some("status") | None => Shim::Status,
                Some(other) => return Err(bad(format!("shim {other}? (install, remove or status)"))),
            }),
            "kill" => Command::Kill(one_id(rest)?),
            "forget" => Command::Forget(one_id(rest)?),
            other => Command::Unknown(other),
        })
    }
}

fn one_id(rest: &[String]) -> io::Result<&str> {
    match rest {
        [id] => Ok(id),
        _ => Err(bad("expected one session id")),
    }
}

/// `launch` / `run`'s options, then the command (after `--`, or from the first word that
/// isn't an option).
#[derive(Debug, Default, PartialEq)]
pub struct Launch {
    pub kind: Option<String>,
    pub name: Option<String>,
    pub cwd: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub argv: Vec<String>,
}

impl Launch {
    pub fn parse(args: &[String]) -> io::Result<Launch> {
        let number = |a: &Args, name: &str| a.value(name).map(|n| n.parse().map_err(|_| bad(format!("{name} takes a number")))).transpose();
        let a = Args::parse_up_to_command(args, &["--kind", "--name", "--cwd", "--cols", "--rows"], &[])?;
        let o = Launch {
            kind: a.value("--kind").map(str::to_string),
            name: a.value("--name").map(str::to_string),
            cwd: a.value("--cwd").map(str::to_string),
            cols: number(&a, "--cols")?,
            rows: number(&a, "--rows")?,
            argv: a.rest,
        };
        if o.argv.is_empty() {
            return Err(bad("nothing to run (e.g. nex-host run -- claude)"));
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn launch_options_then_the_command() {
        let o = Launch::parse(&v(&["--name", "fix", "--cwd", "~/x", "--", "claude", "--model", "opus"])).unwrap();
        assert_eq!(o.name.as_deref(), Some("fix"));
        assert_eq!(o.cwd.as_deref(), Some("~/x"));
        assert_eq!(o.argv, v(&["claude", "--model", "opus"]));
        let o = Launch::parse(&v(&["codex", "--full-auto"])).unwrap();
        assert_eq!(o.argv, v(&["codex", "--full-auto"]), "options after the command are its own");
        assert!(Launch::parse(&v(&["--name", "x"])).is_err());
        assert!(Launch::parse(&v(&["--bogus", "claude"])).is_err());
    }

    #[test]
    fn launch_sizes_and_errors() {
        let o = Launch::parse(&v(&["--kind", "codex", "--cols", "120", "--rows", "40", "codex", "--", "x"])).unwrap();
        assert_eq!((o.kind.as_deref(), o.cols, o.rows), (Some("codex"), Some(120), Some(40)));
        assert_eq!(o.argv, v(&["codex", "--", "x"]), "a `--` after the command is the command's");
        assert_eq!(Launch::parse(&v(&["--name", "a", "--name", "b", "x"])).unwrap().name.as_deref(), Some("b"), "the last one wins");
        let err = |s: &[&str]| Launch::parse(&v(s)).unwrap_err().to_string();
        assert_eq!(err(&["--name", "x"]), "nothing to run (e.g. nex-host run -- claude)");
        assert_eq!(err(&[]), "nothing to run (e.g. nex-host run -- claude)");
        assert_eq!(err(&["--bogus", "claude"]), "unknown option --bogus");
        assert_eq!(err(&["--cwd"]), "--cwd needs a value");
        assert_eq!(err(&["--cols", "wide", "claude"]), "--cols takes a number");
        assert_eq!(err(&["--rows", "-1", "claude"]), "--rows takes a number");
    }

    #[test]
    fn subcommands_parse_to_commands() {
        let args = v(&["kill", "a1"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Kill("a1"));
        assert!(Command::parse(&v(&["kill"])).is_err(), "one id");
        assert_eq!(Command::parse(&[]).unwrap(), Command::Usage);
        let args = v(&["ls", "--json"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::List { json: true });
        let args = v(&["run", "claude"]);
        assert!(matches!(Command::parse(&args).unwrap(), Command::Launch { here: true, .. }));
        let args = v(&["shim"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Shim(Shim::Status));
        assert!(Command::parse(&v(&["shim", "bogus"])).is_err());
        let args = v(&["send", "lead", "hi"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Send(&args[1..]));
        let args = v(&["notes", "ls"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Note(&args[1..]));
        let args = v(&["subagent", "a1", "s1"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Subagent("a1", "s1"));
        assert!(Command::parse(&v(&["subagent", "a1"])).is_err(), "an agent and a sub-agent");
        let args = v(&["bogus"]);
        assert_eq!(Command::parse(&args).unwrap(), Command::Unknown("bogus"));
    }
}
