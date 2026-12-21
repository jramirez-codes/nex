//! A note pane takes every pane operation a terminal takes: it moves between tabs and splits
//! (by action, by its header and by the tab strip), splits, zooms, closes, swaps, pins,
//! reorders and comes back with its tab, and its editor (text, caret, unsaved edits) comes
//! through each move with nothing lost and nothing written twice.

use std::time::{Duration, Instant};

use egui::Pos2;

use super::{DESKTOP, SETTLE, TempDir, TestApp, btn};
use crate::app::actions::Action;
use crate::app::workspace::layout::Node;
use crate::app::workspace::panes::Pane;
use crate::config::Config;
use crate::pane::{Axis, Direction, PaneKind};
use crate::project_notes::{Folder, pane::NotePane};

type PaneId = u64;

// --- Helpers copied from `drop.rs` (its methods are private to that module) ---

fn card(s: &TestApp, id: PaneId) -> egui::Rect {
    s.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("pane not shown").1
}

/// The middle of pane `id`'s header, away from its buttons.
fn header(s: &TestApp, id: PaneId) -> Pos2 {
    let r = card(s, id);
    Pos2::new(r.left() + 60.0, r.top() + 12.0)
}

fn order(s: &TestApp) -> Vec<PaneId> {
    s.app.cur_tab().unwrap().root.panes()
}

fn tab_at(s: &TestApp, uid: u64) -> Pos2 {
    s.app.chrome.strip.tab_hits.iter().find(|(u, _)| *u == uid).expect("tab not drawn").1.center()
}

fn shown_uid(s: &TestApp) -> u64 {
    s.app.cur_tab().unwrap().uid
}

fn panes_of(s: &TestApp, uid: u64) -> Vec<PaneId> {
    s.app.tabs.iter().find(|t| t.uid == uid).expect("no such tab").root.panes()
}

/// Press the mouse at `from` (a header) and drag to `to`, still holding the button.
fn grab(s: &mut TestApp, from: Pos2, to: Pos2) {
    s.frame(vec![egui::Event::PointerMoved(from)]);
    s.frame(vec![btn(from, true)]);
    move_to(s, from, to);
    assert!(s.app.input.pane_drag.is_some(), "header drag never started");
}

fn move_to(s: &mut TestApp, from: Pos2, to: Pos2) {
    for k in 1..=20 {
        s.frame(vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 20.0))]);
    }
}

fn release(s: &mut TestApp, at: Pos2) {
    s.frame(vec![btn(at, false)]);
    s.frames(SETTLE);
}

fn mouse_drag(s: &mut TestApp, from: Pos2, to: Pos2) {
    grab(s, from, to);
    release(s, to);
}

fn hold(s: &mut TestApp, secs: f64) {
    for _ in 0..(secs / 0.016).ceil() as usize {
        s.frame(vec![]);
    }
}

// --- Fixtures ---

/// Frames until `id`'s text is read, so typing doesn't get overwritten by it.
fn wait_for_text(h: &mut TestApp, id: PaneId) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().text().is_empty() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!h.app.panes.note(id).unwrap().text().is_empty(), "the note never loaded");
}

/// Split a note pane for a new note in `dir` off `beside`; returns it once its text is in.
fn add_note(h: &mut TestApp, dir: &TempDir, beside: PaneId) -> PaneId {
    let file = nex_host::notes::create(dir.path(), "Plan", "first words\n", &nex_host::notes::Author::You, nex_host::util::now_ms()).unwrap().file;
    let mut id = 0;
    h.pass(|app, ctx| {
        id = app.add_pane(Pane::Note(NotePane::open(ctx, Folder::local(dir.path().to_path_buf()), file.clone())), None);
        app.attach_split(ctx, beside, Axis::Horizontal, id);
    });
    wait_for_text(h, id);
    h.frames(SETTLE);
    id
}

/// A note beside a terminal, in a settled desktop window: `(window, folder, shell, note)`.
fn note_beside_a_terminal() -> (TestApp, TempDir, PaneId, PaneId) {
    let mut h = TestApp::new(Config::default(), DESKTOP);
    h.frames(SETTLE);
    let shell = h.app.focused_pane().unwrap();
    let dir = TempDir::new("note-panes");
    let note = add_note(&mut h, &dir, shell);
    (h, dir, shell, note)
}

