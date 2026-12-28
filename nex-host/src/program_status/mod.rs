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
//! screen: the window that starts it prints that again right after the session's first record.
//! That isn't always enough to tell, so there are two answers: what a card shows
//! ([`ProgramStatus::report`]) is what is known to be this window's, and whether a message must
//! wait ([`ProgramStatus::asking`]) counts any prompt that could be.
//!
//! What was said counts for the program that said it: it goes by the terminal's foreground
//! process group at the time, so nothing a killed one, the shell or a host that `ssh` was on
//! said is taken for the next one's. `7501;?` is what OpenCode prints first of all.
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

/// How many sessions with something under way are kept.
const MAX_PENDING: usize = 64;
/// Of how many programs that aren't in the foreground now what they said is kept.
const MAX_ASIDE: usize = 8;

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

/// What the programs in a terminal have said of themselves so far.
#[derive(Debug, Default)]
pub struct ProgramStatus {
    /// The foreground process group that spoke last, where that can be told.
    by: Option<u32>,
    now: Said,
    /// What others said before it, by their group: one stopped with Ctrl+Z doesn't say it
    /// again when it is back in the foreground.
    aside: Vec<(u32, Said)>,
}

/// What one program has said of itself.
#[derive(Debug, Default)]
struct Said {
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
    /// The session that has just begun: since its first record nothing but that it works.
    began: Option<String>,
}

impl ProgramStatus {
    /// Take in the body of an OSC printed in the terminal; anything but a record or a title is
    /// nothing to it. `foreground` looks up the terminal's foreground process group.
    pub fn osc(&mut self, body: &[u8], foreground: impl FnOnce() -> Option<u32>) {
        let title = body.strip_prefix(b"0;").or_else(|| body.strip_prefix(b"2;"));
        let record = body.strip_prefix(b"7501;");
        if title.is_none() && record.is_none() {
            return;
        }
        self.turn_to(foreground().or(self.by));
        if let Some(t) = title {
            self.now.titled(String::from_utf8_lossy(t).into_owned());
        } else if record == Some(b"?") {
            self.now = Said::default();
        } else if let Some(fields) = record {
            self.now.record(&String::from_utf8_lossy(fields));
            self.now.claim(None);
        }
    }

    /// Group `by` speaks now: put aside what another one said, and take back what it said.
    fn turn_to(&mut self, by: Option<u32>) {
        if by == self.by {
            return;
        }
        let back = self.aside.iter().position(|(g, _)| Some(*g) == by).map(|i| self.aside.remove(i).1);
        let before = std::mem::replace(&mut self.now, back.unwrap_or_default());
        // A title alone tells nothing once its program isn't in front.
        if let Some(group) = self.by.filter(|_| before.all.is_some()) {
            if self.aside.len() >= MAX_ASIDE {
                self.aside.remove(0);
            }
            self.aside.push((group, before));
        }
        self.by = by;
    }

    /// What the program in the `foreground` said. When its group or the last speaker's can't
    /// be told, it is taken to be that one.
    fn of(&self, foreground: Option<u32>) -> Option<&Said> {
        if self.by.is_none() || foreground.is_none() || self.by == foreground {
            return Some(&self.now);
        }
        self.aside.iter().find(|(g, _)| Some(*g) == foreground).map(|(_, said)| said)
    }

    /// Whether the terminal's `foreground` process group has said anything a program does once
    /// it is up: a title or a record.
    pub fn up(&self, foreground: Option<u32>) -> bool {
        self.of(foreground).is_some_and(|s| s.title.is_some() || s.all.is_some())
    }

    /// What `cli`, the terminal's `foreground` process group, run as `argv`, reports: its
    /// status, and the conversation it is in once it has had a turn. `None` when it reports
    /// nothing (OpenCode 1).
    pub fn report(&self, cli: Cli, foreground: Option<u32>, argv: &[String]) -> Option<Claude> {
        self.of(foreground)?.report(cli, argv)
    }

    /// Whether the terminal's `foreground` program may be showing the user a prompt, by what
    /// it says itself: also when that could be another window's, as typing would answer it.
    pub fn asking(&self, foreground: Option<u32>) -> bool {
        self.of(foreground).is_some_and(Said::asking)
    }
}

