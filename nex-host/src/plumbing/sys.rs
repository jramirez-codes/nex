//! The raw system calls nex-host makes in more than one place, each behind one safe
//! function: a terminal's size and modes, a non-blocking file lock, signals to a process or
//! its group, and a process's or a terminal's foreground group.
//!
//! What's left `unsafe` elsewhere (the pty, `pre_exec`, peer credentials, macOS's process
//! listings) is used in one place only, and says why it's sound beside it.

use std::fs::File;
use std::os::fd::{AsRawFd, RawFd};

/// The size of the terminal on `fd`, columns by rows; `None` when `fd` isn't a terminal or
/// it reports no size (either of them 0).
pub fn terminal_size(fd: RawFd) -> Option<(u16, u16)> {
    // SAFETY: an all-zero `winsize` is a valid value of a plain C struct.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes one `winsize` through the pointer, which points at `ws`. A
    // bad `fd` only makes it fail.
    let r = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ as _, &mut ws) };
    (r == 0 && ws.ws_col > 0 && ws.ws_row > 0).then_some((ws.ws_col, ws.ws_row))
}

/// The size, columns by rows, an agent's terminal gets when nobody says.
pub const DEFAULT_TERMINAL_SIZE: (u16, u16) = (120, 40);

/// Take an exclusive lock on `file` without waiting: `true` when it's now held (until the
/// file is closed), `false` when someone else holds it.
pub fn try_lock(file: &File) -> bool {
    // SAFETY: flock only takes a file descriptor, which `file` keeps open for the call.
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// The terminal modes of `fd`; `None` when it isn't a terminal.
pub fn termios(fd: RawFd) -> Option<libc::termios> {
    // SAFETY: an all-zero `termios` is a valid value of a plain C struct.
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: tcgetattr writes one `termios` through the pointer, which points at `t`.
    (unsafe { libc::tcgetattr(fd, &mut t) } == 0).then_some(t)
}

/// Set the terminal modes of `fd` to `t`, now: `true` when it took.
pub fn set_termios(fd: RawFd, t: &libc::termios) -> bool {
    // SAFETY: tcsetattr only reads the `termios` the reference points at.
    unsafe { libc::tcsetattr(fd, libc::TCSANOW, t) == 0 }
}

/// `t` changed to raw mode (no echo, no line editing, no signals from keys), as
/// `cfmakeraw` does.
pub fn make_raw(t: &mut libc::termios) {
    // SAFETY: cfmakeraw only changes the fields of the `termios` it's given, a valid one.
    unsafe { libc::cfmakeraw(t) };
}

/// Send `signal` to process `pid`: `true` when it was sent. `pid` must be a process (more
/// than 0): 0 and negative numbers, which mean whole groups to `kill(2)`, send nothing.
pub fn kill(pid: i32, signal: i32) -> bool {
    // SAFETY: kill takes no pointers; `pid > 0` names one process, never a group.
    pid > 0 && unsafe { libc::kill(pid, signal) } == 0
}

/// Send `signal` to every process in group `pgid`: `true` when it was sent. `pgid` must be
/// more than 0 (0 would be this process's own group): otherwise nothing is sent.
pub fn kill_group(pgid: i32, signal: i32) -> bool {
    // SAFETY: kill takes no pointers; `-pgid` with `pgid > 0` names exactly that group.
    pgid > 0 && unsafe { libc::kill(-pgid, signal) } == 0
}

/// The process group of process `pid`; `None` when there's no such process (or it can't be
/// asked, as on macOS for one in another session).
pub fn getpgid(pid: u32) -> Option<i32> {
    let pid = libc::pid_t::try_from(pid).ok()?;
    // SAFETY: getpgid takes no pointers; for a process that isn't there it fails.
    let group = unsafe { libc::getpgid(pid) };
    (group >= 0).then_some(group)
}

/// The foreground process group of the terminal whose pty master (or terminal) `fd` is;
/// `None` when it has none.
pub fn foreground_group(fd: RawFd) -> Option<u32> {
    // SAFETY: tcgetpgrp takes no pointers; a bad `fd` only makes it fail.
    let group = unsafe { libc::tcgetpgrp(fd) };
    u32::try_from(group).ok().filter(|&g| g != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_locked_once() {
        let dir = crate::testing::tmp("sys-lock");
        let path = dir.join("lock");
        let a = File::create(&path).unwrap();
        let b = File::options().write(true).open(&path).unwrap();
        assert!(try_lock(&a));
        assert!(!try_lock(&b), "the second open file can't take it");
        drop(a);
        assert!(try_lock(&b), "closing the first lets go");
    }

    #[test]
    fn group_and_signals_need_a_real_process() {
        let me = std::process::id();
        assert!(getpgid(me).is_some());
        assert_eq!(getpgid(u32::MAX), None);
        assert!(kill(me as i32, 0), "signal 0 only checks that it's there");
        assert!(!kill(0, 0), "0 isn't a process");
        assert!(!kill(-1, 0), "nor is a group");
        assert!(!kill_group(0, 0), "0 isn't a group");
        assert!(kill_group(getpgid(me).unwrap(), 0));
    }

    #[test]
    fn a_pipe_is_no_terminal() {
        let (r, _w) = std::io::pipe().unwrap();
        assert_eq!(terminal_size(r.as_raw_fd()), None);
        assert!(termios(r.as_raw_fd()).is_none());
    }
}