struct Two {
    h: TestApp,
    dir: TempDir,
    shell: PaneId,
    note: PaneId,
    /// The first tab, holding the shell and the note (shown).
    first: u64,
    /// The second tab and its one terminal.
    second: u64,
    lone: PaneId,
}

/// A note beside a terminal in the first tab (shown), and a second tab with one terminal.
fn two_tabs() -> Two {
    let (mut h, dir, shell, note) = note_beside_a_terminal();
    let first = shown_uid(&h);
    h.pass(|app, ctx| app.new_tab(ctx, None, None));
    h.frames(SETTLE);
    let (second, lone) = (shown_uid(&h), order(&h)[0]);
    h.app.show_tab(0);
    h.frames(SETTLE);
    Two { h, dir, shell, note, first, second, lone }
}

// --- The editor's state through a move ---

/// Type into the note right before a move.
fn type_before(h: &mut TestApp, note: PaneId) {
    h.app.panes.note_mut(note).unwrap().insert_text("typed ");
    assert!(h.app.panes.note(note).unwrap().unsaved());
}

/// After a move: the same pane still holds the one note pane with its text and caret, and in
/// the end its file holds the edits once, in the one note file.
fn check_kept(h: &mut TestApp, dir: &TempDir, note: PaneId) {
    assert!(h.app.panes.note(note).is_some(), "the pane is no longer a note");
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
    assert!(h.app.panes.note(note).unwrap().text().contains("typed "), "the typed text was lost");
    h.app.panes.note_mut(note).unwrap().insert_text("more");
    assert!(h.app.panes.note(note).unwrap().text().contains("typed more"), "the caret moved: {:?}", h.app.panes.note(note).unwrap().text());
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(note).unwrap().unsaved() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!h.app.panes.note(note).unwrap().unsaved(), "the edits were never saved");
    let file = h.app.panes.note(note).unwrap().file().to_string();
    let disk = nex_host::notes::read(dir.path(), &file).unwrap();
    assert_eq!(disk.matches("typed more").count(), 1, "on disk: {disk:?}");
    let files = std::fs::read_dir(nex_host::notes::notes_dir(dir.path()))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .count();
    assert_eq!(files, 1, "the note was written twice");
}

// --- Moves by action ---

#[test]
fn a_note_pane_moves_to_another_tab_by_action_keeping_its_editor() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    type_before(&mut h, note);
    h.act(Action::PaneToTab(note, second));
    assert_eq!(panes_of(&h, second), vec![lone, note]);
    assert_eq!(panes_of(&h, first), vec![shell]);
    check_kept(&mut h, &dir, note);
}

#[test]
fn a_note_pane_moves_to_a_new_tab_keeping_its_editor() {
    let Two { mut h, dir, shell, note, first, .. } = two_tabs();
    type_before(&mut h, note);
    h.act(Action::PaneToNewTab(note));
    assert_eq!(h.app.tabs.len(), 3);
    assert_eq!(panes_of(&h, first), vec![shell]);
    assert_eq!(order(&h), vec![note]);
    check_kept(&mut h, &dir, note);
}

#[test]
fn a_note_pane_moves_beside_a_pane_of_another_tab() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    type_before(&mut h, note);
    h.act(Action::MovePane(note, lone, Direction::Down));
    assert_eq!(panes_of(&h, first), vec![shell]);
    assert_eq!(panes_of(&h, second), vec![lone, note]);
    let tab = h.app.tabs.iter().find(|t| t.uid == second).unwrap();
    let Node::Split { axis, .. } = &tab.root else { panic!("not split") };
    assert_eq!(*axis, Axis::Vertical);
    check_kept(&mut h, &dir, note);
}

// --- Moves by header drag ---

#[test]
fn dragging_a_note_header_onto_another_tab_moves_it() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    type_before(&mut h, note);
    let (from, to) = (header(&h, note), tab_at(&h, second));
    mouse_drag(&mut h, from, to);
    assert_eq!(shown_uid(&h), second);
    assert_eq!(panes_of(&h, second), vec![lone, note]);
    assert_eq!(panes_of(&h, first), vec![shell]);
    assert_eq!(h.app.focused_pane(), Some(note));
    check_kept(&mut h, &dir, note);
}

