use super::*;
use serde_json::json;

fn term(cwd: &str) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind: PaneKind::Terminal,
        cwd: Some(cwd.into()),
        font_size: None,
        command: None,
        sticky: None,
        note: None,
        note_host: None,
    })
}

fn split(axis: Axis, ratio: f32, a: PaneNode, b: PaneNode) -> PaneNode {
    PaneNode::Split { axis, ratio, a: Box::new(a), b: Box::new(b) }
}

fn tab(root: PaneNode) -> TabState {
    TabState { root, focused: 0, zoomed: false }
}

fn note_leaf(cwd: &str, file: &str) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind: PaneKind::Note,
        cwd: Some(cwd.into()),
        font_size: None,
        command: None,
        sticky: None,
        note: Some(file.into()),
        note_host: None,
    })
}

fn one_tab(root: Value) -> String {
    json!({ "version": 1, "tabs": [{ "root": root }] }).to_string()
}

#[test]
fn a_note_leaf_round_trips_with_its_folder_and_file() {
    let root = PaneNode::Split { axis: Axis::Horizontal, ratio: 0.5, a: Box::new(term("/a")), b: Box::new(note_leaf("/work/demo", "plan.md")) };
    let s = Session { tabs: vec![tab(root)], active: 0, explorer: None, explorer_active: false };
    let json = s.to_json();
    assert!(json.contains("\"kind\": \"note\"") || json.contains("\"kind\":\"note\""), "{json}");
    assert!(json.contains("\"note\"") && json.contains("plan.md") && json.contains("/work/demo"), "{json}");
    assert_eq!(json.matches("\"note\":").count(), 1, "only note leaves have a file");
    assert_eq!(Session::from_json(&json).unwrap(), s);
}

#[test]
fn a_note_leaf_without_a_good_file_is_dropped() {
    let leaf = |note: Value| json!({ "kind": "note", "cwd": "/work/demo", "note": note });
    let split = |note: Value| json!({ "axis": "horizontal", "ratio": 0.5, "a": { "kind": "terminal", "cwd": "/a" }, "b": leaf(note) });
    // A good file keeps both leaves; a bad one leaves the sibling alone... as a dropped branch.
    let good = Session::from_json(&one_tab(split(json!("plan.md")))).unwrap();
    assert_eq!(good.tabs[0].root.leaves().len(), 2);
    for bad in [json!("../x.md"), json!("a/b.md"), json!("plan.txt"), json!(".md"), json!(7), json!(null)] {
        // The note leaf alone: nothing is left of the tab.
        assert!(Session::from_json(&one_tab(leaf(bad.clone()))).is_err(), "{bad}");
    }
    let missing = json!({ "kind": "note", "cwd": "/work/demo" });
    assert!(Session::from_json(&one_tab(missing)).is_err());
    // A file on another kind of pane is ignored.
    let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "cwd": "/a", "note": "plan.md" }))).unwrap();
    assert!(matches!(&s.tabs[0].root, PaneNode::Leaf(p) if p.note.is_none()));
}

#[test]
fn sessions_from_before_notes_still_load() {
    let s = Session::from_json(&one_tab(json!({ "kind": "diff", "cwd": "/work" }))).unwrap();
    assert!(matches!(&s.tabs[0].root, PaneNode::Leaf(p) if p.kind == PaneKind::Diff && p.note.is_none()));
}

#[test]
fn sticky_round_trips_and_defaults_off() {
    let pinned = PaneNode::Leaf(PaneState {
        kind: PaneKind::Terminal,
        cwd: Some("/s".into()),
        font_size: None,
        command: None,
        sticky: Some(0),
        note: None,
        note_host: None,
    });
    let split = |x| PaneNode::Split { axis: Axis::Horizontal, ratio: 0.6, a: Box::new(x), b: Box::new(pinned.clone()) };
    let s = Session { tabs: vec![tab(split(term("/a"))), tab(split(term("/b")))], active: 0, explorer: None, explorer_active: false };
    let json = s.to_json();
    assert_eq!(json.matches("\"sticky\"").count(), 2, "only sticky leaves say so");
    assert_eq!(Session::from_json(&json).unwrap(), s);
}

