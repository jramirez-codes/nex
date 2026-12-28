//! A note row's ⋮ menu, right click, long touch and delete.

use super::*;

/// Runs `frames` of events through the pane over `lib`; whether egui has a menu open after.
fn pointer_frames(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    lib: &Library,
    time: &mut f64,
    viewing: &Viewing,
    frames: Vec<Vec<egui::Event>>,
) -> bool {
    for events in frames {
        super::frame_library(ctx, pane, agents, time, events, viewing, &[], lib, None);
    }
    egui::Popup::is_any_open(ctx)
}

/// A right click at `at`; whether a menu is open after it.
fn right_click(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, at: Pos2, viewing: &Viewing) -> bool {
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
    pointer_frames(
        ctx,
        pane,
        agents,
        lib,
        time,
        viewing,
        vec![vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![], vec![]],
    )
}

/// A finger held at `at` for a second and lifted; whether a menu is open after it.
fn long_touch(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, at: Pos2, viewing: &Viewing) -> bool {
    use egui::{Event, PointerButton, TouchPhase};
    let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None };
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let mut frames = vec![vec![touch(TouchPhase::Start), Event::PointerMoved(at), button(true)]];
    frames.extend((0..20).map(|_| vec![touch(TouchPhase::Move), Event::PointerMoved(at)]));
    frames.push(vec![touch(TouchPhase::End), button(false)]);
    frames.push(vec![]);
    frames.push(vec![]);
    pointer_frames(ctx, pane, agents, lib, time, viewing, frames)
}

/// Where the ⋮ on the row of `key` is: the Notes row's chevron's place.
pub(super) fn more_at(pane: &AgentsPane, key: AgentKey) -> Pos2 {
    let l = laid(pane);
    let at = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key).expect("shown");
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key)).expect("a stop").1;
    let r = r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos));
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// The Delete item of the menu under the ⋮ at `more`, clicked.
fn click_delete(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, more: Pos2, viewing: &Viewing) {
    // The second item, under `Move to folder…`, for a mouse's rows or a finger's.
    click_at(ctx, pane, agents, lib, time, more + Vec2::new(-50.0, 70.0), viewing);
}

fn title_of(pane: &AgentsPane, key: AgentKey) -> String {
    laid(pane).rows.rows.iter().find(|r| r.key() == key).map(|r| r.name.clone()).expect("a row")
}

/// An open card over the library, settled.
fn noted() -> (egui::Context, Library, Agents, AgentsPane, f64, Viewing) {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    (ctx, lib, agents, pane, time, view)
}

/// What deleting the library's second note asks for.
fn delete_ideas(pane: &AgentsPane, note: AgentKey) -> Request {
    Request::DeleteNote {
        folder: Folder::local(PathBuf::from(DIR)),
        file: "ideas.md".into(),
        title: title_of(pane, note),
        identity: identity(2000, Some(Author::Agent { name: "builder".into(), cli: None })),
    }
}

#[test]
fn clicking_the_more_button_opens_a_menu_whose_delete_deletes_the_note() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let more = more_at(&pane, note);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert!(egui::Popup::is_any_open(&ctx), "a menu opens");
    assert_eq!((pane.selected, pane.highlighted()), (Some(note), None), "the keyboard follows, silently");
    assert!(pane.requests.is_empty(), "it doesn't open the note");
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[test]
fn clicking_the_more_button_again_closes_the_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let more = more_at(&pane, row_key(&pane, RowKind::Note, 1));
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(pane.requests.is_empty());
}

#[test]
fn a_tap_on_the_more_button_opens_the_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let more = more_at(&pane, note);
    let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: more, force: None };
    let button = |pressed| egui::Event::PointerButton { pos: more, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let frames = vec![
        vec![touch(egui::TouchPhase::Start), egui::Event::PointerMoved(more), button(true)],
        vec![touch(egui::TouchPhase::End), button(false), egui::Event::PointerGone],
        vec![],
        vec![],
    ];
    assert!(pointer_frames(&ctx, &mut pane, &agents, &lib, &mut time, &view, frames));
    assert_eq!(pane.selected, Some(note));
    assert!(pane.requests.is_empty());
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
}