#[test]
fn dragging_a_note_header_onto_an_edge_stacks_it() {
    let (mut h, dir, shell, note) = note_beside_a_terminal();
    type_before(&mut h, note);
    let r = card(&h, shell);
    let (from, to) = (header(&h, note), Pos2::new(r.center().x, r.bottom() - 15.0));
    mouse_drag(&mut h, from, to);
    assert_eq!(order(&h), vec![shell, note]);
    let Some(Node::Split { axis, .. }) = h.app.cur_tab().map(|t| &t.root) else { panic!("not split") };
    assert_eq!(*axis, Axis::Vertical);
    assert!(card(&h, note).top() > card(&h, shell).bottom());
    check_kept(&mut h, &dir, note);
}

#[test]
fn dragging_a_note_header_onto_the_middle_of_a_pane_swaps_them() {
    let (mut h, dir, shell, note) = note_beside_a_terminal();
    type_before(&mut h, note);
    let (from, to) = (header(&h, note), card(&h, shell).center());
    mouse_drag(&mut h, from, to);
    assert_eq!(order(&h), vec![note, shell]);
    assert!(card(&h, note).left() < card(&h, shell).left());
    check_kept(&mut h, &dir, note);
}

#[test]
fn a_lone_note_pane_can_be_dragged_to_another_tab() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    h.act(Action::PaneToNewTab(note));
    h.frames(SETTLE);
    let alone = shown_uid(&h);
    assert_eq!(order(&h), vec![note]);
    type_before(&mut h, note);
    let (from, to) = (header(&h, note), tab_at(&h, second));
    mouse_drag(&mut h, from, to);
    assert_eq!(h.app.tabs.len(), 2);
    assert!(h.app.tabs.iter().all(|t| t.uid != alone), "the note's old tab stayed open");
    assert_eq!(shown_uid(&h), second);
    assert_eq!(panes_of(&h, second), vec![lone, note]);
    assert_eq!(panes_of(&h, first), vec![shell]);
    check_kept(&mut h, &dir, note);
}

#[test]
fn holding_a_note_over_a_tab_opens_it_to_place_the_note() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    type_before(&mut h, note);
    let (from, tab) = (header(&h, note), tab_at(&h, second));
    grab(&mut h, from, tab);
    assert_eq!(shown_uid(&h), first, "opened before the delay");
    hold(&mut h, crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    assert_eq!(shown_uid(&h), second);
    h.frames(SETTLE);
    // Onto the left edge of the lone pane there.
    let r = card(&h, lone);
    let to = Pos2::new(r.left() + 20.0, r.center().y);
    move_to(&mut h, tab, to);
    release(&mut h, to);
    assert_eq!(shown_uid(&h), second);
    assert_eq!(panes_of(&h, second), vec![note, lone]);
    assert_eq!(panes_of(&h, first), vec![shell]);
    assert!(card(&h, note).right() < card(&h, lone).left());
    check_kept(&mut h, &dir, note);
}

// --- Every operation, note against terminal ---

/// A tab as text, its panes named by `name`.
fn shape(node: &Node, name: &dyn Fn(PaneId) -> String) -> String {
    match node {
        Node::Leaf(id) => name(*id),
        Node::Split { axis, a, b, .. } => format!("{}({},{})", if *axis == Axis::Horizontal { "H" } else { "V" }, shape(a, name), shape(b, name)),
    }
}

/// A window of a first tab holding `shell` and `p` (a terminal, or a note), and a second tab
/// with one terminal: `(window, folder, shell, p, second tab, its pane)`.
fn pair(note: bool) -> (TestApp, TempDir, PaneId, PaneId, u64, PaneId) {
    let mut h = TestApp::new(Config::default(), DESKTOP);
    h.frames(SETTLE);
    let shell = h.app.focused_pane().unwrap();
    let dir = TempDir::new("note-panes-table");
    let p = if note {
        add_note(&mut h, &dir, shell)
    } else {
        let c = h.ctx.clone();
        h.app.split(&c, shell, Axis::Horizontal);
        h.frames(SETTLE);
        *h.shown_terminals().iter().find(|&&t| t != shell).unwrap()
    };
    h.pass(|app, ctx| app.new_tab(ctx, None, None));
    h.frames(SETTLE);
    let (second, lone) = (shown_uid(&h), order(&h)[0]);
    h.app.show_tab(0);
    h.frames(SETTLE);
    h.app.cur_tab_mut().unwrap().focused = p;
    h.frames(SETTLE);
    (h, dir, shell, p, second, lone)
}

