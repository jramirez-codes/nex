//! Clicks on notes rows leave the glass on the viewed agent, pressed or let go.

use super::folders::lib_of;
use super::*;
use egui::{Modifiers, PointerButton};

#[test]
fn clicks_on_notes_rows_leave_the_glass_on_the_viewed_agent() {
    let (primary, secondary) = (PointerButton::Primary, PointerButton::Secondary);
    // The row clicked, whether on its chevron or ⋮, and with which button.
    for (kind, by_icon, button) in [
        (RowKind::NotesGroup, false, primary),
        (RowKind::NotesGroup, true, primary),
        (RowKind::NoteFolder, false, primary),
        (RowKind::NoteFolder, true, primary),
        (RowKind::Note, false, primary),
        (RowKind::Note, true, primary),
        (RowKind::Note, false, secondary),
        (RowKind::NewNote, false, primary),
    ] {
        let case = format!("{kind:?}, icon {by_icon}, {button:?}");
        let (ctx, lib, view) = (context(false), lib_of(&["b.md", "Plans/x.md"]), on_screen(1));
        let agents = Agents::new(vec![at(1, DIR)]);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.expanded.insert(key(1));
        settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
        let row = row_key(&pane, kind, 0);
        // The keyboard's highlight elsewhere goes with the click.
        pane.highlight(row_key(&pane, RowKind::NewNote, 0));
        let spot = if by_icon { super::menu::more_at(&pane, row) } else { on(&pane, row) };
        let press = |pressed| egui::Event::PointerButton { pos: spot, button, pressed, modifiers: Modifiers::NONE };
        for (i, events) in
            [vec![egui::Event::PointerMoved(spot)], vec![press(true)], vec![], vec![press(false)], vec![], vec![]].into_iter().enumerate()
        {
            super::super::frame_library(&ctx, &mut pane, &agents, &mut time, events, &view, &[], &lib, None);
            if i == 2 && kind != RowKind::NewNote {
                assert!(pane.view.drawn_glass.iter().all(|g| g.0 != row), "{case}: no glass while pressed");
            }
        }
        assert_eq!(pane.selected, Some(row), "{case}: the keyboard follows");
        assert_eq!(pane.highlighted(), None, "{case}");
        assert!(!pane.view.drawn_glass.is_empty() && pane.view.drawn_glass.iter().all(|g| g.0 == key(1)), "{case}: {:?}", pane.view.drawn_glass);
        // Nothing shows as selected, so Delete deletes nothing.
        pane.requests.clear();
        assert!(pane.key(egui::Key::Delete, Modifiers::NONE));
        assert!(pane.requests.is_empty(), "{case}");
    }
}
