//! The connections that stay open: `attach` makes one an agent's terminal, `watch` sends
//! it the session list.

use std::io::{self, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nex_host::proto::{self, Response};

use super::{response_line, send};
use crate::daemon::agent::{self, Agent};
use crate::daemon::state::State;

/// How often `watch` looks for changes.
const WATCH_TICK: Duration = Duration::from_millis(500);
/// How many times attaching wakes an agent that went back to sleep before the pane was on it.
const ATTACH_TRIES: usize = 3;

/// Make the connection agent `id`'s terminal, `cols` by `rows`, until the pane hangs up.
pub(super) fn attach(
    state: &Arc<State>,
    stream: &mut UnixStream,
    reader: &mut BufReader<UnixStream>,
    id: String,
    cols: u16,
    rows: u16,
) -> io::Result<()> {
    let Some(agent) = state.get(&id) else {
        return send(stream, &Response::error(format!("no session {id}")));
    };
    if agent.exited() {
        return send(stream, &Response::error("it has exited"));
    }
    let token = state.next_token();
    let tx = crate::daemon::pty::spawn_writer(stream.try_clone()?);
    // Asleep: wake it first (its screen says so until its program draws). It can go
    // back to sleep before the pane is on it (nothing was attached): wake it again.
    // The reply goes out through the writer, as the agent takes the pane over.
    let mut tries = 0;
    loop {
        if let Err(e) = agent.wake() {
            let _ = tx.send(agent::Out::Bytes(response_line(&Response::error(format!("couldn't wake it: {e}")))?));
            return Ok(());
        }
        if agent.attach(&tx, response_line(&Response::ok())?, token, cols, rows).is_some() {
            break;
        }
        tries += 1;
        if agent.exited() || tries >= ATTACH_TRIES {
            let _ = tx.send(agent::Out::Bytes(response_line(&Response::error("it has exited"))?));
            return Ok(());
        }
    }
    drop(tx);
    // Read through the buffer: a client may send keys right behind its request.
    let result = pump(&agent, token, reader);
    agent.detach(token);
    result
}

/// Frames from an attached pane, until it hangs up.
fn pump(agent: &Agent, token: u64, stream: &mut impl Read) -> io::Result<()> {
    let mut head = [0u8; 5];
    let mut payload = Vec::new();
    loop {
        if stream.read_exact(&mut head).is_err() {
            return Ok(());
        }
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        if len > proto::FRAME_MAX {
            return Err(io::Error::other("frame too large"));
        }
        payload.resize(len, 0);
        stream.read_exact(&mut payload)?;
        match head[0] {
            proto::FRAME_INPUT => agent.input(token, &payload),
            proto::FRAME_RESIZE if len == 4 => {
                let cols = u16::from_be_bytes([payload[0], payload[1]]);
                let rows = u16::from_be_bytes([payload[2], payload[3]]);
                agent.resize(token, cols, rows);
            }
            _ => {}
        }
    }
}

/// Send the session list now, again whenever it changes, and every heartbeat regardless.
/// Watchers share one list per tick.
pub(super) fn watch(state: &State, stream: &mut UnixStream) -> io::Result<()> {
    let mut last: Arc<str> = Arc::from("");
    let mut sent = Instant::now();
    loop {
        let line = state.sessions_line(WATCH_TICK / 2)?;
        if *line != *last || sent.elapsed() >= Duration::from_secs(proto::HEARTBEAT_SECS) {
            stream.write_all(line.as_bytes())?;
            stream.write_all(b"\n")?;
            last = line;
            sent = Instant::now();
        }
        std::thread::sleep(WATCH_TICK);
    }
}