/// Every tab's layout, which one is shown, whether it is zoomed, who has focus and whether
/// `p` is pinned; panes named `p`, `shell`, `lone` or `new`.
fn outcome(h: &TestApp, shell: PaneId, p: PaneId, lone: PaneId) -> String {
    let name = |id: PaneId| -> String {
        match id {
            x if x == p => "p",
            x if x == shell => "shell",
            x if x == lone => "lone",
            _ => "new",
        }
        .to_string()
    };
    let tabs: Vec<String> = h.app.tabs.iter().map(|t| format!("{}{}", shape(&t.root, &name), if t.zoomed { " zoomed" } else { "" })).collect();
    let shown = h.app.tabs.iter().position(|t| t.uid == shown_uid(h));
    let focus = h.app.focused_pane().map(name);
    format!("tabs {tabs:?} shown {shown:?} focus {focus:?} sticky {}", h.app.is_sticky(p))
}

#[test]
fn every_pane_operation_does_the_same_to_a_note_as_to_a_terminal() {
    type Op = fn(shell: PaneId, p: PaneId, second: u64) -> Action;
    let ops: Vec<(&str, Op)> = vec![
        ("split horizontally", |_, p, _| Action::SplitPane(p, Axis::Horizontal)),
        ("split vertically", |_, p, _| Action::SplitPane(p, Axis::Vertical)),
        ("zoom", |_, p, _| Action::ToggleZoomPane(p)),
        ("close", |_, p, _| Action::ClosePane(p)),
        ("swap left", |_, _, _| Action::Swap(Direction::Left)),
        ("swap right", |_, _, _| Action::Swap(Direction::Right)),
        ("to a new tab", |_, p, _| Action::PaneToNewTab(p)),
        ("to the other tab", |_, p, second| Action::PaneToTab(p, second)),
        ("move below the shell", |shell, p, _| Action::MovePane(p, shell, Direction::Down)),
        ("swap with the shell", |shell, p, _| Action::SwapPanes(p, shell)),
        ("pin", |_, p, _| Action::ToggleSticky(p)),
        ("equalize", |_, _, _| Action::Equalize),
        ("resize", |_, _, _| Action::ResizeSplit(Direction::Left)),
    ];
    for (what, op) in ops {
        let mut seen = Vec::new();
        for note in [false, true] {
            let (mut h, _dir, shell, p, second, lone) = pair(note);
            let before = outcome(&h, shell, p, lone);
            h.act(op(shell, p, second));
            h.frames(SETTLE);
            seen.push((before, outcome(&h, shell, p, lone)));
        }
        assert_eq!(seen[0].0, seen[1].0, "{what}: the windows differed before");
        assert_eq!(seen[0].1, seen[1].1, "{what}: a note and a terminal ended up differently");
    }
}

// --- Close, reorder, restore ---

#[test]
fn closing_a_note_pane_writes_its_text_and_collapses_the_split() {
    let (mut h, dir, shell, note) = note_beside_a_terminal();
    type_before(&mut h, note);
    let file = h.app.panes.note(note).unwrap().file().to_string();
    h.act(Action::ClosePane(note));
    h.frames(SETTLE);
    assert_eq!(order(&h), vec![shell]);
    assert!(h.app.panes.note(note).is_none());
    // The write may finish on another thread.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !nex_host::notes::read(dir.path(), &file).is_ok_and(|t| t.contains("typed ")) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let disk = nex_host::notes::read(dir.path(), &file).unwrap();
    assert_eq!(disk.matches("typed ").count(), 1, "on disk: {disk:?}");
}

