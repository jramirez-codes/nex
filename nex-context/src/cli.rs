//! The `nex-context` command line:
//!
//! ```text
//! nex-context index [ROOT]                         index (or update the index of) a repository
//! nex-context serve [--root ROOT]                  serve MCP on stdio (indexing on the first call)
//! nex-context outline [ROOT] [--prefix P] [--format F]   print the repository outline
//! nex-context symbol NAME [--root ROOT] [--file F] [--format F]   print a symbol's source
//! nex-context savings [--verbose] [--json] [--model M] [--utc] [--reset]   the token-savings dashboard
//! nex-context --version | --help
//! ```
//!
//! ROOT defaults to the git work tree the current directory is in (else the current directory).
//! Every command also takes `--db PATH` (default `ROOT/.nex-context/index.snap`). This is the only
//! place errors become text and exit codes.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};

use crate::ctx::Ctx;
use crate::index::{IndexStats, index_repo};
use crate::lang::Languages;
use crate::savings::{self, dashboard};
use crate::store::{SnapshotStore, Store, default_index_path};
use crate::tools::registry::Registry;
use crate::{Error, mcp, wire};

/// What `--help` and usage errors print.
const USAGE: &str = "\
usage:
  nex-context index [ROOT]                         index (or update the index of) a repository
  nex-context serve [--root ROOT]                  serve MCP on stdio (indexing on the first call)
  nex-context outline [ROOT] [--prefix P] [--format F]   print the repository outline
  nex-context symbol NAME [--root ROOT] [--file F] [--format F]   print a symbol's source
  nex-context savings [--verbose] [--json] [--model M] [--utc] [--reset]   the token-savings dashboard
  nex-context --version | --help

ROOT defaults to the git work tree you are in (else the current directory).
index, serve, outline and symbol also take --db PATH (default ROOT/.nex-context/index.snap).
outline and symbol print NCX1 (the compact wire format) unless --format json.
";

/// A parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Index { root: Option<PathBuf>, db: Option<PathBuf> },
    Serve { root: Option<PathBuf>, db: Option<PathBuf> },
    Outline { root: Option<PathBuf>, db: Option<PathBuf>, prefix: Option<String>, format: String },
    Symbol { root: Option<PathBuf>, db: Option<PathBuf>, name: String, file: Option<String>, format: String },
    Savings(dashboard::Options),
}

/// The flags and positionals after the command name.
#[derive(Default)]
struct Rest {
    root: Option<PathBuf>,
    db: Option<PathBuf>,
    prefix: Option<String>,
    file: Option<String>,
    format: Option<String>,
    model: Option<String>,
    json: bool,
    verbose: bool,
    utc: bool,
    reset: bool,
    positionals: Vec<String>,
}

impl Rest {
    /// Split `args` into flags and positionals, refusing any flag not in `allowed` and more
    /// than `max_positionals` positionals.
    fn read(command: &str, args: &[String], allowed: &[&str], max_positionals: usize) -> std::result::Result<Self, String> {
        let mut rest = Rest::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if !arg.starts_with('-') {
                if rest.positionals.len() == max_positionals {
                    return Err(format!("unexpected argument {arg} for {command}"));
                }
                rest.positionals.push(arg.clone());
                continue;
            }
            if !allowed.contains(&arg.as_str()) {
                return Err(format!("unknown flag {arg} for {command}"));
            }
            let switch = match arg.as_str() {
                "--json" => Some(&mut rest.json),
                "--verbose" => Some(&mut rest.verbose),
                "--utc" => Some(&mut rest.utc),
                "--reset" => Some(&mut rest.reset),
                _ => None,
            };
            if let Some(switch) = switch {
                *switch = true;
                continue;
            }
            let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?.clone();
            match arg.as_str() {
                "--root" => rest.root = Some(value.into()),
                "--db" => rest.db = Some(value.into()),
                "--prefix" => rest.prefix = Some(value),
                "--file" => rest.file = Some(value),
                "--format" => rest.format = Some(value),
                "--model" => rest.model = Some(value),
                _ => return Err(format!("unknown flag {arg} for {command}")),
            }
        }
        Ok(rest)
    }
}

/// `format`, or the default one.
fn or_default_format(format: Option<String>) -> String {
    format.unwrap_or_else(|| wire::DEFAULT_FORMAT.to_string())
}