#[test]
fn several_pins_round_trip_and_an_unnumbered_one_is_the_first() {
    let pin = |n| {
        PaneNode::Leaf(PaneState {
            kind: PaneKind::Terminal,
            cwd: None,
            font_size: None,
            command: None,
            sticky: Some(n),
            note: None,
            note_host: None,
        })
    };
    let split = |a, b| PaneNode::Split { axis: Axis::Horizontal, ratio: 0.5, a: Box::new(a), b: Box::new(b) };
    let s = Session { tabs: vec![tab(split(term("/a"), split(pin(0), pin(1))))], active: 0, explorer: None, explorer_active: false };
    let json = s.to_json();
    assert_eq!(json.matches("\"pin\"").count(), 1, "the first pin isn't numbered");
    assert_eq!(Session::from_json(&json).unwrap(), s);
    // `"sticky": false` with a stray number is not pinned.
    let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "sticky": false, "pin": 3 }))).unwrap();
    assert!(matches!(&s.tabs[0].root, PaneNode::Leaf(p) if p.sticky.is_none()));
}

#[test]
fn round_trip() {
    let s = Session {
        tabs: vec![
            tab(term("/a")),
            TabState {
                root: PaneNode::Leaf(PaneState {
                    kind: PaneKind::Terminal,
                    cwd: None,
                    font_size: Some(18.5),
                    command: None,
                    sticky: None,
                    note: None,
                    note_host: None,
                }),
                focused: 0,
                zoomed: true,
            },
        ],
        active: 1,
        explorer: None,
        explorer_active: false,
    };
    assert_eq!(Session::from_json(&s.to_json()).unwrap(), s);
    assert!(s.to_json().contains("\"version\": 1"));
}

#[test]
fn commands_round_trip() {
    let cmd = |c: &[&str]| Some(c.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let leaf = |command| {
        PaneNode::Leaf(PaneState {
            kind: PaneKind::Terminal,
            cwd: Some("/a".into()),
            font_size: None,
            command,
            sticky: None,
            note: None,
            note_host: None,
        })
    };
    let s = Session {
        tabs: vec![tab(split(Axis::Horizontal, 0.5, leaf(cmd(&["npm", "run", "dev"])), leaf(cmd(&["echo", "a b", "it's"]))))],
        active: 0,
        explorer: None,
        explorer_active: false,
    };
    assert_eq!(Session::from_json(&s.to_json()).unwrap(), s);
    // A pane at its prompt saves no command at all.
    assert!(!Session { tabs: vec![tab(term("/a"))], ..s.clone() }.to_json().contains("command"));
}

#[test]
fn bad_commands_are_dropped() {
    let command = |c: Value| {
        let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "command": c }))).unwrap();
        s.tabs[0].root.leaves()[0].command.clone()
    };
    assert_eq!(command(json!(["ls", "-l"])), Some(vec!["ls".to_string(), "-l".to_string()]));
    assert_eq!(command(json!([])), None);
    assert_eq!(command(json!([""])), None);
    assert_eq!(command(json!("npm run dev")), None);
    assert_eq!(command(json!(["ls", 3])), None);
    assert_eq!(command(json!(vec!["x"; COMMAND_MAX_ARGS + 1])), None);
    assert_eq!(command(json!(["x".repeat(COMMAND_MAX_BYTES + 1)])), None);
    assert_eq!(command(Value::Null), None);
    // Explorers never run anything.
    let j = one_tab(json!({ "kind": "explorer", "cwd": "/x", "command": ["rm", "-rf", "/"] }));
    assert_eq!(Session::from_json(&j).unwrap().tabs[0].root.leaves()[0].command, None);
}

#[test]
fn nested_splits_round_trip() {
    let root = split(Axis::Horizontal, 0.3, term("/a"), split(Axis::Vertical, 0.6, term("/b"), split(Axis::Horizontal, 0.5, term("/c"), term("/d"))));
    let s = Session { tabs: vec![TabState { root, focused: 2, zoomed: false }], active: 0, explorer: None, explorer_active: false };
    let back = Session::from_json(&s.to_json()).unwrap();
    assert_eq!(back, s);
    let cwds: Vec<_> = back.tabs[0].root.leaves().iter().map(|p| p.cwd.clone().unwrap()).collect();
    assert_eq!(cwds, ["/a", "/b", "/c", "/d"].map(PathBuf::from));
}

#[test]
fn explorer_tab_round_trip() {
    let ex = |d: &str| {
        PaneNode::Leaf(PaneState {
            kind: PaneKind::Explorer,
            cwd: Some(d.into()),
            font_size: None,
            command: None,
            sticky: None,
            note: None,
            note_host: None,
        })
    };
    let s = Session {
        tabs: vec![tab(term("/a"))],
        active: 0,
        explorer: Some(TabState { root: split(Axis::Horizontal, 0.5, ex("/x"), ex("/y")), focused: 1, zoomed: false }),
        explorer_active: true,
    };
    assert_eq!(Session::from_json(&s.to_json()).unwrap(), s);
}

