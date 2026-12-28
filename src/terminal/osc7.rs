//! The directory a shell reports with OSC 7 (`ESC ] 7 ; file://host/path BEL`).
//!
//! alacritty_terminal ignores OSC 7, so the PTY's output is scanned on its way to the parser.
//! nex reads a local shell's directory from the OS, so this matters for `ssh` sessions: a
//! remote shell that reports its directory lets a split or new tab open in that same place
//! on the remote host (see [`crate::remote::SshTarget::session_command`]).
//!
//! The same scan also spots desktop-notification OSCs (9, 99 and 777), which programs such as
//! Claude Code send when they want the user's attention (see [`Alert`]), and what a program
//! says it's doing (see [`nex_host::program_status`]).
//!
//! Only Unix wraps the PTY with [`ScanPty`]; the scanner itself is platform-neutral (and
//! tested everywhere), so it is unused, not broken, on Windows.
#![cfg_attr(not(unix), allow(dead_code))]

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use nex_host::program_status::{ProgramStatus, osc::OscScanner};

/// A directory reported with OSC 7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The host the shell runs on (empty when the shell left it out).
    pub host: String,
    pub path: String,
}

/// The latest report, shared between the PTY thread and the pane.
pub type Slot = Arc<Mutex<Option<Report>>>;

/// The `nex-host` agent the pane is showing, as `nex-host attach` announces it (see
/// `nex_host::proto::AGENT_TAG`), shared between the PTY thread and the pane.
pub type AgentSlot = Arc<Mutex<Option<String>>>;

/// What the program in the pane has said it's doing (OpenCode does), shared between the PTY
/// thread and the pane.
pub type ProgramSlot = Arc<Mutex<ProgramStatus>>;

/// Raised by the PTY thread when the program sends a notification OSC; the pane takes it on
/// its next frame. Raising it repaints the window even when the pane is hidden.
#[derive(Clone, Default)]
pub struct Alert {
    raised: Arc<AtomicBool>,
    repaint: Arc<OnceLock<egui::Context>>,
}

impl Alert {
    pub fn new(repaint: Arc<OnceLock<egui::Context>>) -> Self {
        Self { raised: Arc::default(), repaint }
    }

    fn raise(&self) {
        self.raised.store(true, Ordering::Relaxed);
        if let Some(ctx) = self.repaint.get() {
            ctx.request_repaint();
        }
    }

    /// Whether a notification came in since the last call.
    pub fn take(&self) -> bool {
        self.raised.swap(false, Ordering::Relaxed)
    }
}

/// Finds OSC 7 reports in a byte stream that may be split anywhere.
#[derive(Default)]
pub struct Scanner {
    oscs: OscScanner,
    found: Found,
}

/// What a [`Scanner`] has found.
#[derive(Default)]
struct Found {
    /// Set when a notification OSC completes; cleared by whoever reads it.
    notified: bool,
    /// Set when `nex-host attach` announces an agent (`Some("")`: it stopped showing one);
    /// taken by whoever reads it.
    agent: Option<String>,
    program: ProgramSlot,
    foreground: Foreground,
}

/// Looks up the terminal's foreground process group, where there is one here.
type Foreground = Option<Box<dyn Fn() -> Option<u32> + Send>>;

impl Scanner {
    /// Scan the next chunk of output; returns the last report it completed, if any.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<Report> {
        let mut report = None;
        let Scanner { oscs, found } = self;
        oscs.feed(bytes, |body| report = found.osc(body).or(report.take()));
        report
    }
}

impl Found {
    /// Take in the body of an OSC; returns the report it is, if it is one.
    fn osc(&mut self, body: &[u8]) -> Option<Report> {
        if is_notification(body) {
            self.notified = true;
            return None;
        }
        if let Some(id) = body.strip_prefix(nex_host::proto::AGENT_TAG.as_bytes()) {
            let id = String::from_utf8_lossy(id);
            // Session ids are short hex; anything else isn't one of ours.
            if id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric()) {
                self.agent = Some(id.into_owned());
            }
            return None;
        }
        if let Some(uri) = body.strip_prefix(b"7;") {
            return parse(&String::from_utf8_lossy(uri));
        }
        if let Ok(mut program) = self.program.lock() {
            program.osc(body, || self.foreground.as_ref()?());
        }
        None
    }
}

