//! Answers about agents: launch one, kill it, forget it and read its screen.

use std::sync::Arc;

use nex_host::paths;
use nex_host::proto::Response;
use nex_host::sys::DEFAULT_TERMINAL_SIZE;

use crate::daemon::agent::Spec;
use crate::daemon::broker;
use crate::daemon::new_id;
use crate::daemon::state::State;

/// How many lines a `read` answers with when it doesn't say.
const READ_LINES: usize = 60;

/// What a `launch` request asks for.
pub(super) struct Launch {
    pub(super) argv: Vec<String>,
    pub(super) kind: Option<String>,
    pub(super) name: Option<String>,
    pub(super) cwd: Option<String>,
    pub(super) cols: Option<u16>,
    pub(super) rows: Option<u16>,
    pub(super) env: Option<Vec<(String, String)>>,
    pub(super) parent: Option<String>,
}

/// Start a program as a new agent, answering with its id.
pub(super) fn launch(state: &Arc<State>, request: Launch) -> Response {
    let Launch { mut argv, kind, name, cwd, cols, rows, env, parent } = request;
    let id = new_id(state);
    if let Err(e) = crate::agent_setup::symdex::wire(&mut argv, env.as_deref(), false) {
        crate::daemon::log(&format!("adding symdex for {id}: {e}"));
    }
    let spec = Spec {
        argv,
        kind,
        name,
        cwd: cwd.as_deref().map(paths::expand_home).unwrap_or_else(|| paths::expand_home("~")),
        cols: cols.unwrap_or(DEFAULT_TERMINAL_SIZE.0),
        rows: rows.unwrap_or(DEFAULT_TERMINAL_SIZE.1),
        env,
        parent: parent.and_then(|p| state.get(&p)).map(|p| p.id.clone()),
        role: None,
        cli_home: None,
    };
    match crate::daemon::lifecycle::launch(state, id.clone(), spec) {
        Ok(()) => Response::ok().with_id(id),
        Err(e) => Response::error(format!("couldn't start it: {e}")),
    }
}

/// End agent `id`; one that has exited is forgotten.
pub(super) fn kill(state: &State, id: &str) -> Response {
    match state.get(id) {
        Some(a) if a.exited() => {
            state.remove(id);
            Response::ok()
        }
        Some(a) => {
            a.kill();
            Response::ok()
        }
        None => Response::error(format!("no session {id}")),
    }
}

/// Drop agent `id`, which has exited, from the list.
pub(super) fn forget(state: &State, id: &str) -> Response {
    match state.get(id) {
        Some(a) if a.exited() => {
            state.remove(id);
            Response::ok()
        }
        Some(_) => Response::error("it's still running: kill it first"),
        None => Response::error(format!("no session {id}")),
    }
}

/// The last `lines` lines of agent `id`'s screen.
pub(super) fn read(state: &State, id: &str, lines: Option<usize>) -> Response {
    match broker::lookup(&state.peers(), None, id).and_then(|i| state.get(&i)) {
        Some(a) => Response::ok().with_id(a.id.clone()).with_text(a.text(lines.unwrap_or(READ_LINES))),
        None => Response::error(format!("no session {id}")),
    }
}
