//! What loading drops, clamps or rejects.

use super::*;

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
