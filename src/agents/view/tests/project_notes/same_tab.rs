//! A click with `agents-same-tab-key` held asks for the tab on screen.

use egui::Modifiers;

use super::*;
use crate::agents::Request;
use crate::config::SameTabKey;

/// What a click on the row of `kind` asks for, with `held` down and the key set to `key`.
fn asked(kind: RowKind, same_tab_key: SameTabKey, held: Modifiers) -> Vec<Request> {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.same_tab_key = same_tab_key;
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let pos = on(&pane, row_key(&pane, kind, 0));
    let press = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: held };
    // The modifiers stay down from frame to frame, as egui keeps what it was last told.
    for events in [vec![egui::Event::PointerMoved(pos)], vec![press(true)], vec![press(false)], vec![]] {
        super::super::frame_held(&ctx, &mut pane, &agents, &mut time, events, held, &view, &lib);
    }
    pane.requests
}

fn in_this_tab(requests: Vec<Request>) -> Vec<Request> {
    requests.into_iter().map(|r| Request::InThisTab(Box::new(r))).collect()
}

#[test]
fn shift_click_asks_for_this_tab_on_agents_notes_and_new_note() {
    for kind in [RowKind::Agent, RowKind::Note, RowKind::NewNote] {
        let plain = asked(kind, SameTabKey::Shift, Modifiers::NONE);
        assert_eq!(plain.len(), 1, "{kind:?}");
        assert!(!matches!(plain[0], Request::InThisTab(_)), "{kind:?}");
        assert_eq!(asked(kind, SameTabKey::Shift, Modifiers::SHIFT), in_this_tab(plain), "{kind:?}");
    }
}

#[test]
fn a_shift_click_on_the_notes_row_only_folds_it() {
    assert_eq!(asked(RowKind::NotesGroup, SameTabKey::Shift, Modifiers::SHIFT), []);
}

#[test]
fn only_the_key_that_is_set_counts() {
    let keys = [
        (SameTabKey::Shift, Some(Modifiers::SHIFT)),
        (SameTabKey::Ctrl, Some(Modifiers::CTRL)),
        (SameTabKey::Ctrl, Some(Modifiers::COMMAND)),
        (SameTabKey::Alt, Some(Modifiers::ALT)),
        (SameTabKey::None, None),
    ];
    let plain = asked(RowKind::Note, SameTabKey::None, Modifiers::NONE);
    for (key, opens) in keys {
        for held in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL, Modifiers::COMMAND, Modifiers::ALT] {
            let ctrl = |m: Modifiers| m.ctrl || m.command;
            let here = opens.is_some_and(|m| if ctrl(m) { ctrl(held) } else { m == held });
            let want = if here { in_this_tab(plain.clone()) } else { plain.clone() };
            assert_eq!(asked(RowKind::Note, key, held), want, "{key:?} with {held:?}");
        }
    }
}
