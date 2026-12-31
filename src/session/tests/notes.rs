//! Note leaves: their folder, file and host.

use super::*;

fn note_leaf(cwd: &str, file: &str) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind: PaneKind::Note,
        cwd: Some(cwd.into()),
        font_size: None,
        command: None,
        sticky: None,
        place: None,
        note: Some(file.into()),
        note_host: None,
    })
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
        place: None,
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
