//! `nex-host note` end to end: notes made, listed, read and edited in a folder, with no
//! daemon (outside any agent, the author is `You`).
#![cfg(unix)]
// Test helpers outside `#[test]` fns, which clippy.toml's allow-unwrap-in-tests doesn't reach.
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `nex-host note ARGS` in `dir`, with `stdin` as its input.
fn note(dir: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nex-host"))
        .arg("note")
        .args(args)
        .current_dir(dir)
        .env_remove("NEX_AGENT_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn notes_are_made_listed_read_and_edited() {
    let dir = nex_host::testing::tmp("note-cli");

    let empty = note(&dir, &[], "");
    assert!(empty.status.success());
    assert!(out(&empty).starts_with("No notes in "), "{}", out(&empty));

    let made = note(&dir, &["new", "Plan", "-"], "- [ ] one\n- [x] two\n");
    assert!(made.status.success(), "{}", err(&made));
    assert!(out(&made).starts_with("Made plan.md in "), "{}", out(&made));

    let ls = out(&note(&dir, &["ls"], ""));
    let cols: Vec<&str> = ls.trim_end().split('\t').collect();
    assert_eq!(&cols[..2], ["plan.md", "Plan"], "{ls}");
    assert!(cols[2].starts_with("You "), "{ls}");
    assert_eq!(cols[3], "1/2 done", "{ls}");

    let json: serde_json::Value = serde_json::from_str(&out(&note(&dir, &["ls", "--json"], ""))).unwrap();
    assert_eq!(json[0]["edited_by"], "You");
    assert_eq!(json[0]["boxes"], 2);

    assert_eq!(out(&note(&dir, &["show", "plan"], "")), "# Plan\n\n- [ ] one\n- [x] two\n");

    let edited = note(&dir, &["edit", "plan", "--append", "-"], "- [ ] three");
    assert!(edited.status.success(), "{}", err(&edited));
    assert_eq!(out(&edited), "Saved plan.md.\n");
    assert_eq!(out(&note(&dir, &["cat", "Plan"], "")), "# Plan\n\n- [ ] one\n- [x] two\n- [ ] three");

    let missing = note(&dir, &["edit", "missing", "-"], "x");
    assert!(!missing.status.success());
    assert!(err(&missing).contains("no note \"missing\""), "{}", err(&missing));

    let bogus = note(&dir, &["bogus"], "");
    assert!(!bogus.status.success());
    assert!(err(&bogus).contains("usage: nex-host note"), "{}", err(&bogus));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn show_says_which_note_a_bare_name_picked() {
    let dir = nex_host::testing::tmp("note-cli-show");
    let made = nex_host::notes::create(&dir, "Plan", "", &nex_host::notes::Author::You, 1).unwrap();
    nex_host::notes::move_if(&dir, &made.file, &nex_host::notes::Identity::of(&made), "plans").unwrap();

    for name in ["plan", "Plan"] {
        let shown = note(&dir, &["show", name], "");
        assert_eq!(out(&shown), "# Plan\n", "{name}");
        assert_eq!(err(&shown), "plans/plan.md\n", "{name}");
    }
    for name in ["plans/plan", "plans/plan.md"] {
        let shown = note(&dir, &["show", name], "");
        assert_eq!((out(&shown).as_str(), err(&shown).as_str()), ("# Plan\n", ""), "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
