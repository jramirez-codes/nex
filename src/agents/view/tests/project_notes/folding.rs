//! The group open and folded, clicks on it, its glass, and its rows sliding.

use super::*;

#[test]
fn new_note_on_an_empty_group_asks_for_a_note_in_that_folder() {
    let view = on_screen(1);
    let mut remote_lib = Library::new();
    remote_lib.set(remote_folder(DIR), vec![]);
    for (agent, lib, folder) in [(at(1, DIR), Library::new(), Folder::local(PathBuf::from(DIR))), (remote_at(1, DIR), remote_lib, remote_folder(DIR))]
    {
        let ctx = context(false);
        let agents = Agents::new(vec![agent]);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.expanded.insert(key(1));
        settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
        if shown(&pane) == 2 {
            // Not on screen (a remote card isn't): folded, so open it first.
            let group = row_key(&pane, RowKind::NotesGroup, 0);
            let at = on(&pane, group);
            click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
            settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
            assert!(pane.requests.is_empty(), "folding asks the app for nothing");
        }
        assert_eq!(shown(&pane), 3, "the group is open");
        let new = row_key(&pane, RowKind::NewNote, 0);
        let at = on(&pane, new);
        click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
        assert_eq!(pane.requests, vec![Request::NewNote { folder }]);
    }
}

#[test]
fn a_group_is_open_on_the_card_in_view_and_folded_on_the_others() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR), at(2, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.extend([key(1), key(2)]);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &on_screen(1));
    // Card 1: top, Notes, 3 notes and new; card 2: top and its Notes row.
    assert_eq!(shown(&pane), 6 + 2);
    let kinds: Vec<RowKind> = laid(&pane).layout.rows.iter().map(|p| laid(&pane).rows.rows[p.row].kind).collect();
    assert_eq!(kinds.iter().filter(|k| **k == RowKind::Note).count(), 3);
}

#[test]
fn folding_one_card_folds_the_folders_group_on_every_card() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR), at(2, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.extend([key(1), key(2)]);
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    let at = on(&pane, group);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert!(pane.requests.is_empty(), "folding asks the app for nothing");
    assert_eq!(pane.notes_open.get(&Folder::local(PathBuf::from(DIR))), Some(&false));
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 4, "both cards are folded");
    // Unfold the other card's: both open.
    let other = row_key(&pane, RowKind::NotesGroup, 1);
    let at = on(&pane, other);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 6 * 2);
}

#[test]
fn clicking_a_note_or_new_note_asks_the_app_and_the_notes_row_asks_nothing() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let first = row_key(&pane, RowKind::Note, 0);
    let at = on(&pane, first);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert_eq!(pane.requests, vec![Request::OpenNote { folder: Folder::local(PathBuf::from(DIR)), file: "checklist.md".into() }]);
    pane.requests.clear();
    let new = row_key(&pane, RowKind::NewNote, 0);
    let at = on(&pane, new);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert_eq!(pane.requests, vec![Request::NewNote { folder: Folder::local(PathBuf::from(DIR)) }]);
    assert_eq!((pane.selected, pane.highlighted()), (Some(new), None), "the keyboard moved there, silently");
    pane.requests.clear();
    // Enter and Space do as a click does.
    pane.selected = Some(first);
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests.len(), 2);
    assert!(pane.requests.iter().all(|r| matches!(r, Request::OpenNote { .. })));
    pane.requests.clear();
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    pane.selected = Some(group);
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(pane.requests.is_empty());
    assert_eq!(pane.notes_open.get(&Folder::local(PathBuf::from(DIR))), Some(&false));
}

#[test]
fn notes_rows_are_never_marked_as_on_screen() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &on_screen(1));
    assert_eq!(pane.view.focus, Some(key(1)));
    assert!(pane.view.drawn_glass.iter().all(|(k, _, _)| !matches!(k, AgentKey::Note(_))));
}

#[test]
fn the_open_note_has_glass_under_it() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    for _ in 0..4 {
        super::frame_library(
            &ctx,
            &mut pane,
            &agents,
            &mut time,
            vec![],
            &on_screen(1),
            &[],
            &lib,
            Some((&Folder::local(PathBuf::from(DIR)), "ideas.md")),
        );
    }
    let glassed: Vec<AgentKey> = pane.view.drawn_glass.iter().map(|g| g.0).filter(|k| matches!(k, AgentKey::Note(_))).collect();
    assert_eq!(glassed, [row_key(&pane, RowKind::Note, 1)]);
}

#[test]
fn opening_a_lone_agents_card_slides_its_notes_out_and_closing_slides_them_back() {
    let ctx = context(true);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let view = Viewing { panes: vec![], primary: None, pinned: vec![] };
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 1, "a closed card shows its top row only");
    let top = pane.view.motion.rows.get(&key(1)).unwrap().target_y();
    let frame = |pane: &mut AgentsPane, time: &mut f64| super::frame_library(&ctx, pane, &agents, time, vec![], &view, &[], &lib, None);

    pane.toggle_team(key(1));
    frame(&mut pane, &mut time);
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    let notes = pane.view.motion.rows.get(&group).unwrap();
    assert_eq!((notes.y(time - 0.05), notes.opacity(time - 0.05)), (top, 0.0), "starts under the top row, unseen");
    assert!(pane.view.motion.teams.get(time, &key(1)) < 1.0);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(pane.view.motion.teams.get(time, &key(1)), 1.0, "the chevron has turned");
    assert_eq!(shown(&pane), 2, "the top row and the Notes row, its group folded");

    pane.toggle_team(key(1));
    frame(&mut pane, &mut time);
    frame(&mut pane, &mut time);
    let notes = pane.view.motion.rows.get(&group).unwrap();
    assert!(notes.leaving && notes.target_y() == top, "slides back under the top row");
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert!(pane.view.motion.rows.get(&group).is_none());
}
