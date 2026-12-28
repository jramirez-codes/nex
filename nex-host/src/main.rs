//! The `nex-host` program. nex runs it over ssh; it works by hand too. Its subcommands and
//! their options are read in `commands/command_line.rs` (with what `nex-host help` prints);
//! this runs them. `commands/` holds the agents' commands.
//!
//! The modules are listed in `lib.rs`; they only build on Linux and macOS.

#![warn(clippy::undocumented_unsafe_blocks)]

#[cfg(unix)]
mod agent_setup;
#[cfg(unix)]
mod client;
#[cfg(unix)]
mod commands;
#[cfg(unix)]
mod daemon;
#[cfg(unix)]
mod pipeline;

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
    use nex_host::sys;

    use crate::agent_setup::{shim, skill, symdex};
    use crate::commands::command_line::{Command, HELP, Launch, Shim, USAGE};
    use crate::{client, commands, daemon};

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

    /// Run the subcommand `args` name; its exit code.
    fn run(args: &[String]) -> io::Result<i32> {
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
            Command::Launch { opts, here } => launch(opts, here),
            Command::Attach(id) => client::attach::run(id),
            Command::Subagent(id, sub) => client::subagent(id, sub),
            Command::List { json } => list(json),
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
            Command::Savings(rest) => symdex::savings(rest, &symdex::path_of(None)),
            Command::Watch => client::watch(),
            Command::Connect => client::connect_stdio(),
            Command::Shim(op) => set_shim(op),
            Command::Kill(id) => client::request(&Request::Kill { id: id.to_string() }, false).map(|_| 0),
            Command::Forget(id) => client::request(&Request::Forget { id: id.to_string() }, false).map(|_| 0),
            Command::Unknown(other) => {
                eprintln!("nex-host: unknown command `{other}`\n{USAGE}");
                Ok(2)
            }
        }
    }

    /// `run` (`here`: the agent is shown in this terminal) and `launch` (its id is printed).
    fn launch(opts: Launch, here: bool) -> io::Result<i32> {
        let (default_cols, default_rows) = sys::DEFAULT_TERMINAL_SIZE;
        let (cols, rows) = if here {
            sys::terminal_size(0).unwrap_or(sys::DEFAULT_TERMINAL_SIZE)
        } else {
            (opts.cols.unwrap_or(default_cols), opts.rows.unwrap_or(default_rows))
        };
        let cwd = opts.cwd.or_else(|| std::env::current_dir().ok().map(|d| d.to_string_lossy().into_owned()));
        // `run` is typed into a shell: the agent gets that shell's environment.
        let env = here.then(|| std::env::vars().collect());
        let request =
            Request::Launch { argv: opts.argv, kind: opts.kind, name: opts.name, cwd, cols: Some(cols), rows: Some(rows), env, parent: None };
        let id = client::request(&request, true)?.id.unwrap_or_default();
        if here {
            return client::attach::run(&id);
        }
        println!("{id}");
        Ok(0)
    }

    /// `list`: what's running, as a tree or one JSON line.
    fn list(json: bool) -> io::Result<i32> {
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

    /// `shim`: put it in or take it out (printing the files changed), or say which it is.
    fn set_shim(op: Shim) -> io::Result<i32> {
        let changed = match op {
            Shim::Install => shim::install()?,
            Shim::Remove => shim::remove()?,
            Shim::Status => {
                // nex asks whenever it connects to a host: the time to teach a shim from an
                // older nex-host the agent CLIs added since.
                if let Err(e) = shim::refresh() {
                    eprintln!("nex-host: couldn't update the shim: {e}");
                }
                println!("{}", if shim::installed() { "on" } else { "off" });
                return Ok(0);
            }
        };
        for path in changed {
            println!("{}", path.display());
        }
        Ok(0)
    }
}