/// A desktop notification: OSC 9 (iTerm2), OSC 777 `notify` (urxvt, Ghostty) or OSC 99
/// (kitty). ConEmu's numbered OSC 9 commands (`9;4;…` is a progress bar) and kitty's
/// capability queries are not notifications.
fn is_notification(body: &[u8]) -> bool {
    if let Some(text) = body.strip_prefix(b"9;") {
        let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
        let numbered = digits > 0 && matches!(text.get(digits), None | Some(b';'));
        return !numbered;
    }
    if let Some(rest) = body.strip_prefix(b"99;") {
        let meta = rest.split(|&b| b == b';').next().unwrap_or_default();
        return !meta.windows(3).any(|w| w == b"p=?");
    }
    body.starts_with(b"777;notify;")
}

/// `file://host/path` (or another scheme, such as kitty's `kitty-shell-cwd://`).
fn parse(uri: &str) -> Option<Report> {
    let (host, path) = crate::uri::host_path(uri)?;
    Some(Report { host: host.to_string(), path })
}

/// A reader that passes everything through, stores each OSC 7 report in `slot` and raises
/// `alert` on notifications.
pub struct ScanReader<R> {
    inner: R,
    scanner: Scanner,
    slot: Slot,
    alert: Alert,
    agent: AgentSlot,
}

impl<R> ScanReader<R> {
    pub fn new(inner: R, slot: Slot, alert: Alert, agent: AgentSlot) -> Self {
        ScanReader { inner, scanner: Scanner::default(), slot, alert, agent }
    }

    /// Also store what the program in the terminal says it's doing in `program`.
    #[cfg(unix)]
    fn with_program(mut self, program: ProgramSlot, foreground: Foreground) -> Self {
        self.scanner.found = Found { program, foreground, ..Found::default() };
        self
    }
}

impl<R: Read> Read for ScanReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Some(report) = self.scanner.feed(&buf[..n])
            && let Ok(mut slot) = self.slot.lock()
        {
            *slot = Some(report);
        }
        if std::mem::take(&mut self.scanner.found.notified) {
            self.alert.raise();
        }
        if let Some(id) = self.scanner.found.agent.take()
            && let Ok(mut agent) = self.agent.lock()
        {
            *agent = (!id.is_empty()).then_some(id);
        }
        Ok(n)
    }
}

#[cfg(unix)]
pub use pty::ScanPty;

#[cfg(unix)]
mod pty {
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use alacritty_terminal::event::{OnResize, WindowSize};
    use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
    use polling::{Event, PollMode, Poller};

    use super::{AgentSlot, Alert, ProgramSlot, ScanReader, Slot};

    /// A [`Pty`] whose output is scanned for OSC 7 and notifications. Reads go through a second handle on the
    /// same PTY; registration, writes, resizes and child events go to the [`Pty`] itself.
    pub struct ScanPty {
        pty: Pty,
        reader: ScanReader<File>,
    }

    impl ScanPty {
        pub fn new(mut pty: Pty, slot: Slot, alert: Alert, agent: AgentSlot, program: ProgramSlot) -> io::Result<Self> {
            let file = pty.reader().try_clone()?;
            // Open for as long as the reader, which owns it, is there to ask.
            let fd = file.as_raw_fd();
            let foreground = Box::new(move || nex_host::sys::foreground_group(fd));
            Ok(Self { pty, reader: ScanReader::new(file, slot, alert, agent).with_program(program, Some(foreground)) })
        }
    }

    impl EventedReadWrite for ScanPty {
        type Reader = ScanReader<File>;
        type Writer = File;

        unsafe fn register(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
            // SAFETY: the caller's guarantee carries over; `pty` lives as long as `self`.
            unsafe { self.pty.register(poll, interest, mode) }
        }

        fn reregister(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
            self.pty.reregister(poll, interest, mode)
        }

        fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
            self.pty.deregister(poll)
        }

        fn reader(&mut self) -> &mut Self::Reader {
            &mut self.reader
        }

