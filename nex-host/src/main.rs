//! The `nex-host` program. nex runs it over ssh; it works by hand too. Its subcommands and
//! their options are listed in `unix::HELP` (what `nex-host help` prints); `commands/` holds
//! the agents' commands.

#![warn(clippy::undocumented_unsafe_blocks)]

#[cfg(unix)]
mod attach;
#[cfg(unix)]
mod client;
#[cfg(unix)]
mod commands;
#[cfg(unix)]
mod context;
#[cfg(unix)]
mod daemon;
#[cfg(unix)]
mod pipeline;
#[cfg(unix)]
mod shim;
#[cfg(unix)]
mod skill;
// The library's helpers, as `crate::util` for the modules above.
#[cfg(unix)]
use nex_host::util;

#[cfg(not(unix))]
fn main() {
    eprintln!("nex-host runs on Linux and macOS");
    std::process::exit(1);
}

#[cfg(unix)]
fn main() {
    unix::main()
}

/// Everything here is the Linux/macOS program.
#[cfg(unix)]
mod unix {
    use std::io;

    use nex_host::proto::{self, Request};

    use crate::{attach, client, commands, context, daemon, shim, skill};

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match run(&args) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("nex-host: {e}");
                std::process::exit(1);
            }
        }
    }

    pub(crate) const HELP: &str = "nex-host keeps coding agents running after the nex pane they were started in closes.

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
  nex-host shim install|remove|status              make `claude` and `codex` typed in nex's ssh
                                                   panes start through nex-host
  nex-host connect                                 pass one connection to the daemon through
                                                   stdin and stdout (nex's own ssh client uses it)

Agents working together (nex-host skill prints the manual for agents):
  nex-host spawn NAME [--kind claude|codex|pi] [--role R] [--cwd DIR] [--worktree] TASK [-- CMD ...]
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
  nex-host skill [install|remove]                  the manual, or install it for Claude Code, Codex and Pi
  nex-host savings [--json]                        symdex's token-savings dashboard (`symdex savings`)
  TO / WHO: an id, a name, @parent, @children, @task or user. TEXT `-`: read from stdin.

Everything lives in ~/.nex (or $NEX_HOME); remove that folder to remove nex-host.";

    const USAGE: &str = "usage: nex-host run|launch|attach|subagent|list|spawn|send|done|recv|read|pipe|note|worktree|skill|savings|watch|kill|forget|shim|connect|--version (see nex-host help)";

    /// A subcommand, with what it was given.
    #[derive(Debug, PartialEq)]
    enum Command<'a> {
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
    enum Shim {
        Install,
        Remove,
        Status,
    }

    impl<'a> Command<'a> {
        fn parse(args: &'a [String]) -> std::io::Result<Command<'a>> {
            let Some((cmd, rest)) = args.split_first() else { return Ok(Command::Usage) };
            Ok(match cmd.as_str() {
                "--version" | "-V" | "version" => Command::Version,
                "help" | "--help" | "-h" => Command::Help,
                "daemon" => Command::Daemon,
                c @ ("launch" | "run") => Command::Launch { opts: Launch::parse(rest)?, here: c == "run" },
                "attach" => Command::Attach(one_id(rest)?),
                "subagent" => match rest {
                    [id, sub] => Command::Subagent(id, sub),
                    _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "usage: nex-host subagent ID SUB")),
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
                    Some(other) => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("shim {other}? (install, remove or status)"))),
                }),
                "kill" => Command::Kill(one_id(rest)?),
                "forget" => Command::Forget(one_id(rest)?),
                other => Command::Unknown(other),
            })
        }
    }

    fn run(args: &[String]) -> std::io::Result<i32> {
        match Command::parse(args)? {
            Command::Usage => {
                eprintln!("{USAGE}");
                Ok(2)
            }
            Command::Version => {
                println!("{}", proto::version_line());
                Ok(0)
            }
            Command::Help => {
                println!("{HELP}");
                Ok(0)
            }
            Command::Daemon => daemon::run().map(|_| 0),
            Command::Launch { opts, here } => {
                let (cols, rows) = if here { terminal_size().unwrap_or((120, 40)) } else { (opts.cols.unwrap_or(120), opts.rows.unwrap_or(40)) };
                let cwd = opts.cwd.or_else(|| std::env::current_dir().ok().map(|d| d.to_string_lossy().into_owned()));
                // `run` is typed into a shell: the agent gets that shell's environment.
                let env = here.then(|| std::env::vars().collect());
                let r = client::request(
                    &Request::Launch {
                        argv: opts.argv,
                        kind: opts.kind,
                        name: opts.name,
                        cwd,
                        cols: Some(cols),
                        rows: Some(rows),
                        env,
                        parent: None,
                    },
                    true,
                )?;
                let id = r.id.unwrap_or_default();
                if !here {
                    println!("{id}");
                    return Ok(0);
                }
                attach::run(&id)
            }
            Command::Attach(id) => attach::run(id),
            Command::Subagent(id, sub) => client::subagent(id, sub),
            Command::List { json } => {
                let sessions = match client::request(&Request::List, false) {
                    Ok(r) => r.sessions.unwrap_or_default(),
                    // No daemon: nothing is running.
                    Err(e) if e.kind() != io::ErrorKind::Other => Vec::new(),
                    Err(e) => return Err(e),
                };
                if json {
                    println!("{}", serde_json::to_string(&proto::Response::sessions(sessions)).map_err(io::Error::other)?);
                    return Ok(0);
                }
                if sessions.is_empty() {
                    println!("No agents running.");
                }
                for line in commands::tree(&sessions) {
                    println!("{line}");
                }
                Ok(0)
            }
            Command::Spawn(rest) => commands::spawn(rest),
            Command::Send(rest) => commands::send(rest),
            Command::Done(rest) => commands::done(rest),
            Command::Recv(rest) => commands::recv(rest),
            Command::Read(rest) => commands::read(rest),
            Command::Pipe(rest) => commands::pipe(rest),
            Command::PipeRun(rest) => commands::pipe_run(rest),
            Command::Worktree(rest) => commands::worktrees(rest),
            Command::Note(rest) => commands::note(rest),
            Command::Skill(rest) => skill::run(rest),
            Command::Savings(rest) => context::savings(rest, &context::path_of(None)),
            Command::Watch => client::watch(),
            Command::Connect => client::connect_stdio(),
            Command::Shim(Shim::Status) => {
                println!("{}", if shim::installed() { "on" } else { "off" });
                Ok(0)
            }
            Command::Shim(op) => {
                let paths = if op == Shim::Install { shim::install()? } else { shim::remove()? };
                for p in paths {
                    println!("{}", p.display());
                }
                Ok(0)
            }
            Command::Kill(id) => client::request(&Request::Kill { id: id.to_string() }, false).map(|_| 0),
            Command::Forget(id) => client::request(&Request::Forget { id: id.to_string() }, false).map(|_| 0),
            Command::Unknown(other) => {
                eprintln!("nex-host: unknown command `{other}`\n{USAGE}");
                Ok(2)
            }
        }
    }

    fn one_id(rest: &[String]) -> std::io::Result<&str> {
        match rest {
            [id] => Ok(id),
            _ => Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "expected one session id")),
        }
    }

    pub(crate) fn terminal_size() -> Option<(u16, u16)> {
        nex_host::sys::terminal_size(0)
    }

    /// `launch` / `run`'s options, then the command (after `--`, or from the first word that
    /// isn't an option).
    #[derive(Debug, Default, PartialEq)]
    struct Launch {
        kind: Option<String>,
        name: Option<String>,
        cwd: Option<String>,
        cols: Option<u16>,
        rows: Option<u16>,
        argv: Vec<String>,
    }

    impl Launch {
        fn parse(args: &[String]) -> std::io::Result<Launch> {
            let bad = |m: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, m);
            let number =
                |a: &commands::Args, name: &str| a.value(name).map(|n| n.parse().map_err(|_| bad(format!("{name} takes a number")))).transpose();
            let a = commands::Args::parse_up_to_command(args, &["--kind", "--name", "--cwd", "--cols", "--rows"], &[])?;
            let o = Launch {
                kind: a.value("--kind").map(str::to_string),
                name: a.value("--name").map(str::to_string),
                cwd: a.value("--cwd").map(str::to_string),
                cols: number(&a, "--cols")?,
                rows: number(&a, "--rows")?,
                argv: a.rest,
            };
            if o.argv.is_empty() {
                return Err(bad("nothing to run (e.g. nex-host run -- claude)".into()));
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
}
