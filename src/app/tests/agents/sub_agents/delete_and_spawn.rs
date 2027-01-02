//! An agent's menu in the app: `Delete agent…` and what `Spawn sub-agent` opens.

use std::time::Instant;

use crate::agents::model::{AgentKey, AgentKind, Source, Status, remote_key};
use crate::app::tests::agents::{probe, shell_with_agents_pane};

/// Ending a real program in a local pane, seen to end in `/proc`.
#[cfg(target_os = "linux")]
mod local_pane {
    use std::time::{Duration, Instant};

    use crate::agents::model::{AgentKey, AgentKind};
    use crate::app::ssh::hosts::AgentPrompt;
    use crate::app::tests::agents::shell_with_agents_pane;
    use crate::app::tests::harness::TestApp;
    use crate::pane::PaneId;

    /// A tab whose pane runs a stand-in `claude`, which has started a command of its own.
    fn local_claude(h: &mut TestApp, dir: &crate::app::tests::harness::TempDir) -> (PaneId, u32, i32) {
        local_claude_running(h, dir, "setsid sleep 300")
    }

    /// [`local_claude`], its command being `command`.
    fn local_claude_running(h: &mut TestApp, dir: &crate::app::tests::harness::TempDir, command: &str) -> (PaneId, u32, i32) {
        let bin = dir.join("claude");
        std::os::unix::fs::symlink("/bin/bash", &bin).unwrap();
        let (script, out) = (dir.join("script"), dir.join("pid"));
        std::fs::write(&script, format!("{command} &\necho $! > '{}.new'\nmv '{0}.new' '{0}'\nwait\n:\n", out.display())).unwrap();
        // With job control, as in the shell it's typed into: run straight, it would be the pane's own
        // program, not a job.
        let typed = format!("set -m; '{}' '{}'; sleep 300", bin.display(), script.display());
        let command = vec!["bash".to_string(), "-c".into(), typed];
        h.pass(|app, ctx| app.new_tab(ctx, None, Some(command.clone())));
        let pane = h.app.focused_pane().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < deadline, "the stand-in never ran");
            std::thread::sleep(Duration::from_millis(10));
            h.app.panes.terminal_mut(pane).unwrap().refresh_process_info();
            let t = h.app.panes.terminal(pane).unwrap();
            let agent = t.foreground_job().filter(|(_, argv)| AgentKind::detect(&t.process, argv).is_some()).map(|(pid, _)| pid);
            let started = std::fs::read_to_string(&out).ok().and_then(|p| p.trim().parse().ok());
            if let (Some(pid), Some(child)) = (agent, started) {
                h.app.track_agents();
                return (pane, pid, child);
            }
        }
    }

    #[test]
    fn deleting_an_agent_in_a_local_pane_asks_then_ends_it_with_its_commands_and_closes_the_pane() {
        let dir = crate::app::tests::harness::TempDir::new("delete-local");
        let mut h = shell_with_agents_pane();
        let tabs = h.app.tabs.len();
        let (pane, pid, child) = local_claude(&mut h, &dir);
        h.app.dismiss_agent(AgentKey::Pane(pane));
        assert!(matches!(&h.app.ssh.agent_prompt, Some(AgentPrompt::End { pane: p, pid: q, .. }) if (*p, *q) == (pane, pid)), "asks first");
        assert!(h.app.panes.is_terminal(pane), "nothing has ended yet");

        // Another program has the pane by the time it is answered: it is left alone.
        h.pass(|app, ctx| app.end_local_agent(ctx, pane, pid + 1));
        assert!(h.app.panes.is_terminal(pane));

        h.pass(|app, ctx| app.end_local_agent(ctx, pane, pid));
        assert!(!h.app.panes.is_terminal(pane), "its pane is closed");
        assert_eq!(h.app.tabs.len(), tabs);
        let gone = |pid: i32| std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |s| s.contains(") Z "));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !(gone(pid as i32) && gone(child)) {
            assert!(Instant::now() < deadline, "the agent or its command still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether process `pid` ignores SIGHUP (signal 1, the lowest bit of its `SigIgn` mask).
    fn ignores_hangups(pid: i32) -> bool {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let mask = status.lines().find_map(|l| l.strip_prefix("SigIgn:"));
        mask.and_then(|m| u64::from_str_radix(m.trim(), 16).ok()).is_some_and(|m| m & 1 == 1)
    }

    #[test]
    fn quitting_right_after_a_delete_still_ends_a_command_that_ignores_hangups() {
        let dir = crate::app::tests::harness::TempDir::new("delete-quit");
        let mut h = shell_with_agents_pane();
        let (pane, pid, child) = local_claude_running(&mut h, &dir, "nohup setsid sleep 300 >/dev/null 2>&1");
        // Its pid is known from the fork on, which can be before `nohup` has done its work.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ignores_hangups(child) {
            assert!(Instant::now() < deadline, "nohup never took effect");
            std::thread::sleep(Duration::from_millis(5));
        }
        h.pass(|app, ctx| app.end_local_agent(ctx, pane, pid));
        assert!(!nex_host::tree::ended(child as u32), "it ignores the hangup");
        // What `on_exit` ends with (all of it would write the real session file).
        crate::app::App::finish_ending_agents();
        let deadline = Instant::now() + Duration::from_millis(500);
        while !nex_host::tree::ended(child as u32) {
            assert!(Instant::now() < deadline, "nex has quit and it still runs");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn an_agent_that_ended_since_the_last_poll_leaves_its_pane_open() {
        let dir = crate::app::tests::harness::TempDir::new("delete-ended");
        let mut h = shell_with_agents_pane();
        let (pane, pid, child) = local_claude(&mut h, &dir);
        h.app.dismiss_agent(AgentKey::Pane(pane));
        assert!(h.app.ssh.agent_prompt.is_some());
        // It ends with the alert up, and the pane's shell goes on to its next command.
        assert!(nex_host::sys::kill(pid as i32, 9));
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::path::Path::new(&format!("/proc/{pid}")).exists() {
            assert!(Instant::now() < deadline, "the stand-in never ended");
            std::thread::sleep(Duration::from_millis(10));
        }
        nex_host::sys::kill(child, 9);
        let seen = h.app.panes.terminal(pane).unwrap().foreground_job().map(|(pid, _)| pid);
        assert_eq!(seen, Some(pid), "no poll has seen it end");
        h.pass(|app, ctx| app.end_local_agent(ctx, pane, pid));
        assert!(h.app.panes.is_terminal(pane), "the pane is the shell's again");
    }
}

#[test]
fn a_sub_agent_inside_another_and_an_agent_gone_from_its_pane_have_nothing_to_delete() {
    let mut h = shell_with_agents_pane();
    let (lead, sub) = (AgentKey::Pane(1), crate::agents::model::sub_key(AgentKey::Pane(1), "s1"));
    let inside = crate::agents::model::Probe {
        pane: sub,
        source: Source::Sub { lead, id: "s1".into(), pane: None },
        reported: Some(Status::Working),
        ..probe(1, None, AgentKind::CLAUDE, "busy")
    };
    h.app.agents.tracker.update(vec![probe(1, None, AgentKind::CLAUDE, "busy"), inside], Instant::now());
    h.app.dismiss_agent(sub);
    assert!(h.app.ssh.agent_prompt.is_none());
    h.app.dismiss_agent(lead);
    assert!(h.app.ssh.agent_prompt.is_none(), "its pane is at a shell's prompt");
}

#[test]
fn a_started_sub_agent_opens_in_a_focused_tab() {
    let mut h = shell_with_agents_pane();
    let (tabs, before) = (h.app.tabs.len(), h.app.focused_pane());
    let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let parent = remote_key("nex-test.invalid", "3fa91c0e");
    h.pass(|app, ctx| app.show_sub_agent(ctx, Some(&target), parent, "9c04d1aa".into()));
    assert_eq!(h.app.tabs.len(), tabs + 1);
    let pane = h.app.focused_pane().expect("a focused pane");
    assert!(Some(pane) != before && h.app.panes.is_terminal(pane), "the keys go to it");
}
