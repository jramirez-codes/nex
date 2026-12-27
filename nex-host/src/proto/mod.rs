//! What nex and `nex-host` say to each other.
//!
//! Every connection to the daemon's socket starts with one [`Request`] as a JSON line, and
//! the daemon answers with one [`Response`] line. Then:
//! - `watch` gets a new [`Response`] line with every session whenever something changes
//!   (and every [`HEARTBEAT_SECS`] regardless), until the client hangs up. The `nex-host
//!   watch` command passing them on adds a blank line whenever [`KEEPALIVE_MS`] go by with
//!   nothing to send;
//! - `attach` turns into a terminal: the daemon sends the agent's screen and then its output
//!   as raw bytes, and the client sends [`frame`]s (keys, resizes) back;
//! - `recv` waits (up to its timeout) for a message before it answers;
//! - everything else is done after its answer.
//!
//! Agents talk to each other with [`Message`]s: `send` puts one in the recipient's mailbox
//! and types it into the recipient's terminal (as [`render`] writes it out); `recv` takes one
//! out of the caller's mailbox instead.
//!
//! `nex-host connect` passes one such connection through its stdin and stdout, for clients
//! that reach the host over an ssh channel rather than a terminal (nex's own ssh client).
//!
//! ```text
//! proto/
//!   mod.rs      versions, the agent tag, and re-exports of everything below
//!   session.rs  a session and its status: [`Session`], [`Status`], [`Claude`], [`SubAgent`]
//!   status.rs   the one rule for an agent's status ([`status`]) and its title's [`title_mark`]
//!   request.rs  a connection's first line and its answer: [`Request`], [`Response`]
//!   message.rs  what agents send each other: [`Message`], [`MessageKind`], [`Payload`], [`Verdict`],
//!               [`Sent`], and the text it arrives as: [`render`], [`clip`], [`paste`]
//!   frame.rs    the frames an attached client sends: [`frame`], [`resize_frame`]
//!   tests/      by message family; today's lines are pinned in tests/pinned.rs
//!   fixtures/   every line, byte for byte: protocol-6.jsonl (now), and protocol-5.jsonl,
//!               protocol-4.jsonl and protocol-3.jsonl
//! ```
//!
//! # Compatibility
//!
//! nex and `nex-host` are updated at different times, so either side may be the older one.
//! A change here must keep all of this:
//!
//! - A new field is `#[serde(default)]` and skipped when empty (`skip_serializing_if`), so
//!   an old peer's lines still parse and a new peer's look the same to an old one (the
//!   fields of `request.rs`, `session.rs` and `message.rs`).
//! - A status this version doesn't know reads as idle (`session.rs`, [`Status`]'s
//!   `Deserialize`).
//! - A sleeping session is sent as `idle` plus a `sleeping` flag, so older clients show it
//!   idle (`session.rs`, [`Session`]'s `Serialize` and `Deserialize`).
//! - A message kind or verdict this version doesn't know reads as `Unknown` (`message.rs`,
//!   [`MessageKind`] and [`Verdict`]). `Unknown` is never sent: the daemon answers a `send`
//!   or `recv` carrying one with `bad request: unknown …`, as daemons did before it existed
//!   (`daemon/serve/`), and a pipeline drops such a message rather than repost it
//!   (`pipeline/run/`).
//! - A daemon that can't read a request answers `bad request: …` ([`BAD_REQUEST`],
//!   `daemon/serve/`). A client that gets it for `version` takes the daemon for an older
//!   one (`client::Daemon::judge`, through [`Failure::BadRequest`]).
//! - A daemon handing over to a newer one answers `launch` and `spawn` with [`RESTARTING`]
//!   (`daemon/serve/`, `daemon/state.rs`), and the client tries once more
//!   (`client::retrying`).
//! - A `recv` that finds nothing in time answers [`TIMED_OUT`] (`daemon/serve/`).
//! - The note requests (`note_list`, `note_read`, `note_make`, `note_save`; protocol 5) are
//!   answered `bad request` by an older daemon, and nex then shows no notes for that host
//!   (`daemon/serve/`).
//! - A `recv` is answered with more than one message only when it asks with `max`; an older
//!   daemon ignores `max` and answers with one, which the client takes as a batch of one
//!   (`client::recv_all`, `daemon/serve/`).
//! - Error texts never change, as older peers match on them: [`Failure::of`] reads them
//!   (by their start; [`RESTARTING`] anywhere in the text), for [`Response::failure`], and
//!   [`Response::into_result`] turns them into [`std::io::ErrorKind`]s.
//! - `nex-host watch` marks each line from an older daemon with `daemon_version`
//!   (`client::mark_older`), and since protocol 4 sends a blank line whenever
//!   [`KEEPALIVE_MS`] go by with nothing else to send (`client::watch`).
//! - A `watch` line's `mail` ([`Sent`]: the messages of the last few seconds, without their
//!   text) is left out when there is none. An older daemon never sends it, so nex shows no
//!   messages for that host, and an older nex ignores it: neither is confused, so it came
//!   without a new [`PROTOCOL`] (`daemon/recent_mail.rs`, `daemon/state.rs`).
//! - A session's `limited` (when a usage limit stopped it) is left out when there is none. An
//!   older daemon never sends it, so a pipeline there counts such waits toward a stage's
//!   timeout, as it always did, and an older client ignores it (`session.rs`, [`LimitedSpan`]).
//! - The files in `fixtures/` pin every line, and a test fails when one changes
//!   (`tests/pinned.rs`). Changing a fixture means changing the wire: bump [`PROTOCOL`] only when
//!   the other side would be confused.

