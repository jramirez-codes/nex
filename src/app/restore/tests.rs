//! Restore order, the saved trees' shapes and what an autosave writes.

use std::path::PathBuf;

use crate::app::restore::autosave::{ResumeRead, leaves_mut, write_autosave};
use crate::app::restore::saved::{build, first_shell_dir, nearest_open, opening_order, shape};
use crate::pane::PaneKind;
use crate::session::{PaneNode, PaneState, Session, TabState};

#[test]
fn focus_falls_back_to_the_nearest_open_pane() {
    assert_eq!(nearest_open(&[Some(1), Some(2), Some(3)], 1), Some(2));
    assert_eq!(nearest_open(&[None, Some(2), None, Some(4)], 2), Some(2));
    assert_eq!(nearest_open(&[Some(1), None, None, Some(4)], 2), Some(4));
    assert_eq!(nearest_open(&[Some(1), None, Some(3)], 1), Some(1));
    assert_eq!(nearest_open(&[None, None], 0), None);
}

#[test]
fn a_failed_leaf_hands_its_split_to_its_sibling() {
    use crate::pane::Axis;
    let leaf = || {
        PaneNode::Leaf(PaneState {
            kind: PaneKind::Explorer,
            cwd: None,
            font_size: None,
            command: None,
            sticky: None,
            place: None,
            note: None,
            note_host: None,
        })
    };
    let split = |a, b| PaneNode::Split { axis: Axis::Horizontal, ratio: 0.3, a: Box::new(a), b: Box::new(b) };
    let tree = split(leaf(), split(leaf(), leaf()));
    assert_eq!(build(&tree, &[Some(7), None, Some(9)], &mut 0).unwrap().panes(), vec![7, 9]);
    assert!(build(&tree, &[None, None, None], &mut 0).is_none());
    assert_eq!(shape(&tree, &mut 0).panes(), vec![0, 1, 2]);
}

fn terminal(argv: &[&str]) -> PaneNode {
    let command = (!argv.is_empty()).then(|| argv.iter().map(|a| a.to_string()).collect());
    PaneNode::Leaf(PaneState {
        kind: PaneKind::Terminal,
        cwd: None,
        font_size: None,
        command,
        sticky: None,
        place: None,
        note: None,
        note_host: None,
    })
}

fn two_shells_and_files(argv: &[&str]) -> Session {
    use crate::pane::Axis;
    let split = TabState {
        root: PaneNode::Split { axis: Axis::Horizontal, ratio: 0.5, a: Box::new(terminal(argv)), b: Box::new(terminal(argv)) },
        focused: 0,
        zoomed: false,
    };
    Session { tabs: vec![split], active: 0, explorer: Some(TabState { root: terminal(&[]), focused: 0, zoomed: false }), explorer_active: false }
}

fn commands(json: &str) -> Vec<Option<Vec<String>>> {
    let mut s = Session::from_json(json).unwrap();
    leaves_mut(&mut s).into_iter().map(|p| p.command.clone()).collect()
}

#[test]
fn autosave_puts_each_leafs_own_resume_command_in() {
    let s = two_shells_and_files(&["claude"]);
    // Both leaves ran `claude`; the third leaf (the Files tab's) read nothing.
    let reads = [ResumeRead { leaf: 0, argv: vec!["claude".into()], pid: 10 }, ResumeRead { leaf: 1, argv: vec!["claude".into()], pid: 11 }];
    let resume = |argv: &[String], pid: u32| Some(vec![argv[0].clone(), "--resume".into(), format!("id-{pid}")]);
    let written = std::cell::RefCell::new(Vec::new());
    let json = write_autosave(s, &reads, resume, None, |j| {
        written.borrow_mut().push(j.to_string());
        Ok(true)
    })
    .unwrap();
    assert_eq!(written.into_inner(), vec![json.clone()]);
    let cmd = |pid: u32| Some(vec!["claude".to_string(), "--resume".into(), format!("id-{pid}")]);
    assert_eq!(commands(&json), vec![cmd(10), cmd(11), None]);
}

#[test]
fn autosave_writes_only_what_changed() {
    let write_count = std::cell::Cell::new(0);
    let write = |_: &str| {
        write_count.set(write_count.get() + 1);
        Ok(true)
    };
    let none = |_: &[String], _: u32| None;
    let first = write_autosave(two_shells_and_files(&["sleep", "30"]), &[], none, None, write).unwrap();
    assert_eq!(write_count.get(), 1);
    // The same session again: nothing written, nothing to remember.
    assert_eq!(write_autosave(two_shells_and_files(&["sleep", "30"]), &[], none, Some(&first), write), None);
    assert_eq!(write_count.get(), 1);
    // A changed one is written.
    let second = write_autosave(two_shells_and_files(&["sleep", "60"]), &[], none, Some(&first), write).unwrap();
    assert_ne!(second, first);
    assert_eq!(write_count.get(), 2);
    // A write that fails is still remembered, so it isn't retried every poll.
    let failing = |_: &str| Err(std::io::Error::other("disk full"));
    assert!(write_autosave(two_shells_and_files(&["top"]), &[], none, Some(&second), failing).is_some());
}

#[test]
fn restore_opens_the_shown_tab_first() {
    use crate::pane::Axis;
    let tab = |cwd: &str| TabState {
        root: PaneNode::Split {
            axis: Axis::Horizontal,
            ratio: 0.5,
            a: Box::new(PaneNode::Leaf(PaneState {
                kind: PaneKind::Explorer,
                cwd: None,
                font_size: None,
                command: None,
                sticky: None,
                place: None,
                note: None,
                note_host: None,
            })),
            b: Box::new(PaneNode::Leaf(PaneState {
                kind: PaneKind::Terminal,
                cwd: Some(cwd.into()),
                font_size: None,
                command: None,
                sticky: None,
                place: None,
                note: None,
                note_host: None,
            })),
        },
        focused: 0,
        zoomed: false,
    };
    let s = Session { tabs: vec![tab("/"), tab("/usr")], active: 1, explorer: Some(tab("/tmp")), explorer_active: false };
    assert_eq!(opening_order(&s), vec![1, 0, 2]);
    assert_eq!(first_shell_dir(&s), Some(PathBuf::from("/usr")));
    let s = Session { explorer_active: true, ..s };
    assert_eq!(opening_order(&s), vec![2, 0, 1]);
    assert_eq!(first_shell_dir(&s), Some(PathBuf::from("/tmp")));
}
