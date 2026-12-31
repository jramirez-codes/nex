//! What the file looks like on disk, and that old or messy files still read the same.

use super::*;

fn leaf(kind: PaneKind, cwd: Option<&str>, font_size: Option<f32>, command: Option<&[&str]>, sticky: Option<u32>) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind,
        cwd: cwd.map(PathBuf::from),
        font_size,
        command: command.map(|c| c.iter().map(|s| s.to_string()).collect()),
        sticky,
        place: None,
        note: None,
        note_host: None,
    })
}

fn tab_with(root: PaneNode, focused: usize, zoomed: bool) -> TabState {
    TabState { root, focused, zoomed }
}

// ---- Golden files: what the file looks like on disk. Never edit these to make a test pass.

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
