//! symdex end to end, with shell scripts standing in for it and for the agent CLIs:
//! agents nex-host starts get it as an MCP server only when it's on the PATH, and `nex-host
//! savings` runs its dashboard, or says it isn't installed.
#![cfg(unix)]
// Test helpers outside `#[test]` fns, which clippy.toml's allow-unwrap-in-tests doesn't reach.
#![allow(clippy::unwrap_used)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::{EVENTUALLY, Host, wait_for};

/// A folder of stand-in programs, first on the PATH.
fn bin(h: &Host) -> PathBuf {
    let dir = h.home.join("bin");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// An agent CLI that writes its arguments, one per line, to `<name>.args` beside it and
/// waits.
fn fake_cli(dir: &Path, name: &str) -> PathBuf {
    script(dir, name, &format!("printf '%s\\n' \"$@\" > \"{}/{name}.args\"\nexec /bin/sleep 30\n", dir.display()))
}

fn fake_context(dir: &Path) -> PathBuf {
    script(dir, "symdex", "echo \"symdex $*\"\nexit 3\n")
}

/// `nex-host args…` with only `dir` on the PATH (and, for the stand-ins' `sleep`, the
/// folder of `/bin/sleep`, run by its full path).
fn run_with(h: &Host, dir: &Path, args: &[&str]) -> Output {
    h.cmd(args).env("PATH", dir).output().unwrap()
}

/// The config files nex-host wrote.
fn configs(h: &Host) -> Vec<PathBuf> {
    let run = h.home.join(".nex/run");
    let mut found: Vec<PathBuf> = std::fs::read_dir(run).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    found.retain(|p| p.to_string_lossy().ends_with(".mcp.json"));
    found
}

/// What the stand-in CLI `name` in `dir` was started with.
fn args_of(dir: &Path, name: &str) -> Vec<String> {
    let file = dir.join(format!("{name}.args"));
    wait_for(&format!("{name} to start"), EVENTUALLY, || file.exists() && std::fs::read_to_string(&file).is_ok_and(|s| !s.is_empty()));
    std::fs::read_to_string(&file).unwrap().lines().map(str::to_string).collect()
}

#[test]
fn spawned_claude_gets_symdex_through_its_mcp_config() {
    let h = Host::new();
    let dir = bin(&h);
    let claude = fake_cli(&dir, "claude");
    let ctx = fake_context(&dir);
    let out = run_with(&h, &dir, &["spawn", "helper", "do it", "--", claude.to_str().unwrap()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let args = args_of(&dir, "claude");
    let [config] = &configs(&h)[..] else { panic!("one config: {:?}", configs(&h)) };
    let at = args.iter().position(|a| a == "--mcp-config").expect("--mcp-config");
    assert_eq!(args[at + 1], config.to_string_lossy());
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config).unwrap()).unwrap();
    assert_eq!(v["mcpServers"]["symdex"]["command"], ctx.to_string_lossy().as_ref());
    assert_eq!(v["mcpServers"]["symdex"]["args"], serde_json::json!(["serve"]));
    // Its own command line, so nothing it didn't ask for is allowed.
    assert!(!args.iter().any(|a| a == "mcp__symdex"), "{args:?}");
}

#[test]
fn launched_codex_gets_symdex_as_config_overrides() {
    let h = Host::new();
    let dir = bin(&h);
    let codex = fake_cli(&dir, "codex");
    let ctx = fake_context(&dir);
    let out = run_with(&h, &dir, &["launch", "--", codex.to_str().unwrap(), "exec", "fix it"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let command = format!("mcp_servers.symdex.command={}", serde_json::to_string(&*ctx.to_string_lossy()).unwrap());
    assert_eq!(args_of(&dir, "codex"), ["-c", &command, "-c", "mcp_servers.symdex.args=[\"serve\"]", "exec", "fix it"]);
}

#[test]
fn without_symdex_nothing_changes() {
    let h = Host::new();
    let dir = bin(&h);
    let claude = fake_cli(&dir, "claude");
    let out = run_with(&h, &dir, &["spawn", "helper", "do it", "--", claude.to_str().unwrap(), "--model", "sonnet"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let args = args_of(&dir, "claude");
    assert_eq!(args[..2], ["--model", "sonnet"]);
    assert!(!args.iter().any(|a| a.contains("mcp")), "{args:?}");
    assert!(configs(&h).is_empty());
}

#[test]
fn claude_subcommands_through_the_shim_are_left_alone() {
    let h = Host::new();
    let dir = bin(&h);
    let claude = fake_cli(&dir, "claude");
    fake_context(&dir);
    let out = run_with(&h, &dir, &["launch", "--", claude.to_str().unwrap(), "mcp", "list"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(args_of(&dir, "claude"), ["mcp", "list"]);
    assert!(configs(&h).is_empty());
}

#[test]
fn savings_passes_through_to_symdex() {
    let h = Host::new();
    let dir = bin(&h);
    fake_context(&dir);
    let out = run_with(&h, &dir, &["savings", "--json"]);
    assert_eq!(out.status.code(), Some(3), "its exit code");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "symdex savings --json\n");
}

#[test]
fn savings_without_symdex_says_so_and_fails() {
    let h = Host::new();
    let dir = bin(&h);
    let out = run_with(&h, &dir, &["savings"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("symdex isn't installed"), "{err}");
}