impl Said {
    fn titled(&mut self, title: String) {
        let began = self.began.take();
        let title = Some(title).filter(|t| !t.is_empty());
        let again = title == self.title;
        self.named &= again;
        self.title = title;
        self.claim(began.filter(|_| again));
    }

    fn record(&mut self, fields: &str) {
        let field = |name: &str| fields.split(':').find_map(|f| f.strip_prefix(name)?.strip_prefix('='));
        let id = field("id");
        let state = match field("state") {
            Some("idle") => State::Idle,
            Some("working") => State::Working,
            Some("blocked") => State::Blocked,
            Some("clear") => {
                self.began = None;
                match id {
                    Some(id) => self.pending.retain(|p| p.id != id),
                    // It is quitting.
                    None => *self = Said::default(),
                }
                return;
            }
            _ => return,
        };
        // OpenCode says it twice before the title of a second conversation in the window.
        if state != State::Working || id.is_some_and(|id| self.began.as_deref() != Some(id)) {
            self.began = None;
        }
        if let Some(app) = field("app") {
            self.app = clis::by_kind(app);
        }
        let Some(id) = id else {
            self.all = Some(state);
            if state == State::Idle {
                self.pending.clear();
            }
            return;
        };
        if !valid_id(id) {
            return;
        }
        let title = field("title").and_then(base64);
        match self.pending.iter_mut().find(|p| p.id == id) {
            Some(p) => (p.state, p.title) = (state, title),
            None => {
                if self.pending.len() >= MAX_PENDING {
                    let oldest = self.pending.iter().position(|p| !p.own && p.state != State::Blocked).unwrap_or(0);
                    self.pending.remove(oldest);
                }
                let own = self.session.as_deref() == Some(id);
                self.pending.push(Pending { id: id.to_string(), state, title, own });
                self.began = Some(id.to_string());
            }
        }
    }

    /// Mark the session the window is on as its own, once the title says which it is.
    /// `began`: the session that had just begun when the same title was printed once more.
    fn claim(&mut self, began: Option<String>) {
        let (Some(app), Some(title)) = (self.app, self.title.as_deref()) else { return };
        // A title with a task in it is some session's; one without (`OpenCode`) says no more
        // than that the session has no title yet.
        let titled = app.title_task(title) != title;
        // Once the one it named is through, a window with no title yet may be on a next one.
        let through = !titled && !self.pending.iter().any(|p| Some(&p.id) == self.session.as_ref());
        if self.named && !through {
            return;
        }
        // Of several by that name, the newest: the others were there before the title was.
        let on = self.pending.iter_mut().rev().find(|p| app.title_names(title, p.title.as_deref()) && (titled || began.as_ref() == Some(&p.id)));
        if let Some(p) = on {
            p.own = true;
            self.session = Some(p.id.clone());
            self.named = true;
        }
    }

    fn report(&self, cli: Cli, argv: &[String]) -> Option<Claude> {
        let all = self.all.filter(|_| self.app == Some(cli))?;
        // Until it has been on another, it is on the one it was started with.
        let session = self.session.clone().or_else(|| cli.session_named(argv).filter(|id| valid_id(id)));
        // With its titles turned off nothing says which session it is on: take them all.
        let (state, session) = match (&self.title, &self.pending[..]) {
            (Some(_), pending) => {
                let own = pending.iter().filter(|p| p.own || Some(&p.id) == session.as_ref());
                (own.map(|p| p.state).max().unwrap_or(State::Idle), session)
            }
            (None, [only]) => (all, Some(only.id.clone())),
            (None, _) => (all, session),
        };
        Some(Claude { session_id: session, status: Some(state.word().into()), ..Claude::default() })
    }

    fn asking(&self) -> bool {
        let (Some(app), Some(all)) = (self.app, self.all) else { return false };
        let Some(title) = &self.title else { return all == State::Blocked };
        let could_be = |p: &Pending| p.own || p.title.is_none() || app.title_names(title, p.title.as_deref());
        self.pending.iter().any(|p| p.state == State::Blocked && could_be(p))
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
