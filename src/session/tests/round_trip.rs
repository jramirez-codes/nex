//! What is saved reads back the same: tabs, splits, commands, the explorer, pins, and
//! numbers written short.

use super::*;
use crate::pane::Direction;

#[test]
fn sticky_round_trips_and_defaults_off() {
    let pinned = PaneNode::Leaf(PaneState {
        kind: PaneKind::Terminal,
        cwd: Some("/s".into()),
        font_size: None,
        command: None,
        sticky: Some(0),
        place: None,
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
            place: None,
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
fn a_pins_place_round_trips_and_a_bad_one_is_dropped() {
    let mut pinned = term("/s");
    let PaneNode::Leaf(p) = &mut pinned else { unreachable!() };
    p.sticky = Some(0);
    let s = |root| Session { tabs: vec![tab(root)], active: 0, explorer: None, explorer_active: false };
    let without = s(pinned.clone()).to_json();
    assert!(!without.contains("\"side\"") && !without.contains("\"share\""), "{without}");
    for side in [Direction::Left, Direction::Right, Direction::Up, Direction::Down] {
        let PaneNode::Leaf(p) = &mut pinned else { unreachable!() };
        p.place = Some((side, 0.4));
        let saved = s(pinned.clone());
        let json = saved.to_json();
        assert!(json.contains("\"share\": 0.4") && json.contains("\"side\": \""), "{json}");
        assert_eq!(Session::from_json(&json).unwrap(), saved);
    }

    let bad = [
        json!({ "kind": "terminal", "sticky": true, "side": "middle", "share": 0.4 }),
        json!({ "kind": "terminal", "sticky": true, "side": "left", "share": 0 }),
        json!({ "kind": "terminal", "sticky": true, "side": "left", "share": 1 }),
        json!({ "kind": "terminal", "sticky": true, "side": "left", "share": "0.4" }),
        json!({ "kind": "terminal", "sticky": true, "side": "left" }),
        json!({ "kind": "terminal", "side": "left", "share": 0.4 }),
    ];
    for leaf in bad {
        let s = Session::from_json(&one_tab(leaf.clone())).unwrap();
        assert!(matches!(&s.tabs[0].root, PaneNode::Leaf(p) if p.place.is_none()), "{leaf}");
    }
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
                    place: None,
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
            place: None,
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
            place: None,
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
                    place: None,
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