#[test]
fn right_clicking_a_note_opens_its_menu_which_deletes_it() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let spot = on(&pane, note);
    assert!(right_click(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "a menu opens");
    assert_eq!((pane.selected, pane.highlighted()), (Some(note), None), "the keyboard follows, silently");
    assert!(pane.requests.is_empty(), "opening it asks for nothing");
    let more = more_at(&pane, note);
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
    assert_eq!(title_of(&pane, note), "Wave ideas");
}

#[test]
fn a_long_touch_on_a_note_opens_no_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 0);
    for spot in [on(&pane, note), more_at(&pane, note)] {
        assert!(!long_touch(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{spot:?}");
        assert!(pane.requests.is_empty(), "{:?}", pane.requests);
    }
}

#[test]
fn the_more_button_sits_where_the_notes_rows_chevron_does() {
    let (ctx, _, _, pane, _, view) = noted();
    let l = laid(&pane);
    let theme = Theme::from_config(&crate::config::Config::default());
    // Each row's kind, its rect and tile, and what it takes clicks on.
    let mut drawn = Vec::new();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let f = Frame {
                base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                viewing: &view,
                traffic: &Traffic::default(),
                now: Instant::now(),
                time: 0.0,
                pulse: 0.0,
                animate: false,
            };
            for placed in &l.layout.rows {
                let r = &l.rows.rows[placed.row];
                if matches!(r.kind, RowKind::Note | RowKind::NotesGroup | RowKind::NewNote) {
                    let look = RowLook { open: (r.kind == RowKind::NotesGroup).then_some(1.0), ..Default::default() };
                    let hits = paint::row(&f, ui.painter(), placed, r, &l.layout.metrics, &look);
                    drawn.push((r.kind, placed.rect, placed.avatar, hits));
                }
            }
        });
    });
    let (_, group, _, hits) = drawn.iter().find(|d| d.0 == RowKind::NotesGroup).expect("the Notes row");
    let chevron = hits.chevron.expect("a chevron");
    assert_eq!(hits.more, None);
    assert!(drawn.iter().filter(|d| d.0 == RowKind::NewNote).all(|d| d.3.more.is_none()));
    let notes: Vec<_> = drawn.iter().filter(|d| d.0 == RowKind::Note).collect();
    assert_eq!(notes.len(), 3);
    for (_, rect, avatar, hits) in notes {
        let more = hits.more.expect("a ⋮");
        assert_eq!(more.size(), chevron.size());
        assert!((rect.right() - more.center().x - (group.right() - chevron.center().x)).abs() < 0.01);
        assert!((more.center().y - avatar.center().y).abs() < 0.01);
    }
}

#[test]
fn the_new_note_and_notes_rows_have_no_menu() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    for kind in [RowKind::NewNote, RowKind::NotesGroup] {
        let spot = on(&pane, row_key(&pane, kind, 0));
        assert!(!right_click(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{kind:?}");
        assert!(!long_touch(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{kind:?}");
    }
}

#[test]
fn delete_on_a_selected_note_row_asks_to_delete_it_and_on_other_rows_to_stop_them() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let note = row_key(&pane, RowKind::Note, 2);
    pane.selected = Some(note);
    assert!(pane.key(egui::Key::Delete, egui::Modifiers::NONE));
    assert!(pane.requests.is_empty(), "no row is highlighted");
    pane.highlight(note);
    assert!(pane.key(egui::Key::Delete, egui::Modifiers::NONE));
    assert_eq!(
        pane.requests,
        vec![Request::DeleteNote {
            folder: Folder::local(PathBuf::from(DIR)),
            file: "loose.md".into(),
            title: "Loose".into(),
            identity: identity(1000, None)
        }]
    );
    pane.requests.clear();
    pane.highlight(key(1));
    assert!(pane.key(egui::Key::Delete, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Dismiss(key(1))]);
}
