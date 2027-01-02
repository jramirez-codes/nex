//! The processes a program started, and ending them with it: an agent's commands run in
//! sessions of their own, so a signal to the agent's process group doesn't reach them.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::sys;

/// End program `pid` and everything it started: hang up on it all now (before this returns),
/// then, `grace` later and on a thread of its own, kill what is still there. A program that
/// may quit before that calls [`finish_kills`] as it does.
pub fn end_tree(pid: u32, grace: Duration) {
    KILLS.end_tree(pid, grace);
}

/// Before this process exits: kill what [`end_tree`] hung up on and is still there, without
/// waiting for its grace to be over, only up to `limit` for what is ending by itself.
pub fn finish_kills(limit: Duration) {
    KILLS.finish(limit);
}

static KILLS: Kills = Kills::new();

/// The trees hung up on whose grace isn't over.
struct Kills(Mutex<Pending>);

struct Pending {
    next: u64,
    trees: Vec<(u64, Below)>,
}

impl Kills {
    const fn new() -> Kills {
        Kills(Mutex::new(Pending { next: 0, trees: Vec::new() }))
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn end_tree(&'static self, pid: u32, grace: Duration) {
        if pid == 0 {
            return;
        }
        // Looked up first: once the program ends its children are reparented and can't be found.
        let mut all = Below::of(pid);
        // By pid, not its group: in a pane the group may hold other parts of a shell pipeline.
        all.0.push(Process { pid, started: started(pid) });
        all.signal(libc::SIGHUP);
        let mut pending = self.pending();
        let id = pending.next;
        pending.next += 1;
        pending.trees.push((id, all));
        drop(pending);
        std::thread::spawn(move || {
            std::thread::sleep(grace);
            // Killed under the lock: `finish` must not return, and the process exit, in between.
            let mut pending = self.pending();
            if let Some(i) = pending.trees.iter().position(|(n, _)| *n == id) {
                pending.trees.swap_remove(i).1.kill();
            }
        });
    }

    fn finish(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline && self.pending().trees.iter().any(|(_, t)| t.running()) {
            std::thread::sleep(Duration::from_millis(10));
        }
        for (_, tree) in self.pending().trees.drain(..) {
            tree.kill();
        }
    }
}

/// What a program has running: every process below it, each remembered with when it started, so
/// one whose pid has since gone to another process is never signalled.
pub struct Below(Vec<Process>);

struct Process {
    pid: u32,
    started: Option<u64>,
}

impl Below {
    /// Everything below `pid` (not `pid` itself), but for the nex-host daemon and what is
    /// below it: an agent's `nex-host` command may have just started the daemon, which holds
    /// everyone's agents.
    pub fn of(pid: u32) -> Below {
        let mut found = Vec::new();
        let mut seen = HashSet::from([pid]);
        let mut look = vec![pid];
        while let Some(p) = look.pop() {
            for child in children(p) {
                if found.len() >= 10_000 {
                    return Below(found);
                }
                if !seen.insert(child) || ended(child) || daemon(child) {
                    continue;
                }
                found.push(Process { pid: child, started: started(child) });
                look.push(child);
            }
        }
        Below(found)
    }

    /// What those still running have below them now: with what they started since, which a
    /// signal to the ones remembered doesn't reach. Asked before they are killed, as what they
    /// started can't be found from them afterwards.
    pub fn again(&self) -> Below {
        Below(self.0.iter().filter(|p| p.is_same()).flat_map(|p| Below::of(p.pid).0).collect())
    }

    /// Kill them, and what they started since they were remembered.
    fn kill(&self) {
        let since = self.again();
        self.signal(libc::SIGKILL);
        since.signal(libc::SIGKILL);
    }

    /// Whether any of them still runs.
    fn running(&self) -> bool {
        self.0.iter().any(|p| p.is_same() && !ended(p.pid))
    }