#[test]
fn explorer_only_is_valid_and_active() {
    let j = json!({ "version": 1, "tabs": [], "explorer": { "root": { "kind": "explorer", "cwd": "/x" } } });
    let s = Session::from_json(&j.to_string()).unwrap();
    assert!(s.tabs.is_empty());
    assert!(s.explorer_active);
}

#[test]
fn invalid_tabs_are_dropped() {
    let j = json!({ "version": 1, "active": 1, "tabs": [
        { "root": { "kind": "nope" } },
        { "root": { "axis": "diagonal", "ratio": 0.5, "a": { "kind": "terminal" }, "b": { "kind": "terminal" } } },
        { "root": { "axis": "vertical", "ratio": 0.5, "a": { "kind": "terminal" } } },
        { "root": { "axis": "vertical", "ratio": "half", "a": { "kind": "terminal" }, "b": { "kind": "terminal" } } },
        { "root": { "kind": "terminal", "cwd": 5 } },
        { "nothing": true },
        7,
        { "root": { "kind": "terminal", "cwd": "/ok" } },
    ]});
    let s = Session::from_json(&j.to_string()).unwrap();
    assert_eq!(s.tabs, vec![tab(term("/ok"))]);
    assert_eq!(s.active, 0);
}

#[test]
fn ratio_is_clamped() {
    for (given, want) in [(0.0, 0.05), (-3.0, 0.05), (1.0, 0.95), (7.0, 0.95), (0.4, 0.4)] {
        let j = one_tab(json!({ "axis": "horizontal", "ratio": given, "a": { "kind": "terminal" }, "b": { "kind": "terminal" } }));
        let s = Session::from_json(&j).unwrap();
        let PaneNode::Split { ratio, .. } = s.tabs[0].root else { panic!("not a split") };
        assert_eq!(ratio, want, "ratio {given}");
    }
}

#[test]
fn font_size_is_clamped() {
    for (given, want) in [(1.0, 6.0), (500.0, 72.0), (13.0, 13.0)] {
        let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "font_size": given }))).unwrap();
        assert_eq!(s.tabs[0].root.leaves()[0].font_size, Some(want));
    }
    let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "font_size": null }))).unwrap();
    assert_eq!(s.tabs[0].root.leaves()[0].font_size, None);
}

#[test]
fn focused_and_active_are_clamped() {
    let j = json!({ "version": 1, "active": 9, "tabs": [
        { "root": { "kind": "terminal" } },
        { "focused": 5, "root": { "axis": "vertical", "ratio": 0.5, "a": { "kind": "terminal" }, "b": { "kind": "terminal" } } },
    ]});
    let s = Session::from_json(&j.to_string()).unwrap();
    assert_eq!(s.active, 1);
    assert_eq!(s.tabs[1].focused, 1);
}

#[test]
fn explorer_active_needs_an_explorer() {
    let j = json!({ "version": 1, "explorer_active": true, "tabs": [{ "root": { "kind": "terminal" } }] });
    assert!(!Session::from_json(&j.to_string()).unwrap().explorer_active);
}

#[test]
fn empty_cwd_is_none() {
    let s = Session::from_json(&one_tab(json!({ "kind": "terminal", "cwd": "" }))).unwrap();
    assert_eq!(s.tabs[0].root.leaves()[0].cwd, None);
}

