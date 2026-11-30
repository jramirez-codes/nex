//! nex-context, the code-intelligence MCP server, when it's installed: agents nex-host
//! starts get it as an MCP server, and `nex-host savings` runs its dashboard. nex-host knows
//! it only by its command line (`nex-context serve`: MCP over stdio, in the current folder;
//! `nex-context savings [--json]`), never its code.
//!
//! Found on the `PATH` the agent will run with ([`path_of`]). Claude Code gets it through
//! `--mcp-config` and a file nex-host writes in its run folder ([`config_name`]), which adds to
//! the user's own servers rather than replacing them; Codex through `-c mcp_servers.…`
//! overrides, which merge into its `config.toml`. When it isn't on the `PATH`, nothing
//! changes.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nex_host::clis::{self, Cli};
use nex_host::paths;

/// The program's name, and the MCP server's name in the agents' configs.
pub const SERVER: &str = "nex-context";

/// Claude Code's subcommands (`claude mcp list`, `claude doctor`, …): they aren't sessions,
/// and refuse `--mcp-config`.
const CLAUDE_SUBCOMMANDS: &[&str] = &[
    "mcp",
    "config",
    "doctor",
    "update",
    "upgrade",
    "install",
    "migrate-installer",
    "setup-token",
    "plugin",
    "plugins",
    "auth",
    "login",
    "logout",
    "agents",
];

/// What `nex-host savings` says when nex-context isn't on the `PATH`.
pub const MISSING: &str = "nex-context isn't installed (no `nex-context` on PATH); install it to see its token savings";

/// The `PATH` an agent started with `env` runs with: its `PATH` when `env` has one, else
/// this process's.
pub fn path_of(env: Option<&[(String, String)]>) -> OsString {
    env.and_then(|env| env.iter().find(|(k, _)| k == "PATH"))
        .map(|(_, v)| OsString::from(v))
        .unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default())
}

/// The first executable file named [`SERVER`] in the folders of `path` (a `PATH` value),
/// as an absolute path. `None` when there is none.
pub fn find(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(SERVER))
        .find(|c| std::fs::metadata(c).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// Claude Code's MCP config naming nex-context at `bin`:
/// `{"mcpServers":{"nex-context":{"type":"stdio","command":"<bin>","args":["serve"]}}}`.
pub fn claude_config(bin: &Path) -> serde_json::Value {
    serde_json::json!({
        "mcpServers": {SERVER: {"type": "stdio", "command": bin.to_string_lossy(), "args": ["serve"]}}
    })
}

/// The name of Claude Code's config file for nex-context at `bin`:
/// `nex-context-<hash of bin>.mcp.json`. One file per binary, so agents started at once
/// (or woken later) never see one written for another.
pub fn config_name(bin: &Path) -> String {
    // FNV-1a: the same name for the same path from any nex-host build.
    let hash = bin.as_os_str().as_encoded_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    format!("{SERVER}-{hash:016x}.mcp.json")
}

/// Whether `word` names a config file [`config_name`] made.
fn is_config(word: &str) -> bool {
    Path::new(word).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&format!("{SERVER}-")) && n.ends_with(".mcp.json"))
}

/// Whether `argv`, a Claude Code command line whose first `n` words are the program, starts a
/// session (interactive, or `-p`) rather than running a [subcommand](CLAUDE_SUBCOMMANDS).
fn claude_session(argv: &[String], n: usize) -> bool {
    !argv.get(n).is_some_and(|w| CLAUDE_SUBCOMMANDS.contains(&w.as_str()))
}