    /// Send `signal` to each of them that is still the process remembered.
    pub fn signal(&self, signal: i32) {
        for p in self.0.iter().filter(|p| p.is_same()) {
            sys::kill(p.pid as i32, signal);
        }
    }
}

impl Process {
    /// Whether its pid is still this process's.
    fn is_same(&self) -> bool {
        self.started.is_some() && started(self.pid) == self.started
    }
}

/// Whether `argv` is the command line of the nex-host daemon.
#[cfg(any(target_os = "linux", test))]
fn is_daemon(argv: &[&str]) -> bool {
    matches!(argv, [program, command, ..]
        if std::path::Path::new(program).file_name().is_some_and(|n| n == "nex-host") && *command == "daemon")
}

/// Whether `pid` is the nex-host daemon.
#[cfg(target_os = "linux")]
fn daemon(pid: u32) -> bool {
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let text = String::from_utf8_lossy(&raw);
    is_daemon(&text.split_terminator('\0').collect::<Vec<_>>())
}

/// Whether `pid` runs `nex-host` at all: its arguments aren't read here, and leaving out its
/// short-lived clients too does no harm.
#[cfg(target_os = "macos")]
fn daemon(pid: u32) -> bool {
    use std::os::unix::ffi::OsStrExt;

    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is valid for the size given, and the call writes at most that many.
    let n = unsafe { libc::proc_pidpath(pid as libc::c_int, buf.as_mut_ptr().cast(), buf.len() as u32) };
    buf.truncate(n.max(0) as usize);
    std::path::Path::new(std::ffi::OsStr::from_bytes(&buf)).file_name().is_some_and(|n| n == "nex-host")
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn daemon(_pid: u32) -> bool {
    false
}

/// When process `pid` started (clock ticks since boot): field 22 of `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn started(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // After `(comm)`, which may hold spaces and parentheses, comes field 3.
    stat[stat.rfind(')')? + 1..].split_whitespace().nth(19)?.parse().ok()
}

/// When process `pid` started (unix µs), from libproc's `proc_pidinfo`.
#[cfg(target_os = "macos")]
fn started(pid: u32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is exactly `size` bytes; the kernel writes at most that many.
    let n = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    // SAFETY: a full-size reply initialised the whole struct (and it started zeroed anyway).
    let info = (n == size).then(|| unsafe { info.assume_init() })?;
    Some(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn started(_pid: u32) -> Option<u64> {
    None
}

/// Whether `pid` has ended and is waiting for its parent to see so (a zombie).
#[cfg(target_os = "linux")]
pub fn ended(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rfind(')').and_then(|i| stat[i + 1..].split_whitespace().next()).is_none_or(|state| state == "Z" || state == "X")
}

#[cfg(not(target_os = "linux"))]
pub fn ended(_pid: u32) -> bool {
    false
}

/// The processes whose parent is `pid`: `/proc/<pid>/task/*/children`, or where the kernel
/// doesn't keep those, every process's parent from `/proc/*/stat`.
#[cfg(target_os = "linux")]
pub fn children(pid: u32) -> Vec<u32> {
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
pub fn children(pid: u32) -> Vec<u32> {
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
pub fn children(_pid: u32) -> Vec<u32> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Command, Stdio};

    use super::*;
    use crate::testing::wait_for;

    const WAIT: Duration = Duration::from_secs(10);

    fn reap(child: &mut Child) -> std::process::ExitStatus {
        wait_for("the program to end", WAIT, || child.try_wait().unwrap().is_some());
        child.wait().unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_child_in_a_session_of_its_own_ends_with_the_tree() {
        let mut sh = Command::new("sh").args(["-c", "setsid sleep 300 & wait"]).spawn().unwrap();
        let mut apart = 0;
        wait_for("a child in a group of its own", WAIT, || {
            let own = Below::of(sh.id()).0.into_iter().find(|p| sys::getpgid(p.pid) == Some(p.pid as i32));
            apart = own.map_or(0, |p| p.pid);
            apart != 0
        });
        end_tree(sh.id(), WAIT);
        assert_eq!(reap(&mut sh).signal(), Some(libc::SIGHUP));
        wait_for("its child to end", WAIT, || ended(apart));
    }

    #[test]
    fn one_ignoring_hangups_is_killed_after_the_grace() {
        let script = "trap '' HUP; sleep 300 & echo ready; wait";
        let mut sh = Command::new("sh").args(["-c", script]).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(sh.stdout.take().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "ready");
        end_tree(sh.id(), Duration::from_millis(100));
        assert_eq!(reap(&mut sh).signal(), Some(libc::SIGKILL));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_one_ignoring_hangups_starts_during_the_grace_is_killed_too() {
        let script = "trap '' HUP; echo ready; sleep 0.3; setsid sleep 300 & echo $!; wait";
        let script = script.replace("sleep 0.3; setsid", "sleep 0.3\nsetsid");
        let mut sh = Command::new("sh").args(["-c", &script]).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(sh.stdout.take().unwrap()).lines();
        assert_eq!(out.next().unwrap().unwrap(), "ready");
        end_tree(sh.id(), Duration::from_millis(1500));
        let late: u32 = out.next().unwrap().unwrap().trim().parse().unwrap();
        assert!(!ended(late), "started after the hangup");
        assert_eq!(reap(&mut sh).signal(), Some(libc::SIGKILL));
        wait_for("what it started to end", WAIT, || ended(late));
    }

    /// With its own [`Kills`]: finishing everyone's would cut the other tests' grace short.
    #[cfg(target_os = "linux")]
    #[test]
    fn quitting_kills_one_ignoring_hangups_without_waiting_for_the_grace() {
        static KILLS: Kills = Kills::new();
        let mut sh = Command::new("sh").args(["-c", "trap '' HUP; echo ready; sleep 300"]).stdout(Stdio::piped()).spawn().unwrap();
        let mut ready = String::new();
        BufReader::new(sh.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        KILLS.end_tree(sh.id(), Duration::from_secs(600));
        KILLS.finish(Duration::from_millis(50));
        assert_eq!(reap(&mut sh).signal(), Some(libc::SIGKILL));
        assert!(KILLS.pending().trees.is_empty());

        // One that ends at the hangup isn't killed, nor waited for longer than it takes.
        let script = "trap 'sleep 0.2; exit 7' HUP; echo ready; while :; do sleep 0.01; done";
        let mut sh = Command::new("sh").args(["-c", script]).stdout(Stdio::piped()).spawn().unwrap();
        let mut ready = String::new();
        BufReader::new(sh.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        KILLS.end_tree(sh.id(), Duration::from_secs(600));
        KILLS.finish(WAIT);
        assert_eq!(reap(&mut sh).code(), Some(7));
    }

    #[test]
    fn a_pid_that_went_to_another_process_is_not_signalled() {
        let mut sleep = Command::new("sleep").arg("300").spawn().unwrap();
        Below(vec![Process { pid: sleep.id(), started: Some(1) }]).signal(libc::SIGKILL);
        std::thread::sleep(Duration::from_millis(200));
        assert!(sleep.try_wait().unwrap().is_none(), "signalled despite another start time");
        sleep.kill().unwrap();
        sleep.wait().unwrap();
    }

    #[test]
    fn the_daemon_is_told_by_its_command_line() {
        assert!(is_daemon(&["/home/u/.nex/bin/nex-host", "daemon"]));
        assert!(!is_daemon(&["nex-host", "send"]));
        assert!(!is_daemon(&["claude", "daemon"]));
        assert!(!is_daemon(&[]));
    }

    #[test]
    fn ending_pid_0_does_nothing() {
        // As a pid to `kill(2)`, 0 would be this process's own group.
        end_tree(0, Duration::ZERO);
    }
}
