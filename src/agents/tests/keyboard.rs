//! The keyboard: keys through the rows, delete and space.

use super::*;

fn at(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

/// A row's stop, one 66 high at `n`th place from the top.
fn row_at(k: AgentKey, n: usize) -> (Target, egui::Rect) {
    (Target::Row(k), at(10.0, 66.0 * n as f32, 600.0, 66.0))
}

#[test]
fn keys_move_through_rows_in_reading_order_and_jump() {
    let mut a = AgentsPane::new();
    a.targets = (10..15).enumerate().map(|(n, k)| row_at(key(k), n)).collect();
    a.selected = Some(key(10));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(11)));
    assert!(a.key(Key::J, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(12)));
    assert!(a.key(Key::ArrowRight, Modifiers::NONE) && a.key(Key::L, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)), "nothing after the last");
    assert!(a.key(Key::ArrowUp, Modifiers::NONE) && a.key(Key::K, Modifiers::NONE) && a.key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(11)));
    assert!(a.key(Key::H, Modifiers::NONE));
    assert!(a.key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(10)), "nothing before the first");
    assert!(a.key(Key::End, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)));
    assert!(a.key(Key::Home, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(10)));
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Focus(key(10))]);
    assert_eq!(a.highlighted(), None, "jumping puts the highlight away until a key moves it");
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert!(a.highlighted() == Some(key(11)) && a.view.reveal_selection, "moving shows it, and scrolls to it");
    // Shortcuts with modifiers aren't the pane's.
    assert!(!a.key(Key::J, Modifiers::CTRL));
    assert!(!a.key(Key::Q, Modifiers::NONE));
}

#[test]
fn delete_on_a_row_asks_to_stop_it() {
    let mut a = AgentsPane::new();
    a.targets = vec![row_at(key(1), 0), row_at(key(9), 1)];
    // Where a click left the keyboard isn't shown: Delete is the pane's key, but does nothing.
    a.selected = Some(key(1));
    for k in [Key::Delete, Key::Backspace] {
        assert!(a.key(k, Modifiers::NONE));
        assert!(a.requests.is_empty(), "nothing is highlighted");
    }
    a.highlight(key(1));
    assert!(a.key(Key::Delete, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Dismiss(key(1))]);
}

#[test]
fn space_opens_and_closes_a_team_and_keys_go_through_its_members() {
    let mut a = AgentsPane::new();
    // A team (lead 1, members 2 and 3) with a row under it.
    a.team_of = std::collections::HashMap::from([(key(1), key(1)), (key(2), key(1)), (key(3), key(1))]);
    a.targets = vec![row_at(key(1), 0), row_at(key(9), 1)];
    a.selected = Some(key(1));
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.contains(&key(1)), "open");
    assert!(a.requests.is_empty(), "Space on a team opens it rather than jumping");
    // Drawn open: its rows are stops after it.
    a.targets = vec![row_at(key(1), 0), row_at(key(2), 1), row_at(key(3), 2), row_at(key(9), 3)];
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(2)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(3)));
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Focus(key(3))], "Enter jumps to the member");
    // Closing it from a member takes the highlight back up to the team's top row.
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.is_empty());
    assert_eq!(a.selected, Some(key(1)));
    // Space on a row that isn't a team jumps to it.
    a.selected = Some(key(9));
    a.requests.clear();
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Focus(key(9))]);
}

#[test]
fn space_on_a_sub_agents_row_opens_its_tab_rather_than_closing_its_team() {
    let mut a = AgentsPane::new();
    // An open team: an agent (1), a helper (2), and a sub-agent it runs.
    let s = sub_key(key(1), "a1b2");
    a.team_of = std::collections::HashMap::from([(key(1), key(1)), (key(2), key(1)), (s, key(1))]);
    a.expanded.insert(key(1));
    a.targets = vec![row_at(key(1), 0), row_at(key(2), 1), row_at(s, 2)];
    a.selected = Some(s);
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Focus(s)], "the app opens (or focuses) its tab");
    assert!(a.expanded.contains(&key(1)), "still open");
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![crate::agents::Request::Focus(s), crate::agents::Request::Focus(s)]);
    // Space on another member still closes the team.
    a.selected = Some(key(2));
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.is_empty());
}