/// Write [`claude_config`] for `bin` to `file` (creating its folder; replaced whole, through
/// a temporary file beside it and a rename).
pub fn write_claude_config(file: &Path, bin: &Path) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    // Unique to this call: the daemon serves each connection on a thread of its own.
    static N: AtomicU64 = AtomicU64::new(0);
    name.push(format!(".{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let temp = file.with_file_name(name);
    let text = serde_json::to_string_pretty(&claude_config(bin))?;
    std::fs::write(&temp, text + "\n")?;
    std::fs::rename(&temp, file)
}

/// What Claude Code's command line gets: `--mcp-config <file>`, and when `allow`,
/// `--allowedTools mcp__nex-context` so its tools don't stop at a permission prompt.
pub fn claude_args(file: &Path, allow: bool) -> Vec<String> {
    let mut args = vec!["--mcp-config".to_string(), file.to_string_lossy().into_owned()];
    if allow {
        args.extend(["--allowedTools".to_string(), format!("mcp__{SERVER}")]);
    }
    args
}

/// What Codex's command line gets: `-c mcp_servers.nex-context.command="<bin>"` and
/// `-c mcp_servers.nex-context.args=["serve"]` (each `-c` and its value two words; the
/// path a TOML string).
pub fn codex_args(bin: &Path) -> Vec<String> {
    let command = serde_json::to_string(&*bin.to_string_lossy()).unwrap();
    vec!["-c".to_string(), format!("mcp_servers.{SERVER}.command={command}"), "-c".to_string(), format!("mcp_servers.{SERVER}.args=[\"serve\"]")]
}

/// `argv` (a command line `cli` runs) with nex-context's arguments added, for nex-context at
/// `bin` and Claude Code's config `file`: Claude Code's at the end (before a `--`, if any:
/// its options take any number of values, so never right before a prompt), Codex's right
/// after the program (before any subcommand). Unchanged when it already has them (a
/// restored pane's command line), runs a Claude Code subcommand (`claude mcp list`), or
/// `cli` is neither.
pub fn add_args(cli: Cli, argv: &mut Vec<String>, bin: &Path, file: &Path, allow: bool) {
    let Some(n) = cli.program_len(argv) else { return };
    if cli == clis::CLAUDE {
        if !claude_session(argv, n) || argv.iter().any(|a| is_config(a)) {
            return;
        }
        let at = argv[n..].iter().position(|a| a == "--").map_or(argv.len(), |i| n + i);
        argv.splice(at..at, claude_args(file, allow));
    } else if cli == clis::CODEX {
        let ours = format!("mcp_servers.{SERVER}.");
        if argv.iter().any(|a| a.starts_with(&ours)) {
            return;
        }
        argv.splice(n..n, codex_args(bin));
    }
}

/// For the daemon starting `argv` with `env`: when it runs Claude Code or Codex
/// ([`clis::detect`]) and nex-context is on its `PATH`, write Claude Code's config
/// ([`config_name`]) to nex-host's run folder and [`add_args`]. Anything going wrong leaves
/// `argv` as it was, and is returned for the log.
pub fn wire(argv: &mut Vec<String>, env: Option<&[(String, String)]>, allow: bool) -> io::Result<()> {
    wire_with(paths::run_dir(), argv, env, allow)
}

/// [`wire`], with Claude Code's config in `dir` (`None`: there's nowhere to put it).
fn wire_with(dir: Option<PathBuf>, argv: &mut Vec<String>, env: Option<&[(String, String)]>, allow: bool) -> io::Result<()> {
    let Some(cli) = clis::detect(argv) else { return Ok(()) };
    let Some(bin) = find(&path_of(env)) else { return Ok(()) };
    if cli == clis::CLAUDE {
        if cli.program_len(argv).is_none_or(|n| !claude_session(argv, n)) {
            return Ok(());
        }
        let dir = dir.ok_or_else(|| io::Error::other("no home folder for nex-host's state"))?;
        let file = dir.join(config_name(&bin));
        write_claude_config(&file, &bin)?;
        add_args(cli, argv, &bin, &file, allow);
    } else {
        add_args(cli, argv, &bin, Path::new(""), allow);
    }
    Ok(())
}

/// `nex-host savings ARGS…`: run `nex-context savings ARGS…` from `path` (a `PATH` value),
/// its output straight to this terminal, and return its exit code. [`MISSING`] as an error
/// (kind `NotFound`) when it isn't there.
pub fn savings(args: &[String], path: &OsStr) -> io::Result<i32> {
    let bin = find(path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, MISSING))?;
    let status = std::process::Command::new(bin).arg("savings").args(args).status()?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nex-context-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn fake_bin(dir: &Path, script: &str) -> PathBuf {
        let bin = dir.join(SERVER);
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn env_with(path: &Path) -> Vec<(String, String)> {
        vec![("PATH".into(), path.to_str().unwrap().into())]
    }

    #[test]
    fn finds_an_executable_nex_context_on_path() {
        let d = tmp("finds");
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let in_a = fake_bin(&a, "#!/bin/sh\n");
        assert_eq!(find(a.as_os_str()), Some(in_a.clone()));
        let both = std::env::join_paths([&b, &a]).unwrap();
        assert_eq!(find(&both), Some(in_a));
        let in_b = fake_bin(&b, "#!/bin/sh\n");
        assert_eq!(find(&both), Some(in_b));
    }

    #[test]
    fn no_nex_context_means_none() {
        assert_eq!(find(OsStr::new("")), None);

        let d = tmp("none");
        let plain = d.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join(SERVER), "").unwrap();
        std::fs::set_permissions(plain.join(SERVER), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(find(plain.as_os_str()), None);

        let folder = d.join("folder");
        std::fs::create_dir_all(folder.join(SERVER)).unwrap();
        assert_eq!(find(folder.as_os_str()), None);

        // Relative entries are ignored, whatever the current folder holds.
        assert_eq!(find(OsStr::new(".")), None);
    }

    #[test]
    fn path_of_takes_the_envs_path() {
        let env = [("PATH".to_string(), "/x:/y".to_string())];
        assert_eq!(path_of(Some(&env)), OsString::from("/x:/y"));
        let ours = std::env::var_os("PATH").unwrap_or_default();
        let other = [("HOME".to_string(), "/h".to_string())];
        assert_eq!(path_of(Some(&other)), ours);
        assert_eq!(path_of(None), ours);
    }

    #[test]
    fn claude_config_names_the_server() {
        assert_eq!(
            claude_config(Path::new("/opt/bin/nex-context")),
            json!({"mcpServers": {"nex-context": {
                "type": "stdio", "command": "/opt/bin/nex-context", "args": ["serve"]
            }}})
        );
    }

    #[test]
    fn writes_the_claude_config_whole() {
        let dir = tmp("writes").join("sub/dir");
        let file = dir.join("cfg.json");
        for bin in ["/one/nex-context", "/two/nex-context"] {
            let bin = Path::new(bin);
            write_claude_config(&file, bin).unwrap();
            let text = std::fs::read_to_string(&file).unwrap();
            assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), claude_config(bin));
        }
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [OsString::from("cfg.json")]);
    }

    #[test]
    fn claude_args_with_and_without_allow() {
        let file = Path::new("/s/nex-context-0123.mcp.json");
        assert_eq!(claude_args(file, false), v(&["--mcp-config", "/s/nex-context-0123.mcp.json"]));
        assert_eq!(claude_args(file, true), v(&["--mcp-config", "/s/nex-context-0123.mcp.json", "--allowedTools", "mcp__nex-context"]));
    }

    #[test]
    fn codex_args_are_config_overrides() {
        assert_eq!(
            codex_args(Path::new("/usr/bin/nex-context")),
            v(&["-c", "mcp_servers.nex-context.command=\"/usr/bin/nex-context\"", "-c", "mcp_servers.nex-context.args=[\"serve\"]",])
        );
        assert_eq!(codex_args(Path::new("/a\"b/nex-context"))[1], "mcp_servers.nex-context.command=\"/a\\\"b/nex-context\"");
    }

    #[test]
    fn claude_gets_its_args_at_the_end_or_before_dashdash() {
        let bin = Path::new("/b/nex-context");
        let file = Path::new("/s/nex-context-0123.mcp.json");
        let add = |words: &[&str], allow| {
            let mut argv = v(words);
            add_args(clis::CLAUDE, &mut argv, bin, file, allow);
            let once = argv.clone();
            add_args(clis::CLAUDE, &mut argv, bin, file, allow);
            assert_eq!(argv, once);
            argv
        };
        assert_eq!(
            add(&["claude", "--model", "sonnet", "task text"], false),
            v(&["claude", "--model", "sonnet", "task text", "--mcp-config", "/s/nex-context-0123.mcp.json"])
        );
        assert_eq!(add(&["claude", "-p", "--", "hi"], false), v(&["claude", "-p", "--mcp-config", "/s/nex-context-0123.mcp.json", "--", "hi"]));
        assert_eq!(
            add(&["node", "/x/@anthropic-ai/claude-code/cli.js", "hi"], false),
            v(&["node", "/x/@anthropic-ai/claude-code/cli.js", "hi", "--mcp-config", "/s/nex-context-0123.mcp.json"])
        );
        // A restored pane's command line, with a config for another binary.
        let restored = &["claude", "--mcp-config", "/s/nex-context-ffff.mcp.json", "hi"];
        assert_eq!(add(restored, false), v(restored));
        assert_eq!(
            add(&["claude", "hi"], true),
            v(&["claude", "hi", "--mcp-config", "/s/nex-context-0123.mcp.json", "--allowedTools", "mcp__nex-context"])
        );
    }

    #[test]
    fn claude_subcommands_are_left_alone() {
        for words in [&["claude", "mcp", "list"][..], &["claude", "doctor"], &["claude", "update"], &["claude", "config", "get", "x"]] {
            let mut argv = v(words);
            add_args(clis::CLAUDE, &mut argv, Path::new("/b/nex-context"), Path::new("/s/nex-context-1.mcp.json"), true);
            assert_eq!(argv, v(words));
        }
    }

    #[test]
    fn config_names_are_per_binary() {
        let (a, b) = (Path::new("/a/nex-context"), Path::new("/b/nex-context"));
        assert_eq!(config_name(a), config_name(a));
        assert_ne!(config_name(a), config_name(b));
        assert!(is_config(&format!("/run/{}", config_name(a))));
        assert!(!is_config("/run/other.json"));
    }

    #[test]
    fn writing_the_config_from_many_threads_at_once_works() {
        let file = tmp("threads").join("cfg.json");
        let bin = Path::new("/b/nex-context");
        let threads: Vec<_> = (0..16)
            .map(|_| {
                std::thread::spawn({
                    let file = file.clone();
                    move || write_claude_config(&file, bin)
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), claude_config(bin));
    }

    #[test]
    fn codex_gets_its_args_after_the_program() {
        let bin = Path::new("/b/nex-context");
        let mut argv = v(&["codex", "exec", "fix it"]);
        add_args(clis::CODEX, &mut argv, bin, Path::new(""), false);
        let mut want = v(&["codex"]);
        want.extend(codex_args(bin));
        want.extend(v(&["exec", "fix it"]));
        assert_eq!(argv, want);
        add_args(clis::CODEX, &mut argv, bin, Path::new(""), false);
        assert_eq!(argv, want);
    }

    #[test]
    fn other_programs_are_left_alone() {
        for (cli, words) in [(clis::CLAUDE, ["sleep", "30"]), (clis::CODEX, ["claude", "x"])] {
            let mut argv = v(&words);
            add_args(cli, &mut argv, Path::new("/b/nex-context"), Path::new("/s/cfg.json"), true);
            assert_eq!(argv, v(&words));
        }
    }

    #[test]
    fn wire_on_and_off() {
        let d = tmp("wire");
        let (full, empty) = (d.join("full"), d.join("empty"));
        std::fs::create_dir_all(&full).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        let bin = fake_bin(&full, "#!/bin/sh\n");
        let (on, off) = (env_with(&full), env_with(&empty));
        let file = d.join(config_name(&bin));
        let dir = Some(d.clone());

        let mut argv = v(&["claude", "hi"]);
        wire_with(dir.clone(), &mut argv, Some(&off), false).unwrap();
        assert_eq!(argv, v(&["claude", "hi"]));
        assert!(!file.exists());

        wire_with(dir.clone(), &mut argv, Some(&on), false).unwrap();
        assert!(argv.ends_with(&v(&["--mcp-config", file.to_str().unwrap()])));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), claude_config(&bin));

        let mut argv = v(&["codex", "hi"]);
        wire_with(dir.clone(), &mut argv, Some(&on), false).unwrap();
        let mut want = v(&["codex"]);
        want.extend(codex_args(&bin));
        want.push("hi".into());
        assert_eq!(argv, want);

        let mut argv = v(&["sleep", "30"]);
        wire_with(dir.clone(), &mut argv, Some(&on), false).unwrap();
        assert_eq!(argv, v(&["sleep", "30"]));

        let mut argv = v(&["claude", "mcp", "list"]);
        wire_with(dir, &mut argv, Some(&on), false).unwrap();
        assert_eq!(argv, v(&["claude", "mcp", "list"]));

        let mut argv = v(&["claude", "hi"]);
        assert!(wire_with(None, &mut argv, Some(&on), false).is_err());
        assert_eq!(argv, v(&["claude", "hi"]));
    }

    #[test]
    fn savings_runs_nex_context_savings() {
        let d = tmp("savings");
        fake_bin(&d, "#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/args\"\nexit 3\n");
        assert_eq!(savings(&["--json".into()], d.as_os_str()).unwrap(), 3);
        assert_eq!(std::fs::read_to_string(d.join("args")).unwrap(), "savings --json\n");
    }

    #[test]
    fn savings_without_nex_context_is_a_clear_error() {
        let d = tmp("missing");
        let err = savings(&[], d.as_os_str()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(err.to_string(), MISSING);
    }
}
