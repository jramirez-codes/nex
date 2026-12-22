//! Following a transcript file as it grows, and keeping the tab on screen afterwards.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::clis::Cli;

use super::printer::{DIM, RESET, cut};
use super::{READ_ONLY, Renderer, finished_line};

/// How often [`follow`] looks for more.
const POLL: Duration = Duration::from_millis(300);

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// A transcript file, read as it grows. A poll that finds nothing new reads nothing.
pub struct Follower {
    path: PathBuf,
    offset: u64,
    /// The end of a line not yet written in full.
    partial: Vec<u8>,
    renderer: Option<Renderer>,
    meta_seen: Option<SystemTime>,
    meta_finished: bool,
}

impl Follower {
    pub fn new(path: PathBuf) -> Follower {
        Follower { path, offset: 0, partial: Vec::new(), renderer: None, meta_seen: None, meta_finished: false }
    }

    /// What its tab is called, as its CLI reads it from the file (`None` until it says).
    pub fn title(&self) -> Option<String> {
        self.cli()?.transcript_title(&self.path)
    }

    /// Whose file it is: known once its first line is (see [`crate::clis::of_transcript`]).
    fn cli(&self) -> Option<Cli> {
        if let Some(r) = &self.renderer {
            return Some(r.cli());
        }
        let first = crate::util::read_first_line(&self.path, 256 * 1024)?;
        (!first.trim().is_empty()).then(|| crate::clis::of_transcript(&first))
    }

    /// The lines added since last time, rendered (complete lines only).
    pub fn poll(&mut self) -> Vec<String> {
        let Ok(mut f) = std::fs::File::open(&self.path) else { return Vec::new() };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.offset {
            // Rewritten from the start: read it again.
            self.offset = 0;
            self.partial.clear();
        }
        if len == self.offset {
            return Vec::new();
        }
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let old = self.partial.len();
        let Ok(n) = (&mut f).take(len - self.offset).read_to_end(&mut self.partial) else {
            // What it read before failing is read again next time, from `offset`.
            self.partial.truncate(old);
            return Vec::new();
        };
        self.offset += n as u64;
        // The old part of `partial` has no newline: only the new bytes need a scan.
        let Some(end) = self.partial[old..].iter().rposition(|&b| b == b'\n').map(|i| i + old) else { return Vec::new() };
        let text = String::from_utf8_lossy(&self.partial[..=end]);
        let renderer = &mut self.renderer;
        let mut out = Vec::new();
        for line in text.lines() {
            let r = renderer.get_or_insert_with(|| Renderer::new(crate::clis::of_transcript(line)));
            out.extend(r.line(line));
        }
        drop(text);
        self.partial.drain(..=end);
        out
    }

    /// Whether the sub-agent has finished: the file said so, or the file its CLI keeps
    /// beside it does ([`AgentCli::finish_file`](crate::clis::AgentCli::finish_file)). Until
    /// the file has a line, it's taken for Claude Code's.
    pub fn finished(&mut self) -> bool {
        if self.renderer.as_ref().is_some_and(Renderer::finished) {
            return true;
        }
        let cli = self.cli().unwrap_or(crate::clis::CLAUDE);
        let Some(file) = cli.finish_file(&self.path) else { return false };
        let m = mtime(&file);
        if m.is_some() && m != self.meta_seen {
            self.meta_seen = m;
            self.meta_finished = cli.finished_in(&file);
        }
        self.meta_finished
    }
}