mod frame;
mod message;
mod request;
mod session;
mod status;
#[cfg(test)]
mod tests;

pub use frame::{FRAME_INPUT, FRAME_MAX, FRAME_RESIZE, frame, resize_frame};
pub use message::{Message, MessageKind, Payload, Sent, USER, Verdict, clip, paste, render};
pub use request::{
    BAD_REQUEST, Failure, NO_SUCH_NOTE, NoteFolder, RECV_BATCH_MAX, RECV_DEFAULT_MS, Request, Response, TIMED_OUT, note_error, note_failure,
    read_response, write_request,
};
pub use session::{
    Claude, LimitedSpan, PIPELINE_KIND, SHELL_KIND, Session, Status, SubAgent, TITLE_SEP, VIEW_KIND, pipeline_title, split_pipeline_title,
};
pub use status::{BUSY_WINDOW_MS, status, title_mark};

/// Bumped whenever a change here would confuse the other side. (4: `nex-host watch` sends
/// a blank line every [`KEEPALIVE_MS`] that nothing else is sent, and nex counts a watch
/// that goes quiet for longer as disconnected: a host with a protocol-3 nex-host gets this
/// one, rather than nex taking its quiet for a lost connection. 5: the daemon serves a
/// folder's project notes, `note_list`, `note_read`, `note_make` and `note_save`; an older
/// daemon answers them `bad request`, and nex shows no notes for that host. 6: the daemon
/// deletes a note, `note_delete`; an older daemon answers it `bad request`. 7: a note's lines
/// an agent changed that you haven't read: `note_read` answers with them in the note's
/// `fresh`, and `note_seen` takes away the ones read; an older daemon sends none. 8: notes in
/// folders (`plans/alpha.md`) are listed, and `note_move` moves one; an older daemon lists only
/// those at the top and answers the move `bad request`.)
pub const PROTOCOL: u32 = 8;
/// The `nex-host` version, which nex compares to its own to decide whether to reinstall.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often `watch` resends the session list when nothing has changed.
pub const HEARTBEAT_SECS: u64 = 15;
/// The longest `nex-host watch` goes without printing anything: when nothing else comes,
/// a blank line, so a client that hears nothing for a few of these knows the connection is
/// gone (a couple of bytes, where the whole list could be kilobytes).
pub const KEEPALIVE_MS: u64 = 2000;

/// What a daemon that's handing over to a newer nex-host answers a `launch` or `spawn`
/// with: the client starts the new daemon and asks it again.
pub const RESTARTING: &str = "nex-host is restarting";

/// What `nex-host --version` prints: `nex-host 0.12.2 (protocol 3)`.
pub fn version_line() -> String {
    format!("nex-host {VERSION} (protocol {PROTOCOL})")
}

/// Whether version line `a` is from an older nex-host than `b` (by version, then
/// protocol). `false` when either isn't a version line: only a nex-host known to be older
/// is ever replaced.
pub fn older(a: &str, b: &str) -> bool {
    fn parse(line: &str) -> Option<(Vec<u64>, u32)> {
        let rest = line.trim().strip_prefix("nex-host ")?;
        let (version, protocol) = rest.split_once(" (protocol ")?;
        let protocol = protocol.strip_suffix(')')?.parse().ok()?;
        // `0.12.2`, or `0.13.0-rc1`: the numbers before any suffix.
        let version = version.split(['-', '+']).next()?.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>()?;
        Some((version, protocol))
    }
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a < b)
}

/// What `attach` prints to tell the terminal it's in (nex) which agent it shows:
/// `ESC ] 7700 ; nex-agent=<id> BEL`, and the same with no id when it stops. Other
/// terminals ignore it.
pub const AGENT_TAG: &str = "7700;nex-agent=";

/// Turn off everything a program may have turned on, for a pane the agent is leaving.
pub const RESET_MODES: &str =
    "\x1b[0m\x1b[?1049l\x1b[?25h\x1b[?1l\x1b>\x1b[?2004l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1004l\x1b[<u";

/// The tag sequence for `id` (empty: no agent any more).
pub fn agent_tag(id: &str) -> String {
    format!("\x1b]{AGENT_TAG}{id}\x07")
}
