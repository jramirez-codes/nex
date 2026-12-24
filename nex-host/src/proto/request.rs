//! The first line a client sends ([`Request`]) and the daemon's answer ([`Response`]), and
//! the line framing both go in ([`write_request`], [`read_response`]).

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::notes::Note;
use crate::proto::{Message, MessageKind, Payload, RESTARTING, Sent, Session};
#[cfg(doc)]
use crate::proto::{SHELL_KIND, USER, version_line};

/// How the daemon's answer to a line it can't read starts (`bad request: <why>`). Every
/// nex-host ever released answers so; a daemon from before a request was added answers it
/// this way, which is how a client tells it's older (see `client::Daemon::judge`).
pub const BAD_REQUEST: &str = "bad request";
/// The daemon's answer to a `recv` that waited its whole timeout for nothing.
pub const TIMED_OUT: &str = "timed out: no message yet";
/// How [`TIMED_OUT`] is recognized: by its start, as clients always have.
const TIMED_OUT_PREFIX: &str = "timed out";

/// What a failed [`Response`] means, read from its error text (which goes over the wire
/// unchanged: older clients match on it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The daemon couldn't read the request ([`BAD_REQUEST`]): from a client newer than it.
    BadRequest,
    /// The daemon is handing over to a newer nex-host ([`RESTARTING`]): ask again.
    Restarting,
    /// A `recv` found no message in time ([`TIMED_OUT`]).
    TimedOut,
    /// Anything else: its text says what.
    Other,
}

impl Failure {
    /// What error text `e` means.
    pub fn of(e: &str) -> Failure {
        if e.starts_with(BAD_REQUEST) {
            Failure::BadRequest
        } else if e.contains(RESTARTING) {
            Failure::Restarting
        } else if e.starts_with(TIMED_OUT_PREFIX) {
            Failure::TimedOut
        } else {
            Failure::Other
        }
    }

    /// The [`io::ErrorKind`] [`Response::into_result`] gives it, for callers to match on.
    pub fn kind(self) -> io::ErrorKind {
        match self {
            Failure::BadRequest => io::ErrorKind::InvalidInput,
            Failure::Restarting => io::ErrorKind::ResourceBusy,
            Failure::TimedOut => io::ErrorKind::TimedOut,
            Failure::Other => io::ErrorKind::Other,
        }
    }
}

/// How long a `recv` waits when it doesn't say.
pub const RECV_DEFAULT_MS: u64 = 600 * 1000;

/// The most messages one `recv` asking for a batch (`max`) is answered with: what a client
/// asks for, and the daemon's cap on any larger `max`.
pub const RECV_BATCH_MAX: u32 = 64;