/// Print `path`'s transcript to `out` and follow it until the sub-agent finishes (or
/// `stop()` says to), titling the terminal `title` (else what the file says). Then the
/// finished line; the caller keeps the output on screen.
pub fn follow(path: &Path, title: Option<&str>, out: &mut impl Write, stop: impl Fn() -> bool) -> io::Result<()> {
    let mut f = Follower::new(path.to_path_buf());
    let name = title.map(str::to_string).or_else(|| f.title()).unwrap_or_else(|| "Sub-agent".into());
    // The title, the cursor hidden (nothing is typed here), and the read-only line.
    write!(out, "\x1b]2;{}\x07\x1b[?25l{DIM}{READ_ONLY}{RESET}\n\n", cut(&name, 120))?;
    out.flush()?;
    loop {
        // Checked before reading, so lines written just before it finished still print.
        let done = f.finished();
        let lines = f.poll();
        for l in &lines {
            writeln!(out, "{l}")?;
        }
        if !lines.is_empty() {
            out.flush()?;
        }
        // A CLI may say so in the file itself: known only once it's read.
        if done || f.renderer.as_ref().is_some_and(Renderer::finished) {
            writeln!(out, "\n{}", finished_line())?;
            return out.flush();
        }
        if stop() {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
}

/// Keep the tab's output on screen until the terminal goes away: what's typed is read and
/// dropped, without echo (unix).
pub fn hold() {
    #[cfg(unix)]
    quiet_stdin();
    let mut buf = [0u8; 1024];
    let mut stdin = io::stdin().lock();
    while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
}

/// Turn off echo and line editing on the terminal, so typing doesn't look like input.
#[cfg(unix)]
pub fn quiet_stdin() {
    if let Some(mut t) = crate::sys::termios(0) {
        t.c_lflag &= !(libc::ECHO | libc::ICANON);
        crate::sys::set_termios(0, &t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::transcript::testing::strip;

    const TASK: &str = r#"{"parentUuid":null,"isSidechain":true,"agentId":"a1","type":"user","message":{"role":"user","content":"Map the view code\nand report back"},"uuid":"u1"}"#;
    const TEXT: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Looking at view.rs first."}]}}"#;
    const CALL: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"grep -n fn src/agents/view.rs\nsecond line","description":"Find functions"}}]}}"#;

    fn tmp(name: &str) -> PathBuf {
        crate::testing::tmp(&format!("transcript-{name}"))
    }

    #[test]
    fn following_prints_what_is_added_and_stops_once_finished() {
        let dir = tmp("follow");
        let path = dir.join("agent-a1.jsonl");
        let meta = dir.join("agent-a1.meta.json");
        std::fs::write(&meta, r#"{"agentType":"Explore","description":"Map the view code"}"#).unwrap();
        // Half a line: not printed until it's whole.
        std::fs::write(&path, format!("{TASK}\n{}", &TEXT[..20])).unwrap();
        let mut f = Follower::new(path.clone());
        assert_eq!(f.title().as_deref(), Some("Map the view code"));
        assert_eq!(strip(&f.poll()).len(), 3);
        assert!(!f.finished());
        let mut whole = std::fs::read_to_string(&path).unwrap();
        whole.push_str(&TEXT[20..]);
        whole.push_str("\ngarbage\n");
        std::fs::write(&path, &whole).unwrap();
        assert_eq!(strip(&f.poll()), ["", "\u{25cf} Looking at view.rs first."]);

        // It finishes: the rest is printed, then the finished line, and `follow` returns.
        whole.push_str(CALL);
        whole.push('\n');
        std::fs::write(&path, &whole).unwrap();
        std::fs::write(&meta, r#"{"agentType":"Explore","description":"Map the view code","finished":true}"#).unwrap();
        let mut out = Vec::new();
        follow(&path, None, &mut out, || panic!("it finished: no waiting")).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b]2;Map the view code\x07"), "titled with its description");
        assert!(text.contains(READ_ONLY));
        assert!(text.contains("Bash"), "the last call made it");
        assert!(strip(&[text.clone()])[0].trim_end().ends_with("close the tab when you're done"), "{text}");
        assert!(text.contains("Finished"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn following_waits_while_it_works() {
        let dir = tmp("wait");
        let path = dir.join("agent-a2.jsonl");
        std::fs::write(&path, format!("{TASK}\n")).unwrap();
        std::fs::write(dir.join("agent-a2.meta.json"), r#"{"description":"Plan"}"#).unwrap();
        let polls = std::cell::Cell::new(0);
        let mut out = Vec::new();
        follow(&path, Some("Given"), &mut out, || {
            polls.set(polls.get() + 1);
            polls.get() > 2
        })
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b]2;Given\x07") && text.contains("Map the view code"));
        assert!(!text.contains("Finished"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_all(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    fn append(path: &Path, text: &str) {
        use std::io::Write as _;
        std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn a_poll_with_nothing_new_returns_nothing_and_stays_put() {
        let dir = tmp("idle");
        let path = dir.join("agent-i1.jsonl");
        write_all(&path, &format!("{TASK}\n"));
        let mut f = Follower::new(path.clone());
        assert_eq!(strip(&f.poll()).len(), 3);
        let offset = f.offset;
        assert!(f.poll().is_empty());
        assert_eq!(f.offset, offset);
        append(&path, &format!("{TEXT}\n"));
        assert_eq!(strip(&f.poll()), ["", "\u{25cf} Looking at view.rs first."]);
        assert!(f.poll().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_written_in_two_pieces_comes_out_once_whole() {
        let dir = tmp("pieces");
        let path = dir.join("agent-p1.jsonl");
        write_all(&path, &format!("{TASK}\n{}", &TEXT[..30]));
        let mut f = Follower::new(path.clone());
        assert_eq!(strip(&f.poll()).len(), 3);
        assert_eq!(f.partial, TEXT.as_bytes()[..30]);
        append(&path, &format!("{}\n", &TEXT[30..]));
        assert_eq!(strip(&f.poll()), ["", "\u{25cf} Looking at view.rs first."]);
        assert!(f.partial.is_empty());
        assert!(f.poll().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_read_buffer_is_kept_between_polls() {
        let dir = tmp("buffer");
        let path = dir.join("agent-b1.jsonl");
        write_all(&path, &format!("{TASK}\n{TEXT}\n"));
        let mut f = Follower::new(path.clone());
        assert!(!f.poll().is_empty());
        assert!(f.partial.is_empty());
        let cap = f.partial.capacity();
        assert!(cap > 0);
        append(&path, "{\"type\":\"x\"}\n");
        f.poll();
        assert!(f.partial.is_empty());
        assert_eq!(f.partial.capacity(), cap, "a short line fits: no new allocation");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_rewritten_shorter_is_read_again_from_the_start() {
        let dir = tmp("rewrite");
        let path = dir.join("agent-r1.jsonl");
        write_all(&path, &format!("{TASK}\n{TEXT}\n"));
        let mut f = Follower::new(path.clone());
        assert!(!f.poll().is_empty());
        write_all(&path, &format!("{TASK}\n"));
        let again = strip(&f.poll()).join("\n");
        assert!(again.contains("Map the view code"), "read again from the start: {again}");
        assert_eq!(f.offset, TASK.len() as u64 + 1);
        assert!(f.poll().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "measures; run with --ignored --nocapture"]
    fn measure_idle_polls() {
        let dir = tmp("measure");
        let path = dir.join("agent-m1.jsonl");
        let mut body = format!("{TASK}\n");
        while body.len() < 1_000_000 {
            body.push_str(TEXT);
            body.push('\n');
        }
        std::fs::write(&path, &body).unwrap();
        let mut f = Follower::new(path);
        assert!(!f.poll().is_empty());
        let start = std::time::Instant::now();
        for _ in 0..10_000 {
            assert!(f.poll().is_empty());
        }
        println!("10000 idle polls of a {} byte transcript: {:?}", body.len(), start.elapsed());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