#[test]
fn nothing_to_restore_is_an_error() {
    assert!(Session::from_json(r#"{"version":1,"tabs":[]}"#).is_err());
    assert!(Session::from_json(r#"{"version":1}"#).is_err());
    assert!(Session::from_json(r#"{"version":1,"tabs":[{"root":{"kind":"x"}}]}"#).is_err());
}

#[test]
fn wrong_or_missing_version_is_an_error() {
    let tabs = r#""tabs":[{"root":{"kind":"terminal"}}]"#;
    assert!(Session::from_json(&format!(r#"{{"version":2,{tabs}}}"#)).is_err());
    assert!(Session::from_json(&format!(r#"{{"version":"1",{tabs}}}"#)).is_err());
    assert!(Session::from_json(&format!(r#"{{{tabs}}}"#)).is_err());
    assert!(Session::from_json(&format!(r#"{{"version":1,{tabs}}}"#)).is_ok());
}

#[test]
fn garbage_is_an_error() {
    for s in ["", "   ", "null", "[]", "42", "{", "not json", "\u{0}\u{1}", r#"{"version":1,"tabs":"x"}"#] {
        assert!(Session::from_json(s).is_err(), "{s:?}");
    }
}

#[test]
fn absurdly_deep_tree_is_dropped() {
    let mut node = json!({ "kind": "terminal" });
    for _ in 0..200 {
        node = json!({ "axis": "vertical", "ratio": 0.5, "a": node, "b": { "kind": "terminal" } });
    }
    assert!(Session::from_json(&one_tab(node)).is_err());
}

#[test]
fn floats_are_written_short() {
    let s = Session {
        tabs: vec![TabState {
            root: split(
                Axis::Vertical,
                0.6,
                PaneNode::Leaf(PaneState {
                    kind: PaneKind::Terminal,
                    cwd: None,
                    font_size: Some(13.3),
                    command: None,
                    sticky: None,
                    note: None,
                    note_host: None,
                }),
                term("/b"),
            ),
            focused: 0,
            zoomed: false,
        }],
        active: 0,
        explorer: None,
        explorer_active: false,
    };
    let j = s.to_json();
    let v: Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["tabs"][0]["root"]["ratio"].to_string(), "0.6");
    assert_eq!(v["tabs"][0]["root"]["a"]["font_size"].to_string(), "13.3");
    assert!(!j.contains("0.6000000"), "{j}");
    assert_eq!(Session::from_json(&j).unwrap(), s);
}

#[test]
fn short_f32_reads_back_exactly() {
    for x in [0.05f32, 0.1, 0.3, 1.0 / 3.0, 0.5, 0.6, 0.95, 6.0, 13.3, 72.0] {
        assert_eq!(short_f32(x).as_f64().unwrap() as f32, x);
    }
    assert_eq!(short_f32(0.6).as_f64(), Some(0.6));
    assert_eq!(short_f32(f32::NAN), Value::Null);
}

#[cfg(unix)]
#[test]
fn lock_is_exclusive_and_released_on_drop() {
    let dir = std::env::temp_dir().join(format!("nex-session-lock-test-{}", std::process::id()));
    let path = dir.join("nex").join("session.json");
    let first = try_lock_at(&path).unwrap();
    assert!(first._file.is_some());
    assert!(dir.join("nex").join("session.json.lock").exists());
    assert!(try_lock_at(&path).is_none());
    drop(first);
    assert!(try_lock_at(&path).unwrap()._file.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_load_clear() {
    let dir = std::env::temp_dir().join(format!("nex-session-test-{}", std::process::id()));
    let path = dir.join("nex").join("session.json");
    let s = Session { tabs: vec![tab(term("/a"))], active: 0, explorer: None, explorer_active: false };
    assert_eq!(load_from(&path), None);
    save_to(&path, &s).unwrap();
    assert!(!path.with_extension(format!("json.{}.tmp", std::process::id())).exists());
    assert_eq!(load_from(&path), Some(s));
    std::fs::write(&path, "garbage").unwrap();
    assert_eq!(load_from(&path), None);
    clear_at(&path);
    assert!(!path.exists());
    clear_at(&path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_write_with_an_older_ticket_is_skipped() {
    let dir = std::env::temp_dir().join(format!("nex-session-tickets-{}", std::process::id()));
    let path = dir.join("session.json");
    let s = Session { tabs: vec![tab(term("/a"))], active: 0, explorer: None, explorer_active: false };
    let (older, newer) = (write_ticket(), write_ticket());
    assert!(save_json_to(&path, newer, &s.to_json()).unwrap());
    assert!(!save_json_to(&path, older, "stale").unwrap(), "an older snapshot never overwrites a newer one");
    assert_eq!(load_from(&path), Some(s));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Golden files: what the file looks like on disk. Never edit these to make a test pass.

fn leaf(kind: PaneKind, cwd: Option<&str>, font_size: Option<f32>, command: Option<&[&str]>, sticky: Option<u32>) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind,
        cwd: cwd.map(PathBuf::from),
        font_size,
        command: command.map(|c| c.iter().map(|s| s.to_string()).collect()),
        sticky,
        note: None,
        note_host: None,
    })
}

fn tab_with(root: PaneNode, focused: usize, zoomed: bool) -> TabState {
    TabState { root, focused, zoomed }
}

/// The sessions behind the golden files, by file name.
fn golden_sessions() -> Vec<(&'static str, Session)> {
    use Axis::{Horizontal as H, Vertical as V};
    let a = Session { tabs: vec![tab_with(term("/home/user"), 0, false)], active: 0, explorer: None, explorer_active: false };
    let b = Session {
        tabs: vec![
            tab_with(split(H, 0.3, term("/a"), split(V, 0.6, term("/b"), split(H, 1.0 / 3.0, term("/c"), term("/d")))), 2, true),
            tab_with(
                split(V, 0.5, leaf(PaneKind::Terminal, Some("/e"), Some(13.5), None, None), leaf(PaneKind::Terminal, None, Some(18.0), None, None)),
                1,
                false,
            ),
            tab_with(term("/f"), 0, true),
        ],
        active: 1,
        explorer: None,
        explorer_active: false,
    };
    let c = Session {
        tabs: vec![tab_with(term("/work"), 0, false)],
        active: 0,
        explorer: Some(tab_with(
            split(
                H,
                0.25,
                leaf(PaneKind::Explorer, Some("/home/user"), None, None, None),
                split(V, 0.7, leaf(PaneKind::Diff, Some("/work"), Some(12.0), None, None), leaf(PaneKind::Agents, None, None, None, None)),
            ),
            1,
            false,
        )),
        explorer_active: true,
    };
    let sticky = |n| leaf(PaneKind::Terminal, Some("/pinned"), None, None, Some(n));
    let d = Session {
        tabs: vec![
            tab_with(split(H, 0.6, term("/one"), sticky(0)), 0, false),
            tab_with(split(V, 0.4, sticky(2), split(H, 0.5, term("/two"), sticky(0))), 1, false),
        ],
        active: 0,
        explorer: None,
        explorer_active: false,
    };
    let e = Session {
        tabs: vec![tab_with(
            split(
                H,
                0.5,
                split(
                    V,
                    0.5,
                    leaf(PaneKind::Terminal, Some("/my projects/ünï côdé/日本語"), None, Some(&["npm", "run", "dev"]), None),
                    leaf(PaneKind::Terminal, Some("/quote\"s/and\\slashes"), None, Some(&["echo", "a b", "it's", "say \"hi\"", "é"]), Some(1)),
                ),
                split(
                    V,
                    0.5,
                    leaf(PaneKind::Explorer, Some("/x"), None, Some(&["not", "written"]), None),
                    split(
                        H,
                        0.5,
                        leaf(PaneKind::Diff, None, None, Some(&["git", "diff"]), None),
                        leaf(PaneKind::Agents, Some("/agents"), None, Some(&["claude"]), None),
                    ),
                ),
            ),
            3,
            false,
        )],
        active: 0,
        explorer: None,
        explorer_active: false,
    };
    vec![("a_single_terminal", a), ("b_nested_splits", b), ("c_explorer_diff_agents", c), ("d_sticky_leaves", d), ("e_commands_and_odd_paths", e)]
}

const GOLDEN: [(&str, &str); 5] = [
    ("a_single_terminal", include_str!("../fixtures/a_single_terminal.json")),
    ("b_nested_splits", include_str!("../fixtures/b_nested_splits.json")),
    ("c_explorer_diff_agents", include_str!("../fixtures/c_explorer_diff_agents.json")),
    ("d_sticky_leaves", include_str!("../fixtures/d_sticky_leaves.json")),
    ("e_commands_and_odd_paths", include_str!("../fixtures/e_commands_and_odd_paths.json")),
];

#[test]
fn to_json_matches_the_golden_files() {
    let sessions = golden_sessions();
    assert_eq!(sessions.len(), GOLDEN.len());
    for ((name, session), (golden_name, golden)) in sessions.iter().zip(GOLDEN) {
        assert_eq!(*name, golden_name);
        assert_eq!(session.to_json(), golden, "{name}");
    }
}

#[test]
fn golden_files_read_back() {
    for ((name, mut session), (_, golden)) in golden_sessions().into_iter().zip(GOLDEN) {
        // Only terminals keep a command, so the one on an explorer, diff or agents pane isn't written.
        for t in &mut session.tabs {
            drop_commands_of_other_panes(&mut t.root);
        }
        assert_eq!(Session::from_json(golden).as_ref(), Ok(&session), "{name}");
    }
}

fn drop_commands_of_other_panes(n: &mut PaneNode) {
    match n {
        PaneNode::Leaf(p) if p.kind != PaneKind::Terminal => p.command = None,
        PaneNode::Leaf(_) => {}
        PaneNode::Split { a, b, .. } => {
            drop_commands_of_other_panes(a);
            drop_commands_of_other_panes(b);
        }
    }
}

#[test]
fn old_and_messy_files_read_as_before() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/session/fixtures/inputs");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let input = std::fs::read_to_string(&path).unwrap();
        let expected = std::fs::read_to_string(path.with_extension("expected")).unwrap();
        assert_eq!(format!("{:?}\n", Session::from_json(&input)), expected, "{}", path.display());
        checked += 1;
    }
    assert!(checked >= 50, "only {checked} input files found");
}

#[test]
fn a_split_too_deep_is_dropped_but_its_siblings_stay() {
    let deep = |n: usize| {
        let mut node = json!({ "kind": "terminal" });
        for _ in 0..n {
            node = json!({ "axis": "vertical", "ratio": 0.5, "a": node, "b": { "kind": "terminal" } });
        }
        node
    };
    let j = json!({ "version": 1, "tabs": [
        { "root": deep(MAX_DEPTH + 1) },
        { "root": { "kind": "terminal", "cwd": "/sibling" } },
        { "root": deep(MAX_DEPTH) },
    ]});
    let s = Session::from_json(&j.to_string()).unwrap();
    assert_eq!(s.tabs.len(), 2);
    assert_eq!(s.tabs[0], tab(term("/sibling")));
    assert_eq!(s.tabs[1].root.leaves().len(), MAX_DEPTH + 1);
}

#[test]
fn a_repeated_key_keeps_its_last_value() {
    let s = Session::from_json(r#"{"version":1,"tabs":[{"root":{"kind":"terminal","cwd":5,"cwd":"/good"}}]}"#).unwrap();
    assert_eq!(s.tabs, vec![tab(term("/good"))]);
}

fn remote_target() -> crate::remote::SshTarget {
    crate::remote::SshTarget { opts: vec!["-p".into(), "2222".into()], destination: "user@example-host".into() }
}

#[test]
fn a_remote_note_leaf_round_trips_with_its_host() {
    let leaf = PaneNode::Leaf(PaneState {
        kind: PaneKind::Note,
        cwd: Some("/home/user/project".into()),
        font_size: None,
        command: None,
        sticky: None,
        note: Some("plan.md".into()),
        note_host: Some(remote_target()),
    });
    let s = Session { tabs: vec![tab(leaf)], active: 0, explorer: None, explorer_active: false };
    let json = s.to_json();
    assert!(json.contains("\"note_host\""), "{json}");
    assert!(json.find("\"destination\"").unwrap() < json.find("\"opts\"").unwrap(), "{json}");
    assert_eq!(Session::from_json(&json).unwrap(), s);
}

#[test]
fn a_note_leaf_with_a_bad_host_is_dropped() {
    // A tab whose only leaf is the note: dropped with it, the other tab stays.
    let with = |host: Value| {
        let note = json!({ "kind": "note", "cwd": "/work/demo", "note": "plan.md", "note_host": host });
        let text = json!({ "version": 1, "tabs": [{ "root": { "kind": "terminal", "cwd": "/a" } }, { "root": note }] }).to_string();
        Session::from_json(&text).unwrap().tabs.len()
    };
    assert_eq!(with(json!({ "destination": "example-host", "opts": [] })), 2);
    for bad in [
        json!({ "destination": "-oProxyCommand=x", "opts": [] }),
        json!({ "destination": "", "opts": [] }),
        json!({ "opts": [] }),
        json!({ "destination": "example-host", "opts": ["-o\nx"] }),
        json!({ "destination": "example-host", "opts": [3] }),
        json!({ "destination": "example-host", "opts": "-p" }),
        json!(3),
        json!(["example-host"]),
    ] {
        assert_eq!(with(bad.clone()), 1, "{bad}");
    }
}

#[test]
fn note_host_on_a_terminal_leaf_is_ignored() {
    let leaf = json!({ "kind": "terminal", "cwd": "/a", "note_host": { "destination": "example-host", "opts": [] } });
    let s = Session::from_json(&one_tab(leaf)).unwrap();
    assert_eq!(s.tabs[0].root, term("/a"));
    let bad = json!({ "kind": "terminal", "cwd": "/a", "note_host": 3 });
    assert_eq!(Session::from_json(&one_tab(bad)).unwrap().tabs[0].root, term("/a"));
}

#[test]
fn a_local_note_leafs_json_has_no_note_host() {
    let s = Session { tabs: vec![tab(note_leaf("/work/demo", "plan.md"))], active: 0, explorer: None, explorer_active: false };
    assert!(!s.to_json().contains("note_host"));
}