/// A request: the first line a client sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Start `argv` in a new session (no `argv`: the user's login shell, interactive, as a
    /// [`SHELL_KIND`] session). Answered with its `id`.
    Launch {
        argv: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Absolute, or starting with `~/`. The daemon's home when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cols: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<u16>,
        /// The environment to run it in (`run` sends the shell's own, so the agent finds
        /// what it would there: `PATH`, API keys). Without it, the user's login shell's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<Vec<(String, String)>>,
        /// The agent it's started for (`pipe` from an agent): it shows under that one, in
        /// `ls` and nex's Agents pane. Unlike a spawned helper it outlives it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    List,
    Watch,
    /// End a session's program (it's forgotten once it has exited).
    Kill {
        id: String,
    },
    /// Drop an exited session from the list.
    Forget {
        id: String,
    },
    /// Show a session: the connection becomes its terminal, `cols` by `rows`.
    Attach {
        id: String,
        cols: u16,
        rows: u16,
    },
    /// Start an agent to do `task`: a [`Request::Launch`] whose first message is the task.
    /// Answered with its `id`.
    Spawn {
        name: String,
        /// `claude` (the default), `codex`, or anything else to run `argv`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        /// The command; empty: just `kind`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        argv: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<Vec<(String, String)>>,
        /// Who's asking (their `NEX_AGENT_ID`); none when it's someone at a shell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
        task: String,
    },
    /// Send a message. Answered with its `id`, and in `text` when it's waiting to be typed
    /// in (the recipient is asking the user something).
    Send {
        /// The sender's `NEX_AGENT_ID`; none when it's someone at a shell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// An id, a name, `@parent`, `@children`, `@task` (whoever gave the sender its current
        /// task) or `user`.
        to: String,
        kind: MessageKind,
        #[serde(flatten)]
        payload: Payload,
        /// Type it in even though the recipient is waiting for the user.
        #[serde(default)]
        force: bool,
    },
    /// Take the next message for `me` (none: [`USER`]) that matches, waiting up to
    /// `timeout_ms` for one. Answered with it in `messages`, or an error when time runs out.
    /// With `max`, the answer also carries the other matching messages already waiting, up
    /// to `max` in all (capped at [`RECV_BATCH_MAX`]): one round trip for a batch. Without
    /// it (every client before it) the answer carries exactly one, and an older daemon
    /// ignores it and answers with one: either way nothing is lost.
    Recv {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<MessageKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<u32>,
    },
    /// What a session's screen shows, as plain text: its last `lines` lines (scrollback
    /// included). Answered in `text`.
    Read {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<usize>,
    },
    /// The daemon's [`version_line`], answered in `text`. A daemon from before this request
    /// answers `bad request`: it's older than any client that asks.
    Version,
    /// The project notes (`crate::notes`) of each folder in `dirs` (absolute, or starting
    /// with `~/`), on this machine. Answered in `folders`, one per folder in the order asked,
    /// each with its notes or why they couldn't be listed. A daemon from before protocol 5
    /// answers `bad request`: that host has no notes for nex.
    NoteList {
        dirs: Vec<String>,
    },
    /// Note `file`'s text and metadata, in folder `dir`. Answered in `text` and `note`; a
    /// missing file is an error starting [`NO_SUCH_NOTE`].
    NoteRead {
        dir: String,
        file: String,
    },
    /// Make a note in folder `dir`, by you, at the host's time. With `title`:
    /// `notes::create(dir, title, text)` (`text` is the body); without:
    /// `notes::remake(dir, text)` (`text` is the whole note). Answered with the new `note`
    /// and the `text` its file holds.
    NoteMake {
        dir: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        text: String,
        /// A name the client picked for this make, the same on every retry of it: a make
        /// whose `key` the folder's index already records answers with that note, so a retry
        /// after a lost answer never makes a second one (`notes::create_keyed`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// `notes::save_over(dir, file, base, text)`, by you, at the host's time. Written:
    /// answered with the `note` (under its file name now). Not written because the file no
    /// longer holds `base`: answered with `changed`, and the file's `text` and `note` as they
    /// are now. A missing file is an error starting [`NO_SUCH_NOTE`].
    NoteSave {
        dir: String,
        file: String,
        base: String,
        text: String,
    },
    /// `notes::delete(dir, file)`: remove note `file`'s file and its index entry. With
    /// `identity`: `notes::delete_if`, only that note, wherever it is now, checked and removed
    /// under one lock. Answered `ok` with the name of the file deleted in `text`; a note that isn't there is an error starting [`NO_SUCH_NOTE`]. A daemon
    /// from before protocol 6 answers `bad request`.
    NoteDelete {
        dir: String,
        file: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        identity: Option<crate::notes::Identity>,
    },
    /// `notes::move_if(dir, file, identity, folder)`: move that note into `folder` of the notes
    /// folder (empty: its top), made if it isn't there. Answered with the `note`, under its file
    /// name now; a note that isn't there is an error starting [`NO_SUCH_NOTE`]. A daemon from
    /// before protocol 8 answers `bad request`.
    NoteMove {
        dir: String,
        file: String,
        folder: String,
        identity: crate::notes::Identity,
    },
    /// `notes::seen(dir, ids)`: you have read these lines an agent changed, by their `id` in a
    /// note's `fresh` (which `note_read` answers with). Answered `ok`, also for an id nothing has
    /// any more. A daemon from before protocol 7 answers `bad request`, and sends no `fresh`.
    NoteSeen {
        dir: String,
        ids: Vec<u64>,
    },
}

/// How the daemon's answer to a note request about a file that isn't there starts: the
/// client reads it as [`io::ErrorKind::NotFound`] (see [`note_error`]).
pub const NO_SUCH_NOTE: &str = "no such note";

/// One folder's answer to [`Request::NoteList`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteFolder {
    /// The folder, as it was asked for.
    pub dir: String,
    /// Its notes (none when it has none, or when `error` says why they couldn't be listed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The answer to a note request that failed with `e`: [`NO_SUCH_NOTE`] for a missing file,
/// so the client can tell (see [`note_error`]).
pub fn note_failure(e: &io::Error) -> Response {
    if e.kind() == io::ErrorKind::NotFound { Response::error(format!("{NO_SUCH_NOTE}: {e}")) } else { Response::error(e.to_string()) }
}

/// What a failed note request's error text means, as an [`io::Error`]: [`NO_SUCH_NOTE`] is
/// [`io::ErrorKind::NotFound`], anything else as [`Response::into_result`] has it.
pub fn note_error(text: &str) -> io::Error {
    if text.starts_with(NO_SUCH_NOTE) {
        io::Error::new(io::ErrorKind::NotFound, text.to_string())
    } else {
        io::Error::new(Failure::of(text).kind(), text.to_string())
    }
}

/// The daemon's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<Vec<Session>>,
    /// With `watch`: the messages sent in the last few seconds, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mail: Vec<Sent>,
    /// The host's home folder, with `list` and `watch`, for showing folders as `~/…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// With `recv`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<Message>>,
    /// With `read`: the screen. With `send`: something the sender should know. With
    /// `version`: the daemon's version line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Added by `nex-host watch` (not the daemon) to each line when the daemon it watches is
    /// an older nex-host than the installed one, still running because agents are: it hands
    /// over once they're done. Its version line, or `older` when it's too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_version: Option<String>,
    /// With `note_list`: each folder's notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<NoteFolder>>,
    /// With `note_read`, `note_make` and `note_save`: the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// With `note_save`: not written, the file changed since `base` (its text is in `text`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

impl Response {
    pub fn ok() -> Self {
        Self { ok: true, ..Self::default() }
    }

    pub fn error(e: impl Into<String>) -> Self {
        Self { ok: false, error: Some(e.into()), ..Self::default() }
    }

    /// With `id` (what was started, sent or read).
    pub fn with_id(self, id: impl Into<String>) -> Self {
        Self { id: Some(id.into()), ..self }
    }

    /// With `text` (a screen, a note for the sender, a version line).
    pub fn with_text(self, text: impl Into<String>) -> Self {
        Self { text: Some(text.into()), ..self }
    }

    /// With `messages` (what a `recv` took).
    pub fn with_messages(self, messages: Vec<Message>) -> Self {
        Self { messages: Some(messages), ..self }
    }

    pub fn sessions(sessions: Vec<Session>) -> Self {
        let home = std::env::var("HOME").ok().filter(|h| !h.is_empty());
        Self { ok: true, sessions: Some(sessions), home, ..Self::default() }
    }

    /// What it means when it failed; `None` when it's `ok`.
    pub fn failure(&self) -> Option<Failure> {
        (!self.ok).then(|| self.error.as_deref().map_or(Failure::Other, Failure::of))
    }

    /// Itself when `ok`, else its error (`failed` when it gave none), of the
    /// [`io::ErrorKind`] its [`Failure`] maps to: callers match on `e.kind()`.
    pub fn into_result(self) -> io::Result<Response> {
        match self.failure() {
            None => Ok(self),
            Some(f) => Err(io::Error::new(f.kind(), self.error.unwrap_or_else(|| "failed".into()))),
        }
    }
}

/// Write `request` to `w` as its line (JSON and a newline).
pub fn write_request(w: &mut impl Write, request: &Request) -> io::Result<()> {
    let mut line = serde_json::to_string(request).map_err(io::Error::other)?;
    line.push('\n');
    w.write_all(line.as_bytes())
}

/// Read one [`Response`] line from `r`, byte by byte, so nothing after it is consumed (for
/// `attach`, the terminal stream follows it).
pub fn read_response(r: &mut impl Read) -> io::Result<Response> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match r.read(&mut byte)? {
            0 => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the daemon hung up")),
            _ if byte[0] == b'\n' => break,
            _ => buf.push(byte[0]),
        }
    }
    serde_json::from_slice(&buf).map_err(io::Error::other)
}
