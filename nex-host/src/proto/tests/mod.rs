//! The protocol's tests, by message family. Start with `pinned.rs`: the exact lines on the
//! wire today, from the files in `../fixtures/`.
//!
//! ```text
//! pinned.rs          today's request and response lines, byte for byte
//! older_versions.rs  what older (and newer) versions send still parses
//! requests.rs        how requests look as JSON, and their framing
//! responses.rs       responses and the failures read from them
//! sessions.rs        a session's JSON, status and title
//! ```
//!
//! This file has the sample values more than one of them uses.

mod older_versions;
mod pinned;
mod requests;
mod responses;
mod sessions;

use crate::notes::{Author, Note};
use crate::proto::*;

fn session() -> Session {
    Session {
        id: "a1b2c3d4".into(),
        kind: "claude".into(),
        name: "nex".into(),
        cwd: "/home/u/code/nex".into(),
        argv: vec!["claude".into()],
        pid: 42,
        started: 1_000,
        title: None,
        bell: false,
        attached: false,
        last_output: 0,
        last_input: 0,
        exit: None,
        claude: None,
        running: None,
        status: Status::Idle,
        parent: None,
        role: None,
        last_message: 0,
        subagents: Vec::new(),
        limited: Vec::new(),
    }
}

/// A [`Payload`] with every field set.
fn payload() -> Payload {
    Payload {
        body: "Two issues.\nSee below.".into(),
        reply_to: Some("m9".into()),
        verdict: Some(Verdict::Changes),
        files: vec!["src/cli.rs".into()],
        pr: Some("42".into()),
    }
}

/// A [`Session`] with every field set.
fn full_session() -> Session {
    Session {
        title: Some("✳ Fix the tests".into()),
        bell: true,
        attached: true,
        last_output: 2_000,
        last_input: 1_500,
        exit: Some(0),
        claude: Some(Claude {
            session_id: Some("5f0c".into()),
            name: Some("fix-tests".into()),
            status: Some("idle".into()),
            cwd: Some("/home/u/code/nex".into()),
        }),
        running: Some("claude".into()),
        status: Status::Exited,
        parent: Some("e5f6a7b8".into()),
        role: Some("review".into()),
        last_message: 1_800,
        subagents: vec![SubAgent { id: "t1".into(), name: "Find the bug".into(), role: Some("Explore".into()), started: 1_200, done: true }],
        ..session()
    }
}

/// A [`Note`] with every field set.
fn full_note() -> Note {
    Note {
        file: "plan.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 4_000,
        edited_by: Some(Author::Agent { name: "builder".into(), cli: Some("claude".into()) }),
        edited_at: 5_000,
        checked: 1,
        boxes: 3,
        fresh: Vec::new(),
    }
}

/// A fixture file's lines, each with the name the `# ` line before it gives. A `# ` line
/// with no JSON after it is a note.
fn fixtures(text: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut name = None;
    for line in text.lines().filter(|l| !l.is_empty()) {
        if let Some(comment) = line.strip_prefix("# ") {
            name = Some(comment.to_string());
        } else {
            let name = name.take().unwrap_or_else(|| panic!("a fixture with no name: {line}"));
            assert!(found.iter().all(|(n, _)| *n != name), "two fixtures named {name}");
            found.push((name, line.to_string()));
        }
    }
    found
}

/// The value `table` has for the fixture `name`.
fn value<'a, T>(table: &'a [(&str, T)], name: &str) -> &'a T {
    &table.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no value for the fixture {name}")).1
}
