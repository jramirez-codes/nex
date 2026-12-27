//! Putting idle agents to sleep, to save memory (an idle `claude` holds about 200 MB), and
//! waking them when they're wanted.
//!
//! On every idle tick (`check`), an agent goes to sleep once it has been, for
//! `$NEX_HOST_SLEEP_AFTER` (default 10 minutes, `0` never), all of:
//! - **of a CLI that can resume a conversation** (`AgentCli::resume_all`: Claude Code), with
//!   every setting on its command line (one with a flag resuming would drop, such as one
//!   added since, never sleeps, so it can't wake with fewer restrictions); never a plain
//!   shell or a pipeline;
//! - **idle**, as its status says;
//! - **detached**: no pane on it;
//! - **without work running**: no process it started outside its own process group (see
//!   [`working`]).
//!
//! Going to sleep (`Agent::doze`) records its conversation id and the command that resumes
//! it, then ends its program (SIGTERM, then SIGKILL). The agent itself stays, with its id,
//! name, parent, role, folder and last screen: it's listed as `sleeping`, it isn't exited, so
//! the tree, `@parent` / `@children` and pipelines still find it, and it still ends with its
//! parent. Attaching a pane to it, or a message for it ([`rouse`]), wakes it
//! (`Agent::wake`); `read` shows its last screen without waking it.
//!
//! A daemon with sleeping agents counts as busy for retiring (`retire.rs`): agents live in the
//! daemon's memory only, so a newer daemon couldn't wake them.
//!
//! One put to sleep while stopped by a usage limit is woken once that resets, and told to
//! continue (`limit.rs`). The transcript is read again just before that's typed: Claude Code
//! has a timer of its own that continues a limited conversation within about two minutes of
//! the reset while its process is alive; whichever comes first, the other then finds the
//! conversation has moved on.

mod limit;

pub(super) use limit::Continuer;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nex_host::clis;
use nex_host::proto::{self, Status};
use nex_host::sys;

use crate::daemon::agent::Agent;
use crate::daemon::log;
use crate::daemon::state::State;
use crate::util::now_ms;

/// How long an agent is idle before it sleeps, unless `$NEX_HOST_SLEEP_AFTER` says.
const SLEEP_AFTER: Duration = Duration::from_secs(10 * 60);

/// [`SLEEP_AFTER`], or `$NEX_HOST_SLEEP_AFTER` (`0`: never).
pub(super) fn after() -> Duration {
    match std::env::var("NEX_HOST_SLEEP_AFTER") {
        Ok(s) => crate::util::parse_duration(&s).unwrap_or_else(|| {
            log(&format!("NEX_HOST_SLEEP_AFTER={s}? (seconds, or 30s, 10m, 1h): sleeping after {}m", SLEEP_AFTER.as_secs() / 60));
            SLEEP_AFTER
        }),
        Err(_) => SLEEP_AFTER,
    }
}

/// Whether `a` is ever put to sleep: it runs a CLI that can resume its conversation with
/// every setting it was started with (`AgentCli::resume_all`). Its command line must be the
/// CLI's own (not a wrapper of that kind), with no flag resuming would drop.
fn may_sleep(a: &Agent) -> bool {
    a.kind != proto::SHELL_KIND
        && a.kind != proto::PIPELINE_KIND
        && clis::by_kind(&a.kind).is_some_and(|c| c.program_len(&a.argv).is_some() && c.resume_all(&a.argv, None).is_some())
}

/// Put to sleep the agents that have been quiet for `after` (zero: none). Runs on the
/// daemon's idle tick.
pub(super) fn check(state: &State, after: Duration) {
    if after.is_zero() {
        return;
    }
    let now = now_ms();
    // One just woken to continue after a usage limit mustn't sleep again before it's told to.
    let woken = |a: &Agent| a.held().is_some_and(|h| h.woken);
    for a in state.agents_where(|a| may_sleep(a) && !a.exited() && !a.resting() && !woken(a)) {
        let s = a.session(now);
        // Back to idle after waking: messages needn't wait any more.
        a.settling(&s, now);
        let quiet = s.status == Status::Idle && !s.attached && !working(a.pid());
        if !quiet {
            a.idle_since.store(0, Ordering::Relaxed);
            continue;
        }
        let since = a.idle_since.load(Ordering::Relaxed);
        if since == 0 {
            a.idle_since.store(now, Ordering::Relaxed);
        } else if now.saturating_sub(since) >= u64::try_from(after.as_millis()).unwrap_or(u64::MAX)
            && let Some(rest) = a.rest(now)
        {
            // Read only now that it's really about to sleep: a limit it's stopped on is one
            // to continue it after.
            let id = rest.session_id.clone();
            let limit = id.as_deref().and_then(|id| a.look_at_limit(id, now));
            if a.doze(rest) {
                a.hold(id.as_deref(), limit);
            }
        }
    }
}

