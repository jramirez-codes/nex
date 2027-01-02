//! Starting an agent under another one on a host (or this machine), with no task: what
//! `Spawn sub-agent` in the Agents pane does. It goes as a plain `launch` request with a
//! `parent`, which every nex-host since pipelines understands, so a host needs no update.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nex_host::clis::Cli;
use nex_host::proto::{Request, Response, Session};

use crate::remote::RemoteError;
use crate::remote::host::{HostError, Reach, ask};

/// How long a new agent is given to show something before it's taken to be up.
const UP_WITHIN: Duration = Duration::from_secs(5);
/// Between looks at it: one that has shown something and still runs a look later is up.
const LOOK: Duration = Duration::from_millis(300);

/// Start an agent of `cli` under the running agent `parent`, in its folder, and return its
/// session id once it is up. One that ends right away (its CLI isn't installed, say) is an
/// error, saying what it showed. Blocks.
pub fn start_under(reach: Reach<'_>, cli: Cli, parent: &str) -> Result<String, HostError> {
    start_with(|request| ask(reach, request), cli, parent, &turn_on(reach), LOOK, UP_WITHIN)
}

/// Held from looking up which names a host has to the launch with one that is free: starts on
/// the same host run side by side, and nex-host takes a name twice.
type Turn = Arc<Mutex<()>>;

/// The one [`Turn`] of the host `reach` goes to.
fn turn_on(reach: Reach<'_>) -> Turn {
    static TURNS: Mutex<Option<HashMap<String, Turn>>> = Mutex::new(None);
    let host = match reach {
        Reach::Ssh(target) => format!("ssh {:?} {}", target.opts, target.destination),
        Reach::Direct(host) => format!("direct {}@{}:{}", host.server.user, host.server.host, host.server.port),
        Reach::Local => String::new(),
    };
    TURNS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().entry(host).or_default().clone()
}

fn start_with(
    mut ask: impl FnMut(&Request) -> Result<Response, HostError>,
    cli: Cli,
    parent: &str,
    turn: &Mutex<()>,
    look: Duration,
    up_within: Duration,
) -> Result<String, HostError> {
    let mut ask = |request: &Request| ask(request)?.into_result().map_err(|e| failed(e.to_string()));
    let turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    let sessions = ask(&Request::List)?.sessions.unwrap_or_default();
    // An unknown parent would be ignored: the new agent would end up on its own.
    let Some(lead) = sessions.iter().find(|s| s.id == parent && s.exit.is_none()) else {
        return Err(parent_ended());
    };
    let argv = std::iter::once(cli.kind()).chain(cli.report_args().iter().copied()).map(str::to_string).collect();
    let launch = Request::Launch {
        argv,
        kind: Some(cli.kind().into()),
        name: Some(free_name(&sessions)),
        cwd: Some(lead.cwd.clone()).filter(|dir| !dir.is_empty()),
        cols: None,
        rows: None,
        env: None,
        parent: Some(parent.into()),
    };
    let id = ask(&launch)?.id.ok_or_else(|| failed("nex-host didn't say what it started".into()))?;
    drop(turn);
    let deadline = Instant::now() + up_within;
    let mut shown = false;
    loop {
        std::thread::sleep(look);
        // It was started: a look that fails (the connection dropped) doesn't undo that.
        let Ok(list) = ask(&Request::List) else { return Ok(id) };
        let sessions = list.sessions.unwrap_or_default();
        let new = sessions.iter().find(|s| s.id == id);
        // Ended between the first look and the launch, the parent isn't there to end it: nex-host
        // starts it under no one, or under one whose end has been dealt with.
        let led = sessions.iter().any(|s| s.id == parent && s.exit.is_none());
        if !led || new.is_some_and(|s| s.parent.as_deref() != Some(parent)) {
            if new.is_some() {
                ask(&Request::Kill { id })?;
            }
            return Err(parent_ended());
        }
        let Some(s) = new else {
            return Err(failed("it ended as it started".into()));
        };
        if let Some(code) = s.exit {
            let screen = ask(&Request::Read { id: id.clone(), lines: Some(20) }).ok().and_then(|r| r.text).unwrap_or_default();
            let _ = ask(&Request::Forget { id });
            return Err(failed(last_words(&screen, code)));
        }
        if shown || Instant::now() >= deadline {
            return Ok(id);
        }
        shown = s.last_output > s.started;
    }
}

fn parent_ended() -> HostError {
    failed("the agent to start it under has ended".into())
}

fn failed(why: String) -> HostError {
    RemoteError::Other(why).into()
}

/// `sub-agent`, with a number when a running agent is called that: messages can then go by name.
fn free_name(sessions: &[Session]) -> String {
    let taken = |name: &str| sessions.iter().any(|s| s.name == name && s.exit.is_none());
    let numbered = (2..).map(|n| format!("sub-agent-{n}"));
    std::iter::once("sub-agent".to_string()).chain(numbered).find(|name| !taken(name)).unwrap_or_default()
}