/// Parse `args` (without the program name). Err is the usage error message.
pub fn parse(args: &[String]) -> std::result::Result<Command, String> {
    let Some((command, args)) = args.split_first() else {
        return Ok(Command::Help);
    };
    let command = command.as_str();
    match command {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" => Ok(Command::Version),
        "index" => {
            let rest = Rest::read(command, args, &["--db"], 1)?;
            let root = rest.positionals.first().map(PathBuf::from);
            Ok(Command::Index { root, db: rest.db })
        }
        "serve" => {
            let rest = Rest::read(command, args, &["--root", "--db"], 0)?;
            Ok(Command::Serve { root: rest.root, db: rest.db })
        }
        "outline" => {
            let rest = Rest::read(command, args, &["--db", "--prefix", "--format"], 1)?;
            let root = rest.positionals.first().map(PathBuf::from);
            Ok(Command::Outline { root, db: rest.db, prefix: rest.prefix, format: or_default_format(rest.format) })
        }
        "symbol" => {
            let rest = Rest::read(command, args, &["--root", "--db", "--file", "--format"], 1)?;
            let name = rest.positionals.into_iter().next().ok_or("symbol needs a NAME")?;
            Ok(Command::Symbol { root: rest.root, db: rest.db, name, file: rest.file, format: or_default_format(rest.format) })
        }
        "savings" => {
            let rest = Rest::read(command, args, &["--verbose", "--json", "--model", "--utc", "--reset"], 0)?;
            Ok(Command::Savings(dashboard::Options { verbose: rest.verbose, json: rest.json, model: rest.model, utc: rest.utc, reset: rest.reset }))
        }
        _ => Err(format!("unknown command {command}")),
    }
}