/// Wake `a` in the background, if it's asleep and nobody is waking it already.
pub(super) fn rouse(a: &Arc<Agent>) {
    if !a.resting() || a.rousing.swap(true, Ordering::Relaxed) {
        return;
    }
    let a = a.clone();
    std::thread::spawn(move || {
        if let Err(e) = a.wake() {
            log(&format!("waking {} ({}): {e}", a.name, a.id));
        }
        a.rousing.store(false, Ordering::Relaxed);
    });
}

/// Whether the agent whose program is `pid` has work running: a process it started (or one
/// of those started) that is in a process group other than its own.
///
/// The rule that tells work from the CLI's own helpers: Claude Code starts every Bash tool
/// command (a foreground one, `run_in_background`, a Monitor, and so a dev server or watcher
/// started from one) in a session, and so a process group, of its own, while the helpers it
/// keeps for itself (MCP servers) stay in its group. So processes in the agent's group are
/// looked through (an MCP server's own children are its business), and anything outside it
/// is work. A process that has left the tree (a daemon that double-forked) isn't seen, and one
/// that has ended but not been waited for yet (a zombie) doesn't count.
pub(super) fn working(pid: u32) -> bool {
    let Some(group) = sys::getpgid(pid) else { return false };
    let mut look = vec![pid];
    let mut seen = 0;
    while let Some(p) = look.pop() {
        for child in children(p).into_iter().filter(|&c| !ended(c)) {
            // On macOS a process in another session can't be asked: that's work too.
            if sys::getpgid(child) != Some(group) {
                return true;
            }
            look.push(child);
        }
        seen += 1;
        if seen > 10_000 {
            break;
        }
    }
    false
}

/// Whether `pid` has ended and is waiting for its parent to see so (a zombie).
#[cfg(target_os = "linux")]
fn ended(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rfind(')').and_then(|i| stat[i + 1..].split_whitespace().next()).is_none_or(|state| state == "Z" || state == "X")
}

#[cfg(not(target_os = "linux"))]
fn ended(_pid: u32) -> bool {
    false
}

/// The processes whose parent is `pid`: `/proc/<pid>/task/*/children`, or where the kernel
/// doesn't keep those, every process's parent from `/proc/*/stat`.
#[cfg(target_os = "linux")]
fn children(pid: u32) -> Vec<u32> {
    let words = |text: &str| text.split_whitespace().filter_map(|w| w.parse().ok()).collect::<Vec<u32>>();
    if let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) {
        let mut out = Vec::new();
        let mut any = false;
        for task in tasks.flatten() {
            if let Ok(text) = std::fs::read_to_string(task.path().join("children")) {
                any = true;
                out.extend(words(&text));
            }
        }
        if any {
            return out;
        }
    }
    let Ok(all) = std::fs::read_dir("/proc") else { return Vec::new() };
    all.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|&p| {
            let stat = std::fs::read_to_string(format!("/proc/{p}/stat")).unwrap_or_default();
            // After `(comm)`: state, then the parent's pid.
            stat.rfind(')').and_then(|i| stat[i + 1..].split_whitespace().nth(1)?.parse::<u32>().ok()) == Some(pid)
        })
        .collect()
}

/// The processes whose parent is `pid`, from libproc's `proc_listpids`.
#[cfg(target_os = "macos")]
fn children(pid: u32) -> Vec<u32> {
    unsafe extern "C" {
        fn proc_listpids(kind: u32, typeinfo: u32, buffer: *mut libc::c_void, size: libc::c_int) -> libc::c_int;
    }
    const PROC_PPID_ONLY: u32 = 6;
    let mut buf = vec![0 as libc::pid_t; 4096];
    let size = (buf.len() * size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: `buf` is valid for `size` bytes, and the call writes at most that many.
    let n = unsafe { proc_listpids(PROC_PPID_ONLY, pid, buf.as_mut_ptr().cast(), size) };
    buf.truncate(n.max(0) as usize / size_of::<libc::pid_t>());
    buf.into_iter().filter(|&p| p > 0).map(|p| p as u32).collect()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn children(_pid: u32) -> Vec<u32> {
    Vec::new()
}

#[cfg(test)]
mod tests;