/// What an agent that ended with `code` left on its `screen`: its last few lines.
fn last_words(screen: &str, code: i32) -> String {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    match lines.as_slice() {
        [] => format!("it exited with code {code}"),
        all => all[all.len().saturating_sub(4)..].join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, name: &str, last_output: u64, exit: Option<i32>) -> Session {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "codex", "name": name, "cwd": "/srv/demo", "argv": ["codex", "--model", "big"], "pid": 1,
            "parent": id.starts_with('c').then_some("p1"), "started": 10, "last_output": last_output, "last_input": 0, "exit": exit,
            "status": if exit.is_some() { "exited" } else { "working" }
        }))
        .unwrap()
    }

    /// Starts one under `p1` on a fake host whose list is `lists`, one per ask (then the last
    /// again): what came of it, and the requests made.
    fn start(lists: Vec<Vec<Session>>, launched: Response) -> (Result<String, String>, Vec<Request>) {
        let (mut asked, mut lists, mut last) = (Vec::new(), lists.into_iter(), Vec::new());
        let answer = |request: &Request| {
            asked.push(request.clone());
            Ok(match request {
                Request::List => {
                    last = lists.next().unwrap_or(std::mem::take(&mut last));
                    Response::sessions(last.clone())
                }
                Request::Launch { .. } => launched.clone(),
                Request::Read { .. } => Response::ok().with_text("\nsh: exec: codex: not found\n\n"),
                _ => Response::ok(),
            })
        };
        let r = start_with(answer, nex_host::clis::CODEX, "p1", &Mutex::new(()), Duration::from_millis(1), Duration::from_millis(40));
        (r.map_err(|e| e.to_string()), asked)
    }

    #[test]
    fn it_runs_the_parents_cli_in_its_folder_without_its_flags() {
        let lead = session("p1", "sub-agent", 10, None);
        let up = vec![lead.clone(), session("c1", "sub-agent-2", 20, None)];
        let (started, asked) = start(vec![vec![lead], up], Response::ok().with_id("c1"));
        assert_eq!(started.as_deref(), Ok("c1"));
        let Request::Launch { argv, kind, name, cwd, parent, .. } = &asked[1] else { panic!("{asked:?}") };
        assert_eq!(argv, &["codex"]);
        assert_eq!((kind.as_deref(), cwd.as_deref(), parent.as_deref()), (Some("codex"), Some("/srv/demo"), Some("p1")));
        assert_eq!(name.as_deref(), Some("sub-agent-2"), "the other name is taken");
        assert_eq!(asked.iter().filter(|r| matches!(r, Request::List)).count(), 3, "seen alive twice once it showed something");
    }

    #[test]
    fn two_started_at_once_get_names_of_their_own() {
        let host = Mutex::new(vec![session("p1", "lead", 10, None)]);
        let answer = |request: &Request| {
            // Slow, as over ssh: without turns both would list before either launches.
            std::thread::sleep(Duration::from_millis(20));
            let mut all = host.lock().unwrap();
            Ok(match request {
                Request::List => Response::sessions(all.clone()),
                Request::Launch { name, .. } => {
                    let id = format!("c{}", all.len());
                    all.push(session(&id, name.as_deref().unwrap(), 20, None));
                    Response::ok().with_id(&id)
                }
                _ => Response::ok(),
            })
        };
        let turn = turn_on(Reach::Local);
        assert!(Arc::ptr_eq(&turn, &turn_on(Reach::Local)));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| start_with(answer, nex_host::clis::CODEX, "p1", &turn, Duration::from_millis(1), Duration::from_millis(40)).unwrap());
            }
        });
        let names: Vec<String> = host.lock().unwrap().iter().map(|s| s.name.clone()).collect();
        assert_eq!(names, ["lead", "sub-agent", "sub-agent-2"]);
    }

    #[test]
    fn one_that_shows_nothing_is_up_after_a_while() {
        let all = vec![session("p1", "lead", 10, None), session("c1", "sub-agent", 10, None)];
        assert_eq!(start(vec![all], Response::ok().with_id("c1")).0.as_deref(), Ok("c1"));
    }

    #[test]
    fn one_that_ends_at_once_says_what_it_showed_and_is_forgotten() {
        let lead = session("p1", "lead", 10, None);
        let output = vec![lead.clone(), session("c1", "sub-agent", 20, None)];
        let ended = vec![lead.clone(), session("c1", "sub-agent", 20, Some(127))];
        let (started, asked) = start(vec![vec![lead], output, ended], Response::ok().with_id("c1"));
        assert_eq!(started, Err("sh: exec: codex: not found".into()));
        assert!(matches!(asked.last(), Some(Request::Forget { id }) if id == "c1"), "{asked:?}");
        assert_eq!(last_words(" \n", 3), "it exited with code 3");
    }

    #[test]
    fn nothing_is_started_under_an_agent_that_has_ended() {
        for list in [vec![], vec![session("p1", "lead", 10, Some(0))]] {
            let (started, asked) = start(vec![list], Response::ok().with_id("c1"));
            assert!(started.is_err());
            assert_eq!(asked.len(), 1, "only looked: {asked:?}");
        }
    }

    #[test]
    fn one_whose_parent_ended_before_the_launch_is_ended_too() {
        let lead = session("p1", "lead", 10, None);
        let new = session("c1", "sub-agent", 20, None);
        let orphan = Session { parent: None, ..new.clone() };
        let over = session("p1", "lead", 10, Some(0));
        for after in [vec![orphan.clone()], vec![over, new], vec![lead.clone(), orphan]] {
            let (started, asked) = start(vec![vec![lead.clone()], after], Response::ok().with_id("c1"));
            assert_eq!(started, Err("the agent to start it under has ended".into()));
            assert!(matches!(asked.last(), Some(Request::Kill { id }) if id == "c1"), "{asked:?}");
        }
    }

    #[test]
    fn a_host_that_refuses_says_why() {
        let (started, _) = start(vec![vec![session("p1", "lead", 10, None)]], Response::error("couldn't start it: no pty"));
        assert_eq!(started, Err("couldn't start it: no pty".into()));
    }
}