#[test]
fn a_tab_with_a_note_reorders_in_the_strip() {
    let Two { mut h, dir, shell, note, first, second, lone } = two_tabs();
    type_before(&mut h, note);
    assert_eq!(h.app.tabs.iter().map(|t| t.uid).collect::<Vec<_>>(), vec![first, second]);
    let (from, to) = (tab_at(&h, first), tab_at(&h, second));
    h.frame(vec![egui::Event::PointerMoved(from)]);
    h.frame(vec![btn(from, true)]);
    move_to(&mut h, from, to);
    release(&mut h, to);
    assert_eq!(h.app.tabs.iter().map(|t| t.uid).collect::<Vec<_>>(), vec![second, first]);
    assert_eq!(panes_of(&h, first), vec![shell, note]);
    assert_eq!(panes_of(&h, second), vec![lone]);
    check_kept(&mut h, &dir, note);
}

#[test]
fn a_note_pane_comes_back_with_its_tab() {
    let mut h = TestApp::new(Config::default(), DESKTOP);
    h.frames(SETTLE);
    h.pass(|app, ctx| app.new_tab(ctx, None, None));
    h.frames(SETTLE);
    let dir = TempDir::new("note-panes-restore");
    let beside = order(&h)[0];
    let note = add_note(&mut h, &dir, beside);
    let file = h.app.panes.note(note).unwrap().file().to_string();
    // Zoomed in two steps: the zoom comes back with it.
    h.app.focus_pane(note);
    h.act(Action::FontBigger);
    h.act(Action::FontBigger);
    let zoomed = h.app.pane_font(note);
    assert_eq!(zoomed, h.app.cfg.font_size + 2.0);
    let kinds = |s: &TestApp| -> Vec<String> {
        let name = |id: PaneId| if s.app.panes.note(id).is_some() { "note" } else { "terminal" }.to_string();
        s.app.tabs.iter().map(|t| shape(&t.root, &name)).collect()
    };
    let before = kinds(&h);
    let session = h.app.snapshot_session().unwrap();

    let mut r = TestApp::restoring(Config::default(), Some(session), DESKTOP);
    r.frames(SETTLE);
    assert_eq!(kinds(&r), before);
    assert_eq!(r.app.tabs.len(), 2);
    let restored = r.app.tabs[1].root.panes().into_iter().find(|&id| r.app.panes.note(id).is_some()).expect("no note pane in the second tab");
    assert_eq!(r.app.panes.note(restored).unwrap().file(), file);
    assert_eq!(r.app.pane_font(restored), zoomed, "the note pane's zoom comes back");
    wait_for_text(&mut r, restored);
    assert!(r.app.panes.note(restored).unwrap().text().contains("first words"));
    assert_eq!(r.app.panes.ids(PaneKind::Note).count(), 1);
}

// --- Zoom ---

#[test]
fn a_note_pane_zooms_within_the_font_limits_alone_and_keeps_it_across_tabs() {
    use crate::config::{FONT_MAX, FONT_MIN};
    let Two { mut h, dir: _dir, shell, note, second, .. } = two_tabs();
    let other_dir = TempDir::new("note-panes-other");
    let other = add_note(&mut h, &other_dir, shell);
    h.app.focus_pane(note);
    let base = h.app.cfg.font_size;
    let zoom = |h: &TestApp, id| h.app.render_font(id) / h.app.cfg.font_size;

    h.act(Action::FontBigger);
    assert_eq!(h.app.pane_font(note), base + 1.0);
    assert_eq!(zoom(&h, note), (base + 1.0) / base);
    h.act(Action::FontSmaller);
    h.act(Action::FontSmaller);
    assert_eq!(zoom(&h, note), (base - 1.0) / base);
    assert_eq!((h.app.pane_font(other), h.app.pane_font(shell)), (base, base), "only the focused note zooms");
    for _ in 0..200 {
        h.app.apply(&h.ctx, Action::FontBigger);
    }
    assert_eq!(h.app.pane_font(note), FONT_MAX);
    for _ in 0..200 {
        h.app.apply(&h.ctx, Action::FontSmaller);
    }
    assert_eq!(h.app.pane_font(note), FONT_MIN);
    h.act(Action::FontReset);
    assert_eq!(zoom(&h, note), 1.0);

    h.act(Action::FontBigger);
    h.act(Action::PaneToTab(note, second));
    assert_eq!(h.app.pane_font(note), base + 1.0, "the zoom goes with the pane");
    assert_eq!(h.app.pane_font(other), base);
}
