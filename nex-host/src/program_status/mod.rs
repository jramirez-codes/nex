//! What a program says it is doing in its own output: `OSC 7501` records, which OpenCode 2
//! prints with nothing to set up. nex reads them from a local pane and nex-host from an agent's
//! pty, both through [`ProgramStatus`].
//!
//! A record is `7501;state=working|blocked|idle|clear` with more `:key=value` fields: `app`,
//! `id` (a session's) and `title` (in base64). One without an `id` sums up all the program's
//! sessions, and a `clear` with one says that session has nothing under way any more.
//!
//! OpenCode windows in one folder share their tabs, and each window reports every tab's
//! session. So the summary can be about a session another pane runs. The terminal title says
//! which session the window is on, so a session counts for a window from when it was on it.
//! Until a new session has a title of its own the terminal's is only `OpenCode`, as on the start
//! screen: the window that is on it prints that again right after the session's first record,
//! and other windows don't.
//!
//! ```text
//! program_status/
//!   mod.rs    this file: the records, and what they come to
//!   osc.rs    finding OSCs in output
//!   tests.rs  records as OpenCode prints them
//! ```

pub mod osc;

#[cfg(test)]
mod tests;

use crate::clis::{self, Cli};
use crate::proto::Claude;

/// From least to most telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Idle,
    Working,
    Blocked,
}

impl State {
    /// The word [`Status::from_claude`](crate::proto::Status::from_claude) reads back.
    fn word(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Working => "working",
            State::Blocked => "blocked",
        }
    }
}

/// A session with something under way.
#[derive(Debug)]
struct Pending {
    id: String,
    state: State,
    title: Option<String>,
    /// The window has been on it.
    own: bool,
}

/// What a program's output has said of itself so far.
#[derive(Debug, Default)]
pub struct ProgramStatus {
    app: Option<Cli>,
    /// The state of all its sessions together.
    all: Option<State>,
    pending: Vec<Pending>,
    /// The session the window was last on while it worked.
    session: Option<String>,
    /// The terminal's title.
    title: Option<String>,
    /// That title has said which session the window is on: another one of the same name
    /// isn't it.
    named: bool,
}

impl ProgramStatus {
    /// Take in the body of an OSC the program printed; anything but a record or a title is
    /// nothing to it.
    pub fn osc(&mut self, body: &[u8]) {
        if let Some(t) = body.strip_prefix(b"0;").or_else(|| body.strip_prefix(b"2;")) {
            let title = Some(String::from_utf8_lossy(t).into_owned()).filter(|t| !t.is_empty());
            let again = title == self.title;
            self.named &= again;
            self.title = title;
            self.claim(again);
        } else if let Some(fields) = body.strip_prefix(b"7501;") {
            self.record(&String::from_utf8_lossy(fields));
            self.claim(false);
        }
    }

    fn record(&mut self, fields: &str) {
        let field = |name: &str| fields.split(':').find_map(|f| f.strip_prefix(name)?.strip_prefix('='));
        let id = field("id");
        let state = match field("state") {
            Some("idle") => State::Idle,
            Some("working") => State::Working,
            Some("blocked") => State::Blocked,
            Some("clear") => {
                match id {
                    Some(id) => self.pending.retain(|p| p.id != id),
                    // It is quitting.
                    None => *self = ProgramStatus::default(),
                }
                return;
            }
            _ => return,
        };
        if let Some(app) = field("app") {
            self.app = clis::by_kind(app);
        }
        let Some(id) = id else {
            self.all = Some(state);
            return;
        };
        if !valid_id(id) {
            return;
        }
        let title = field("title").and_then(base64);
        match self.pending.iter_mut().find(|p| p.id == id) {
            Some(p) => (p.state, p.title) = (state, title),
            None => {
                let own = self.session.as_deref() == Some(id);
                self.pending.push(Pending { id: id.to_string(), state, title, own });
            }
        }
    }

    /// Mark the session the window is on as its own, when the title singles one out. `again`:
    /// the same title was just printed once more.
    fn claim(&mut self, again: bool) {
        let (Some(app), Some(title)) = (self.app, self.title.as_deref()) else { return };
        // A title with a task in it is some session's; one without (`OpenCode`) says no more
        // than that the session has no title yet.
        let new = if app.title_task(title) != title { !self.named } else { again };
        let mut on = self.pending.iter_mut().filter(|p| new && app.title_names(title, p.title.as_deref()));
        if let (Some(p), None) = (on.next(), on.next()) {
            p.own = true;
            self.session = Some(p.id.clone());
            self.named = true;
        }
    }

    /// Whether it has said anything a program does once it is up: a title or a record.
    pub fn up(&self) -> bool {
        self.title.is_some() || self.all.is_some()
    }

    /// What `cli`, running here, reports: its status, and the conversation it is in once it
    /// has had a turn. `None` when it reports nothing (OpenCode 1).
    pub fn report(&self, cli: Cli) -> Option<Claude> {
        let all = self.all.filter(|_| self.app == Some(cli))?;
        // With its titles turned off nothing says which session it is on: take them all.
        let (state, session) = match (&self.title, &self.pending[..]) {
            (Some(_), pending) => (pending.iter().filter(|p| p.own).map(|p| p.state).max().unwrap_or(State::Idle), self.session.clone()),
            (None, [only]) => (all, Some(only.id.clone())),
            (None, _) => (all, None),
        };
        Some(Claude { session_id: session, status: Some(state.word().into()), ..Claude::default() })
    }

    /// Whether `cli`, running here, says it is waiting for an answer.
    pub fn blocked(&self, cli: Cli) -> bool {
        self.report(cli).is_some_and(|r| r.status.as_deref() == Some(State::Blocked.word()))
    }
}

/// Whether `id` is safe as a word on a command line.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-.+".contains(c))
}

/// Decode standard base64 to text; `None` if it isn't that.
fn base64(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.trim_end_matches('=').bytes() {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6 | u32::from(six)) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
        }
    }
    String::from_utf8(out).ok()
}
