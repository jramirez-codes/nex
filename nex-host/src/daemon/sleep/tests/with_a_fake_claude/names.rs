//! The name its CLI gave an agent, while it sleeps and wakes.

use super::*;

const NAME: &str = "Project Name (dev)";

/// What the CLI calls its conversation from its next start.
fn call_it(fake: &Fake, name: &str) {
    std::fs::write(fake.dir.join("name"), name).unwrap();
}

fn listed(state: &State, id: &str) -> Session {
    state.sessions().into_iter().find(|s| s.id == id).expect("listed")
}

fn wait_for_name(state: &State, id: &str, name: &str) {
    wait_for("its name", WAKE, || listed(state, id).name == name);
}

/// Send `request` to the daemon over a connection of its own, and give its answer's first line.
fn ask(state: &Arc<State>, request: serde_json::Value) -> String {
    let (mut client, server) = UnixStream::pair().unwrap();
    let serving = state.clone();
    std::thread::spawn(move || crate::daemon::serve::serve(&serving, server));
    writeln!(client, "{request}").unwrap();
    let mut reply = String::new();
    BufReader::new(client).read_line(&mut reply).unwrap();
    reply
}

#[test]
fn asleep_it_keeps_its_name() {
    let state = state();
    let fake = Fake::new("name-asleep");
    call_it(&fake, NAME);
    let a = fake.start(&state, "a1", None, &[]);
    wait_for_name(&state, "a1", NAME);
    wait_for("its title", WAKE, || listed(&state, "a1").title.is_some());
    let title = listed(&state, "a1").title;
    sleep_it(&state, &a);
    let s = listed(&state, "a1");
    assert_eq!((s.name.as_str(), s.status), (NAME, Status::Sleeping));
    assert_eq!((s.claude, s.title), (None, title));
    kill_all(&state);
}

#[test]
fn going_to_sleep_it_keeps_its_name() {
    let state = state();
    let fake = Fake::new("name-dozing");
    call_it(&fake, NAME);
    let a = fake.start(&state, "a1", None, &[]);
    wait_for_name(&state, "a1", NAME);
    assert!(a.doze(a.rest(now_ms()).unwrap()));
    assert_eq!(listed(&state, "a1").name, NAME);
    kill_all(&state);
}

#[test]
fn waking_it_keeps_its_name() {
    let state = state();
    let fake = Fake::new("name-waking");
    call_it(&fake, NAME);
    let a = fake.start(&state, "a1", None, &[("FAKE_SLOW", "2")]);
    wait_for_name(&state, "a1", NAME);
    sleep_it(&state, &a);
    a.wake().unwrap();
    let s = a.session(now_ms());
    assert_eq!((s.name.as_str(), s.claude, s.title), (NAME, None, None));
    wait_for("its session file", WAKE, || a.session(now_ms()).claude.is_some());
    assert_eq!(listed(&state, "a1").name, NAME);
    kill_all(&state);
}

#[test]
fn renamed_while_asleep_it_takes_the_new_name_once_awake() {
    let state = state();
    let fake = Fake::new("name-renamed");
    call_it(&fake, NAME);
    let a = fake.start(&state, "a1", None, &[]);
    wait_for_name(&state, "a1", NAME);
    sleep_it(&state, &a);
    call_it(&fake, "Another Name");
    a.wake().unwrap();
    wait_for_name(&state, "a1", "Another Name");
    kill_all(&state);
}

#[test]
fn never_named_it_keeps_its_spawn_name() {
    let state = state();
    let fake = Fake::new("name-none");
    let a = fake.start(&state, "a1", None, &[]);
    assert_eq!(listed(&state, "a1").name, "a1");
    sleep_it(&state, &a);
    assert_eq!(listed(&state, "a1").name, "a1");
    a.wake().unwrap();
    assert_eq!(listed(&state, "a1").name, "a1");
    wait_for("its session file", WAKE, || a.session(now_ms()).claude.is_some());
    assert_eq!(listed(&state, "a1").name, "a1");
    kill_all(&state);
}

#[test]
fn asleep_it_is_found_by_either_name() {
    let state = state();
    let fake = Fake::new("name-found");
    call_it(&fake, NAME);
    let a = fake.start_named(&state, "a1", "helper");
    wait_for_name(&state, "a1", NAME);
    sleep_it(&state, &a);
    for who in [NAME, "helper"] {
        let reply = ask(&state, serde_json::json!({"op": "read", "id": who}));
        assert!(reply.contains("\"ok\":true") && reply.contains("\"id\":\"a1\""), "{who}: {reply}");
    }
    assert!(a.resting(), "reading doesn't wake it");
    let draft = Draft { from: None, to: NAME.into(), kind: MessageKind::Note, payload: Payload::text("wake up") };
    let (_, notes) = post(&state, draft, false).unwrap();
    assert!(notes.iter().any(|n| n.contains("was asleep")), "{notes:?}");
    wait_for("it to run again", WAKE, || fake.runs().len() == 2);
    assert!(!a.resting());
    kill_all(&state);
}