        fn writer(&mut self) -> &mut File {
            self.pty.writer()
        }
    }

    impl EventedPty for ScanPty {
        fn next_child_event(&mut self) -> Option<ChildEvent> {
            self.pty.next_child_event()
        }
    }

    impl OnResize for ScanPty {
        fn on_resize(&mut self, size: WindowSize) {
            self.pty.on_resize(size)
        }
    }

    /// How long a closed terminal's program gets to finish exiting before [`Pty`]'s own drop
    /// takes over.
    const HANGUP_GRACE: Duration = Duration::from_secs(1);

    impl Drop for ScanPty {
        /// [`Pty`]'s drop hangs the program up, then waits for it with the PTY still open and
        /// nothing reading it. A program that exits with output still queued for the terminal
        /// can't finish exiting until that output is read (macOS drains a terminal on its last
        /// close), so the wait never ended: every closed pane kept its PTY, its event-loop
        /// thread and a half-exited `login`. Hang it up here and read what it leaves until its
        /// side of the PTY closes, so the wait that follows is over at once.
        fn drop(&mut self) {
            // SAFETY: plain syscalls on our own child's pid and our own PTY's descriptor.
            unsafe { libc::kill(self.pty.child().id() as libc::pid_t, libc::SIGHUP) };
            let fd = self.pty.file().as_raw_fd();
            let deadline = Instant::now() + HANGUP_GRACE;
            let mut buf = [0u8; 4096];
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                let ms = left.as_millis().clamp(1, i32::MAX as u128) as libc::c_int;
                // SAFETY: one valid pollfd; `buf` outlives the read.
                if unsafe { libc::poll(&mut pfd, 1, ms) } <= 0 {
                    continue;
                }
                let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                // 0 or EIO: every process holding the other side has closed it.
                if n == 0 || (n < 0 && !matches!(io::Error::last_os_error().kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock)) {
                    break;
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::mpsc;

        use alacritty_terminal::tty::{self, Options, Shell};

        use super::*;
        use crate::terminal::osc7::Alert;

        /// A program that exits (on the hangup) with output nobody has read: dropping its PTY
        /// used to wait for it forever.
        #[test]
        fn dropping_a_pty_with_unread_output_ends_its_program() {
            let script = "head -c 100000 /dev/zero | tr '\\0' x; exec sleep 600";
            let options = Options { shell: Some(Shell::new("/bin/sh".into(), vec!["-c".into(), script.into()])), ..Options::default() };
            let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
            let pty = tty::new(&options, size, 0).unwrap();
            let pid = pty.child().id();
            let scan = ScanPty::new(pty, Default::default(), Alert::new(Default::default()), Default::default(), Default::default()).unwrap();
            std::thread::sleep(Duration::from_millis(500));
            let (done, dropped) = mpsc::channel();
            std::thread::spawn(move || {
                drop(scan);
                let _ = done.send(());
            });
            assert!(dropped.recv_timeout(Duration::from_secs(10)).is_ok(), "dropping the PTY hung (pid {pid})");
        }
    }
}

/// The directory in a title like `user@host: ~/src` (what Debian and Ubuntu's bash sets for
/// xterm-style terminals) or `user@host:~/src` (oh-my-zsh's), for remote shells that don't
/// send OSC 7.
pub fn title_dir(title: &str) -> Option<&str> {
    // Ubuntu's bash puts a space after the colon; oh-my-zsh (`%n@%m:%~`) doesn't.
    let (who, dir) = title.split_once(':')?;
    let (user, host) = who.split_once('@')?;
    let word = |s: &str| !s.is_empty() && !s.contains(char::is_whitespace);
    let dir = dir.strip_prefix(' ').unwrap_or(dir).trim_end();
    (word(user) && word(host) && (dir.starts_with('/') || dir == "~" || dir.starts_with("~/"))).then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uri::percent_decode;

    fn report(host: &str, path: &str) -> Option<Report> {
        Some(Report { host: host.into(), path: path.into() })
    }

    #[test]
    fn finds_bel_and_st_terminated_reports() {
        let mut s = Scanner::default();
        assert_eq!(s.feed(b"hi\x1b]7;file://box/home/me\x07$ "), report("box", "/home/me"));
        assert_eq!(s.feed(b"\x1b]7;file://box/tmp\x1b\\"), report("box", "/tmp"));
        assert_eq!(s.feed(b"\x1b]7;file:///srv\x07"), report("", "/srv"));
    }

    #[test]
    fn report_split_across_reads() {
        let mut s = Scanner::default();
        let whole = b"\x1b[0m\x1b]7;file://box/a%20b\x1b\\";
        for split in 0..whole.len() {
            let mut s2 = Scanner::default();
            let first = s2.feed(&whole[..split]);
            let second = s2.feed(&whole[split..]);
            assert_eq!(first.or(second), report("box", "/a b"), "split at {split}");
        }
        assert_eq!(s.feed(b"\x1b]7;fi"), None);
        assert_eq!(s.feed(b"le://h/x\x07"), report("h", "/x"));
    }

    #[test]
    fn ignores_other_oscs_and_overlong_ones() {
        let mut s = Scanner::default();
        assert_eq!(s.feed(b"\x1b]0;title\x07\x1b]8;;http://x/\x1b\\"), None);
        let mut long = b"\x1b]7;file://h/".to_vec();
        long.extend(std::iter::repeat_n(b'a', 10_000));
        long.extend(b"\x07\x1b]7;file://h/ok\x07");
        assert_eq!(s.feed(&long), report("h", "/ok"));
    }

    #[test]
    fn last_report_in_a_chunk_wins() {
        let mut s = Scanner::default();
        assert_eq!(s.feed(b"\x1b]7;file://h/a\x07\x1b]7;file://h/b\x07"), report("h", "/b"));
    }

    fn notifies(chunks: &[&[u8]]) -> bool {
        let mut s = Scanner::default();
        for c in chunks {
            s.feed(c);
        }
        s.found.notified
    }

    #[test]
    fn finds_notifications() {
        assert!(notifies(&[b"\x1b]9;Claude needs your permission\x07"]));
        assert!(notifies(&[b"\x1b]9;1 file changed\x1b\\"]));
        assert!(notifies(&[b"\x1b]777;notify;Claude Code;Waiting for input\x07"]));
        assert!(notifies(&[b"\x1b]99;i=1:d=0;Hello\x1b\\"]));
        assert!(notifies(&[b"\x1b]99;;hi\x07"]));
        assert!(notifies(&[b"out\x1b]9;he", b"llo\x07more"]));
    }

    #[test]
    fn ignores_non_notifications() {
        assert!(!notifies(&[b"\x1b]9;4;1;50\x07"])); // ConEmu progress
        assert!(!notifies(&[b"\x1b]9;4\x07"]));
        assert!(!notifies(&[b"\x1b]99;i=x:p=?;\x1b\\"])); // kitty capability query
        assert!(!notifies(&[b"\x1b]777;preexec\x07"]));
        assert!(!notifies(&[b"\x1b]0;title\x07\x1b]7;file://h/x\x07\x07"]));
    }

    #[test]
    fn notifications_leave_osc7_alone() {
        let mut s = Scanner::default();
        assert_eq!(s.feed(b"\x1b]7;file://h/a\x07\x1b]9;hi\x07"), report("h", "/a"));
        assert!(s.found.notified);
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/a%20b/%e2%82%ac"), "/a b/€");
        assert_eq!(percent_decode("/50%"), "/50%");
        assert_eq!(percent_decode("/%zz"), "/%zz");
    }

    #[test]
    fn titles() {
        assert_eq!(title_dir("me@devbox: ~/src/nex"), Some("~/src/nex"));
        assert_eq!(title_dir("me@devbox: /var/log"), Some("/var/log"));
        assert_eq!(title_dir("me@devbox: ~"), Some("~"));
        assert_eq!(title_dir("vim: notes.md"), None);
        assert_eq!(title_dir("me@devbox: notes"), None);
        assert_eq!(title_dir("a b@devbox: /x"), None);
        // oh-my-zsh's title.
        assert_eq!(title_dir("me@devbox:~/src/nex"), Some("~/src/nex"));
        assert_eq!(title_dir("me@devbox:/srv/app"), Some("/srv/app"));
        assert_eq!(title_dir("me@devbox:notes"), None);
    }
}
