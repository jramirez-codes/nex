//! One connection. `serve` reads its request line and sends back what `answer` gives for a
//! one-shot request, or runs the stream that `watch` or `attach` turns the connection into.
//! Start at `serve`.
//!
//! ```text
//! agents    launch, kill, forget and read an agent
//! messages  send and recv
//! notes     list, read, make, delete and save notes
//! streams   the connections that stay open: attach and watch
//! tests     tests of the above
//! ```

mod agents;
mod messages;
mod notes;
mod streams;
#[cfg(test)]
mod tests;

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use nex_host::proto::{self, MessageKind, Payload, Request, Response, Verdict};

use crate::daemon::lifecycle::{Hire, spawn};
use crate::daemon::retire::own_version;
use crate::daemon::state::State;

fn send(stream: &mut UnixStream, r: &Response) -> io::Result<()> {
    stream.write_all(&response_line(r)?)
}

/// `r` as the line it goes over the socket as.
fn response_line(r: &Response) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_string(r).map_err(io::Error::other)?;
    line.push('\n');
    Ok(line.into_bytes())
}

pub(super) fn serve(state: &Arc<State>, stream: UnixStream) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut stream = stream;
    let request: Request = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(e) => return send(&mut stream, &Response::error(format!("{}: {e}", proto::BAD_REQUEST))),
    };
    match request {
        Request::Watch => streams::watch(state, &mut stream),
        Request::Attach { id, cols, rows } => streams::attach(state, &mut stream, &mut reader, id, cols, rows),
        other => {
            let recv = matches!(other, Request::Recv { .. });
            let r = answer(state, other);
            let sent = send(&mut stream, &r);
            // A client gone while its `recv` waited (a pipeline ended) never got what it took:
            // the batch goes back to the front of its mailbox for the next `recv`.
            if sent.is_err()
                && recv
                && let Some(batch) = r.messages
            {
                state.broker().put_back(batch);
            }
            sent
        }
    }
}

/// The answer to a one-shot request.
fn answer(state: &Arc<State>, request: Request) -> Response {
    let starts = matches!(request, Request::Launch { .. } | Request::Spawn { .. });
    if starts && state.retiring() {
        return Response::error(proto::RESTARTING);
    }
    if let Some(word) = unknown_word(&request) {
        return Response::error(format!("{}: unknown {word}", proto::BAD_REQUEST));
    }
    match request {
        Request::Version => Response::ok().with_text(own_version()),
        Request::Launch { argv, kind, name, cwd, cols, rows, env, parent } => {
            agents::launch(state, agents::Launch { argv, kind, name, cwd, cols, rows, env, parent })
        }
        Request::Spawn { name, kind, argv, cwd, env, parent, role, task } => {
            match spawn(state, Hire { name, kind, argv, cwd, env, parent, role, task }) {
                Ok(id) => Response::ok().with_id(id),
                Err(e) => Response::error(e),
            }
        }
        Request::Send { from, to, kind, payload, force } => messages::send(state, from, to, kind, payload, force),
        Request::Recv { me, from, reply_to, kind, timeout_ms, max } => messages::recv(state, me, from, reply_to, kind, timeout_ms, max),
        Request::Read { id, lines } => agents::read(state, &id, lines),
        Request::List => Response::sessions(state.sessions()),
        Request::Kill { id } => agents::kill(state, &id),
        Request::Forget { id } => agents::forget(state, &id),
        Request::NoteList { dirs } => notes::note_list(dirs),
        Request::NoteRead { dir, file } => notes::note_read(&dir, &file),
        Request::NoteMake { dir, title, text, key } => notes::note_make(&dir, title.as_deref(), &text, key.as_deref()),
        Request::NoteSave { dir, file, base, text } => notes::note_save(&dir, &file, &base, &text),
        Request::NoteDelete { dir, file, identity } => notes::note_delete(&dir, &file, identity.as_ref()),
        Request::NoteMove { dir, file, folder, identity } => notes::note_move(&dir, &file, &folder, &identity),
        Request::NoteSeen { dir, ids } => notes::note_seen(&dir, &ids),
        // `serve` streams these itself; they never get here.
        Request::Watch => Response::error(format!("{}: watch is a stream", proto::BAD_REQUEST)),
        Request::Attach { .. } => Response::error(format!("{}: attach is a stream", proto::BAD_REQUEST)),
    }
}

/// What in `request` is a word this daemon doesn't know: a message kind or verdict a newer
/// client added (read as `Unknown`). Such a request is a bad request, as it was before
/// `Unknown` existed, so the newer client hears it isn't understood rather than having its
/// message delivered as `unknown`.
fn unknown_word(request: &Request) -> Option<&'static str> {
    match request {
        Request::Send { kind: MessageKind::Unknown, .. } | Request::Recv { kind: Some(MessageKind::Unknown), .. } => Some("message kind"),
        Request::Send { payload: Payload { verdict: Some(Verdict::Unknown), .. }, .. } => Some("verdict"),
        _ => None,
    }
}
