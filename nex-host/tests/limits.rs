//! A pipeline whose agent is stopped by a usage limit, with a fake `claude`, through the real
//! daemon.
#![cfg(target_os = "linux")]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use common::{EVENTUALLY, Host};
use nex_host::proto::Status;
use nex_host::testing::wait_for;

/// Claude Code that is stopped by a limit on its first turn: its session file says it's idle,
/// and its transcript why.
const CLAUDE: &str = r#"#!/bin/sh
id=0b9c5d1e-1111-2222-3333-444455556666
start=$(sed 's/.*) //' /proc/$$/stat | cut -d' ' -f20)
mkdir -p "$HOME/.claude/sessions" "$HOME/.claude/projects/-app"
now=$(date +%s)
printf '{"type":"assistant","timestamp":"%s","isApiErrorMessage":true,"error":"rate_limit","apiError":"usage_limit_reached","quotaLimits":{"status":"rejected","resetsAt":%s}}\n' \
  "$(date -u -d "@$now" +%Y-%m-%dT%H:%M:%SZ)" "$((now + 3600))" >> "$HOME/.claude/projects/-app/$id.jsonl"
printf '{"pid":%s,"procStart":"%s","sessionId":"%s","status":"idle"}' "$$" "$start" "$id" > "$HOME/.claude/sessions/$$.json"
echo limited
while read -r line; do :; done
"#;

#[test]
fn a_stage_doesnt_time_out_while_its_agent_waits_for_a_limit_to_reset() {
    let h = Host::new();
    let claude = h.home.join("claude");
    std::fs::write(&claude, CLAUDE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pipes = h.home.join(".config/nex/pipelines");
    std::fs::create_dir_all(&pipes).unwrap();
    let pipe = format!("timeout = \"8s\"\n[[stage]]\nname = \"build\"\ntask = \"build it\"\ncommand = [{:?}]\n", claude.to_str().unwrap());
    std::fs::write(pipes.join("limited.toml"), pipe).unwrap();
    // The first command starts the daemon, which takes the setting from it.
    let started = Instant::now();
    let out = h.cmd(&["pipe", "limited", "go", "--bg"]).env("NEX_HOST_SLEEP_AFTER", "1s").current_dir(&h.home).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let run = String::from_utf8(out.stdout).unwrap().trim().to_string();
    let screen = || h.run(&["read", &run, "--lines", "60"]);

    let agent = || h.sessions().into_iter().find(|s| s.name == "build");
    wait_for("the agent to sleep on its limit", EVENTUALLY, || agent().is_some_and(|s| s.status == Status::Sleeping));
    let limited = agent().unwrap().limited;
    assert!(limited.len() == 1 && limited[0].to.is_none(), "{limited:?}");

    std::thread::sleep(Duration::from_secs(14).saturating_sub(started.elapsed()));
    assert!(!screen().contains("in time"), "well past its 8 s, all of them limited:\n{}", screen());

    // It's still listening for the report: here, that the agent ended.
    h.run(&["kill", &agent().unwrap().id]);
    wait_for("the stage to end", EVENTUALLY, || screen().contains("✗ build"));
    assert!(!screen().contains("in time"), "{}", screen());
}