/// Run the command line `args` (without the program name).
pub fn run(args: Vec<String>) -> ExitCode {
    let cmd = match parse(&args) {
        Ok(cmd) => cmd,
        Err(msg) => {
            eprint!("nex-context: {msg}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match execute(cmd, &mut std::io::stdout().lock(), &mut std::io::stderr().lock()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("nex-context: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Run a parsed command, writing its normal output to `out` (stdout) and progress to `err` (stderr).
pub fn execute(cmd: Command, out: &mut dyn Write, err: &mut dyn Write) -> crate::Result<ExitCode> {
    match cmd {
        Command::Help => out.write_all(USAGE.as_bytes())?,
        Command::Version => writeln!(out, "nex-context {}", env!("CARGO_PKG_VERSION"))?,
        Command::Index { root, db } => {
            let (root, mut store) = open(root.as_deref(), db)?;
            let stats = update(&root, &mut store)?;
            write_summary(out, &stats)?;
        }
        Command::Serve { root, db } => {
            // Outside any repository, with no --root, the "repository" would be the whole
            // current directory (a home directory, say): serve, but refuse every tool call.
            if root.is_none() && git_toplevel().is_none() {
                let cwd = std::fs::canonicalize(".")?;
                writeln!(err, "nex-context: {} is not in a git repository; tools are off (pass --root DIR)", cwd.display())?;
                let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(&cwd)?));
                ctx.call_error = Some(not_a_repository(&cwd));
                mcp::serve(ctx, std::io::stdin().lock(), std::io::stdout().lock())?;
                return Ok(ExitCode::SUCCESS);
            }
            // Answer `initialize` at once: the index is brought up to date on the first tool
            // call, and a failure there is that call's error, not the end of the server.
            let (_, store) = open(root.as_deref(), db)?;
            // stdout carries the MCP stream, so this goes to stderr.
            writeln!(err, "nex-context: serving {}", store.root().display())?;
            let mut ctx = Ctx::new(Box::new(store));
            ctx.index_pending = true;
            mcp::serve(ctx, std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Command::Outline { root, db, prefix, format } => {
            let mut ctx = updated_ctx(root.as_deref(), db)?;
            let text = call_tool(&mut ctx, "get_repo_outline", args_object([("prefix", prefix)]), &format)?;
            writeln!(out, "{text}")?;
        }
        Command::Symbol { root, db, name, file, format } => {
            let mut ctx = updated_ctx(root.as_deref(), db)?;
            let text = call_tool(&mut ctx, "get_symbol_source", args_object([("name", Some(name)), ("file", file)]), &format)?;
            writeln!(out, "{text}")?;
        }
        Command::Savings(opts) => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            dashboard::run(&opts, savings::log::ledger_dir().as_deref(), now, out)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The repository to work on: `root` when given, else the git work tree the current directory
/// is in, else the current directory. Canonical.
fn resolve_root(root: Option<&Path>) -> std::io::Result<PathBuf> {
    if let Some(root) = root {
        return std::fs::canonicalize(root);
    }
    std::fs::canonicalize(git_toplevel().unwrap_or_else(|| PathBuf::from(".")))
}

/// The git work tree the current directory is in, if any.
fn git_toplevel() -> Option<PathBuf> {
    std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// What every tool call answers when `serve` runs outside any repository.
fn not_a_repository(cwd: &Path) -> String {
    format!(
        "nex-context is not serving any repository: {} is not in a git work tree. Read files directly, or start nex-context with --root DIR.",
        cwd.display()
    )
}

/// The repository (see [`resolve_root`]) and its index: at `db`, or the default place under it.
fn open(root: Option<&Path>, db: Option<PathBuf>) -> crate::Result<(PathBuf, SnapshotStore)> {
    let root = resolve_root(root)?;
    let db = db.unwrap_or_else(|| default_index_path(&root));
    let store = SnapshotStore::open(&root, &db)?;
    Ok((root, store))
}

/// Bring the index up to date.
fn update(root: &Path, store: &mut dyn Store) -> crate::Result<IndexStats> {
    index_repo(root, store, &Languages::all())
}

/// A context over the index of `root`, brought up to date.
fn updated_ctx(root: Option<&Path>, db: Option<PathBuf>) -> crate::Result<Ctx> {
    let (root, mut store) = open(root, db)?;
    update(&root, &mut store)?;
    Ok(Ctx::new(Box::new(store)))
}

fn write_summary(to: &mut dyn Write, stats: &IndexStats) -> std::io::Result<()> {
    writeln!(
        to,
        "indexed {} files ({} changed, {} removed): {} symbols, {} edges in {} ms",
        stats.scanned,
        stats.reindexed,
        stats.removed,
        stats.nodes,
        stats.edges,
        stats.elapsed.as_millis()
    )
}

/// A tool's arguments object, leaving out the absent ones.
fn args_object<const N: usize>(pairs: [(&str, Option<String>); N]) -> Value {
    let map: Map<String, Value> = pairs.into_iter().filter_map(|(key, value)| Some((key.to_string(), Value::String(value?)))).collect();
    Value::Object(map)
}

/// Run the tool called `name` and encode its result as `format`.
fn call_tool(ctx: &mut Ctx, name: &str, args: Value, format: &str) -> crate::Result<String> {
    let encoder = wire::encoder(format).ok_or_else(|| Error::InvalidArgs(format!("unknown format {format}")))?;
    let registry = Registry::all();
    let tool = registry.get(name).ok_or_else(|| Error::NotFound(format!("tool {name}")))?;
    // As over MCP: a file the call finds changed, created or deleted is brought up to date.
    let result = crate::mcp::dispatch::run_fresh(ctx, tool, args)?;
    Ok(encoder.encode(name, &result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> std::result::Result<Command, String> {
        parse(&line.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    fn here() -> Option<PathBuf> {
        None
    }

    fn assert_code(code: ExitCode, want: ExitCode) {
        assert_eq!(format!("{code:?}"), format!("{want:?}"));
    }

    /// Execute `cmd`, returning its result, stdout and stderr.
    fn executed(cmd: Command) -> (crate::Result<ExitCode>, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = execute(cmd, &mut out, &mut err);
        (result, String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&err).into_owned())
    }

    #[test]
    fn help_and_version() {
        for line in ["", "-h", "--help", "help"] {
            assert_eq!(parsed(line), Ok(Command::Help), "{line}");
        }
        for line in ["-V", "--version"] {
            assert_eq!(parsed(line), Ok(Command::Version), "{line}");
        }
    }

    #[test]
    fn defaults() {
        let json = || wire::DEFAULT_FORMAT.to_string();
        assert_eq!(parsed("index"), Ok(Command::Index { root: here(), db: None }));
        assert_eq!(parsed("serve"), Ok(Command::Serve { root: here(), db: None }));
        assert_eq!(parsed("outline"), Ok(Command::Outline { root: here(), db: None, prefix: None, format: json() }));
        assert_eq!(parsed("symbol foo"), Ok(Command::Symbol { root: here(), db: None, name: "foo".into(), file: None, format: json() }));
        assert_eq!(parsed("savings"), Ok(Command::Savings(dashboard::Options::default())));
    }

    #[test]
    fn every_flag() {
        let db = || Some(PathBuf::from("i.db"));
        assert_eq!(parsed("index repo --db i.db"), Ok(Command::Index { root: Some("repo".into()), db: db() }));
        assert_eq!(parsed("serve --root repo --db i.db"), Ok(Command::Serve { root: Some("repo".into()), db: db() }));
        assert_eq!(
            parsed("outline --prefix src/ repo --format compact --db i.db"),
            Ok(Command::Outline { root: Some("repo".into()), db: db(), prefix: Some("src/".into()), format: "compact".into() })
        );
        assert_eq!(
            parsed("symbol --root repo --file a.rs Parser::new --format compact --db i.db"),
            Ok(Command::Symbol {
                root: Some("repo".into()),
                db: db(),
                name: "Parser::new".into(),
                file: Some("a.rs".into()),
                format: "compact".into()
            })
        );
        assert_eq!(
            parsed("savings --json --verbose --model claude-sonnet-5-5 --utc --reset"),
            Ok(Command::Savings(dashboard::Options { verbose: true, json: true, model: Some("claude-sonnet-5-5".into()), utc: true, reset: true }))
        );
    }

    #[test]
    fn usage_errors() {
        assert_eq!(parsed("symbol"), Err("symbol needs a NAME".into()));
        assert_eq!(parsed("symbol --root repo"), Err("symbol needs a NAME".into()));
        for flag in ["--db", "--root", "--file", "--format"] {
            assert_eq!(parsed(&format!("symbol x {flag}")), Err(format!("{flag} needs a value")));
        }
        assert_eq!(parsed("outline --prefix"), Err("--prefix needs a value".into()));
        assert_eq!(parsed("savings --model"), Err("--model needs a value".into()));

        // Each line, and what its message must name.
        for (line, named) in [
            ("frob", "frob"),
            ("--db i.db", "--db"),
            ("index --nope", "--nope"),
            ("index a b", "b"),
            ("outline a extra", "extra"),
            ("serve extra", "extra"),
            ("symbol a second", "second"),
            ("savings extra", "extra"),
            ("index --prefix p", "--prefix"),
            ("index --root r", "--root"),
            ("serve --format json", "--format"),
            ("outline --root r", "--root"),
            ("outline --file f", "--file"),
            ("symbol x --prefix p", "--prefix"),
            ("symbol x --json", "--json"),
            ("savings --db i.db", "--db"),
            ("savings --format json", "--format"),
            ("outline --verbose", "--verbose"),
            ("symbol x --model m", "--model"),
        ] {
            let msg = parsed(line).expect_err(line);
            assert!(msg.split_whitespace().any(|word| word == named), "{line}: {msg}");
        }
    }

    #[test]
    fn tool_arguments_leave_out_absent_values() {
        assert_eq!(args_object([("prefix", None)]), serde_json::json!({}));
        assert_eq!(args_object([("name", Some("n".into())), ("file", None)]), serde_json::json!({"name": "n"}));
    }

    #[test]
    fn execute_help_and_version() {
        let (code, out, err) = executed(Command::Help);
        assert_code(code.unwrap(), ExitCode::SUCCESS);
        assert_eq!((out.as_str(), err.as_str()), (USAGE, ""));

        let (code, out, err) = executed(Command::Version);
        assert_code(code.unwrap(), ExitCode::SUCCESS);
        assert_eq!(out, format!("nex-context {}\n", env!("CARGO_PKG_VERSION")));
        assert_eq!(err, "");
    }

    #[test]
    fn execute_index_on_a_missing_root_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let (result, out, _) = executed(Command::Index { root: Some(dir.path().join("missing")), db: None });
        assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
        assert_eq!(out, "");
    }
}
