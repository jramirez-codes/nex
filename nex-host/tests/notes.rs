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
    note_run_by(None, dir, args, stdin)
}

/// The same, run by an agent whose CLI sets the variable `agent` (`None`: by you), whatever runs
/// the tests.
fn note_run_by(agent: Option<&str>, dir: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nex-host"))
        .arg("note")
        .args(args)
        .current_dir(dir)
        .env_remove("NEX_AGENT_ID")
        .env_remove("CLAUDECODE")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("PI_CODING_AGENT")
        .envs(agent.map(|var| (var, "1")))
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

#[test]
fn an_agents_edit_in_any_terminal_is_marked_and_yours_is_not() {
    let dir = nex_host::testing::tmp("note-cli-fresh");
    assert!(note(&dir, &["new", "Plan"], "").status.success());
    assert!(note(&dir, &["edit", "plan", "--append", "-"], "mine\n").status.success());
    for (i, var) in ["CLAUDECODE", "CODEX_THREAD_ID", "PI_CODING_AGENT"].into_iter().enumerate() {
        let text = format!("by {var}\n");
        assert!(note_run_by(Some(var), &dir, &["edit", "plan", "--append", "-"], &text).status.success());
        assert!(note(&dir, &["edit", "plan", "--append", "-"], &format!("mine {i}\n")).status.success());
    }
    let (text, note) = nex_host::notes::read_with_note(&dir, "plan.md").unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let marked: Vec<&str> = note.unwrap().fresh.iter().map(|f| lines[f.line]).collect();
    assert_eq!(marked, ["by CLAUDECODE", "by CODEX_THREAD_ID", "by PI_CODING_AGENT"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_agents_change_never_wipes_out_what_you_wrote_meanwhile() {
    let dir = nex_host::testing::tmp("note-cli-base");
    let agent = |args: &[&str], stdin: &str| note_run_by(Some("CLAUDECODE"), &dir, args, stdin);
    assert!(note(&dir, &["new", "Plan", "-"], "one\n").status.success());
    let base = |shown: &Output| {
        let said = err(shown);
        said.split("--base ").nth(1).and_then(|s| s.split(' ').next()).unwrap_or_else(|| panic!("no version in {said:?}")).to_string()
    };
    let shown = agent(&["show", "plan"], "");
    assert_eq!(out(&shown), "# Plan\n\none\n", "the text alone");
    assert_eq!(err(&note(&dir, &["show", "plan"], "")), "", "nothing about it to you");

    assert!(note(&dir, &["edit", "plan", "--append", "-"], "mine\n").status.success());
    let old = base(&shown);
    let refused = agent(&["edit", "plan", "--base", &old, "-"], "# Plan\n\n1\n");
    assert!(!refused.status.success());
    assert!(err(&refused).contains("has changed since you read it"), "{}", err(&refused));
    assert_eq!(out(&note(&dir, &["show", "plan"], "")), "# Plan\n\none\nmine\n");

    let new = base(&agent(&["show", "plan"], ""));
    let saved = agent(&["edit", "plan", "--base", &new, "-"], "# Plan\n\n1\nmine\n");
    assert!(saved.status.success(), "{}", err(&saved));
    assert_eq!(out(&note(&dir, &["show", "plan"], "")), "# Plan\n\n1\nmine\n");
    assert!(!agent(&["edit", "plan", "--append", "--base", &new, "-"], "x").status.success(), "one or the other");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The command `note show` and a refused `note edit` print can be run as it is, in a shell.
#[test]
#[cfg(unix)]
fn the_commands_told_to_an_agent_work_in_any_folder_and_for_any_name() {
    let (dir, other) = (nex_host::testing::tmp("note-cli-quote"), nex_host::testing::tmp("note cli other"));
    for dir in [&dir, &other] {
        assert!(note(dir, &["new", "Plan"], "").status.success());
    }
    let odd = "it's $(touch ran).md";
    std::fs::write(nex_host::notes::notes_dir(&other).join(odd), "# Odd\n").unwrap();
    std::fs::write(nex_host::notes::notes_dir(&other).join("--x.md"), "# Dashes\n").unwrap();
    let cwd = other.to_str().unwrap();
    let run = |command: &str, stdin: &str| {
        let bin = Path::new(env!("CARGO_BIN_EXE_nex-host")).parent().unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let mut child = Command::new("sh")
            .args(["-c", command])
            .current_dir(&dir)
            .env("PATH", path)
            .env_remove("NEX_AGENT_ID")
            .env("CLAUDECODE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    };
    for (name, title) in [("plan", "# Plan"), (odd, "# Odd"), ("dashes", "# Dashes")] {
        let shown = note_run_by(Some("CLAUDECODE"), &dir, &["show", name, "--cwd", cwd], "");
        let said = err(&shown);
        let edit = said.trim().strip_prefix("(to change this note: ").and_then(|s| s.strip_suffix(')')).unwrap_or_else(|| panic!("{said:?}"));
        // With another version it is refused, and says how to read the note.
        let version = edit.split("--base ").nth(1).and_then(|s| s.split(' ').next()).unwrap();
        let refused = err(&run(&edit.replace(version, "0"), "x"));
        let show = refused.split('`').nth(1).unwrap_or_else(|| panic!("{refused:?}"));
        assert_eq!(out(&run(show, "")), out(&shown), "{show}");
        let saved = run(edit, &format!("{title}\nnew\n"));
        assert!(saved.status.success(), "{edit}: {}", err(&saved));
    }
    assert_eq!(out(&note(&dir, &["show", "plan"], "")), "# Plan\n", "the note of that name here");
    assert!(!dir.join("ran").exists());
    for dir in [&dir, &other] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn an_agent_moves_an_item_and_only_it_is_marked() {
    const PLAN: &str = "## Scheduled\n\n- [ ] first\n- [ ] second\n\n## My Ideas\n\n- [ ] glass\n- [ ] moved\n  - why\n  - how\n- [ ] last\n";
    const SECTION: &str =
        "# Plan\n\n## Scheduled\n\n- [ ] first\n- [ ] second\n- [ ] moved\n  - why\n  - how\n\n## My Ideas\n\n- [ ] glass\n- [ ] last\n";
    const REORDER: &str =
        "# Plan\n\n## Scheduled\n\n- [ ] first\n- [ ] second\n\n## My Ideas\n\n- [ ] moved\n  - why\n  - how\n- [ ] glass\n- [ ] last\n";
    let marked = |dir: &Path| -> Vec<String> {
        let (text, note) = nex_host::notes::read_with_note(dir, "plan.md").unwrap();
        let lines: Vec<&str> = text.lines().collect();
        note.unwrap().fresh.iter().map(|f| lines[f.line].to_string()).collect()
    };
    let moved = ["- [ ] moved", "  - why", "  - how"];
    let (edited, written) = (nex_host::testing::tmp("note-cli-moved"), nex_host::testing::tmp("note-cli-moved-file"));
    for dir in [&edited, &written] {
        let made = note(dir, &["new", "Plan", "-"], PLAN);
        assert!(made.status.success(), "{}", err(&made));
        assert_eq!(marked(dir), Vec::<String>::new());
    }

    let saved = note_run_by(Some("CLAUDECODE"), &edited, &["edit", "plan", "-"], SECTION);
    assert!(saved.status.success(), "{}", err(&saved));
    assert_eq!(marked(&edited), moved);

    std::fs::write(nex_host::notes::notes_dir(&written).join("plan.md"), REORDER).unwrap();
    assert_eq!(marked(&written), moved);
    for dir in [&edited, &written] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
