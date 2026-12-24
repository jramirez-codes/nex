//! Whether something a local shell started reads its terminal beside it, in the shell's own
//! process group: an `ssh` run by a startup file, say, which leaves the shell looking as if
//! it were at its prompt while another prompt is on the screen.

/// Linux: a process of `shell`'s group whose input is the terminal. A helper a prompt keeps
/// running (`gitstatusd`) reads a pipe, and doesn't count.
#[cfg(target_os = "linux")]
pub(super) fn held(shell: u32) -> bool {
    use std::io::ErrorKind;

    let link = |pid: u32, fd: &str| std::fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok();
    let cmdline = |pid: u32| std::fs::read(format!("/proc/{pid}/cmdline")).ok();
    // The shell's terminal. Not just its input, which a redirection can have elsewhere.
    let is_tty = |to: &std::path::PathBuf| to.starts_with("/dev/pts");
    let Some(tty) = ["0", "1", "2"].iter().find_map(|fd| link(shell, fd).filter(is_tty)) else { return true };
    let own = cmdline(shell);
    let Ok(processes) = std::fs::read_dir("/proc") else { return true };
    processes.flatten().filter_map(|p| p.file_name().to_str()?.parse::<u32>().ok()).any(|pid| {
        // A fork of the shell itself (an async prompt) has its command line.
        if pid == shell || group(pid) != Some(shell) || cmdline(pid) == own {
            return false;
        }
        match std::fs::read_dir(format!("/proc/{pid}/fd")) {
            Ok(fds) => fds.flatten().any(|fd| {
                let Some(name) = fd.file_name().to_str().map(str::to_string) else { return false };
                link(pid, &name).is_some_and(|to| to.as_os_str() == "/dev/tty" || (name == "0" && to == tty))
            }),
            // Not ours to look at (`ssh`, `sudo`): it may well be reading.
            Err(e) => e.kind() != ErrorKind::NotFound,
        }
    })
}

/// The process group of a running process.
#[cfg(target_os = "linux")]
fn group(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Fields after the `(comm)` part: state ppid pgrp ...
    let mut fields = stat[stat.rfind(')')? + 1..].split_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    fields.nth(1)?.parse().ok()
}

/// macOS doesn't say what a process reads, so a child in the shell's group counts by name.
/// `child` is the pty's: `login`, or the shell itself.
#[cfg(target_os = "macos")]
pub(super) fn held(child: u32) -> bool {
    // Where the shell or its group can't be told, something may be reading.
    let Some((shell, info)) = shell_of(child).and_then(|shell| Some((shell, bsd_info(shell)?))) else { return true };
    children(shell).into_iter().any(|pid| child_holds(pid, info.pbi_pgid))
}

/// The shell behind pty child `child`. Where it was started through `login`, which the kernel
/// won't describe (it runs as root), that is `login`'s child: as `platform`'s process read
/// finds it.
#[cfg(target_os = "macos")]
pub(super) fn shell_of(child: u32) -> Option<u32> {
    if bsd_info(child).is_some() {
        return Some(child);
    }
    children(child).first().map(|&pid| pid as u32)
}

#[cfg(target_os = "macos")]
fn children(pid: u32) -> Vec<libc::c_int> {
    let mut pids = [0 as libc::c_int; 64];
    let size = size_of_val(&pids) as libc::c_int;
    // SAFETY: the buffer is valid for `size` bytes; the call returns how many pids it wrote.
    let n = unsafe { libc::proc_listchildpids(pid as libc::c_int, pids.as_mut_ptr().cast(), size) };
    pids.iter().take(n.max(0) as usize).copied().filter(|&pid| pid > 0).collect()
}

/// What the kernel says of process `pid`, if it will.
#[cfg(target_os = "macos")]
fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is exactly `size` bytes; the kernel writes at most that many.
    let n = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    // SAFETY: a full-size reply initialised the whole struct (and it started zeroed anyway).
    (n == size).then(|| unsafe { info.assume_init() })
}

#[cfg(target_os = "macos")]
fn child_holds(pid: libc::c_int, group: u32) -> bool {
    const HOLDERS: &[&str] = &["ssh", "mosh", "mosh-client", "tmux", "screen", "su", "sudo", "login", "docker", "podman", "kubectl"];

    let Some(info) = bsd_info(pid as u32) else {
        // One that has just ended doesn't count; another user's (`su`, `sudo`), which the
        // kernel won't describe, does.
        return std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
    };
    let name: Vec<u8> = info.pbi_comm.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    // (A shell isn't one: at a prompt it has a group of its own, and one in this group is a
    // fork that an async prompt keeps.)
    info.pbi_pgid == group && HOLDERS.iter().any(|held| held.as_bytes() == name)
}

/// Where no shell runs on this machine that code could be sent to.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn held(_shell: u32) -> bool {
    false
}
