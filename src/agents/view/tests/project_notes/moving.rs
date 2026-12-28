//! A moved note: the selection goes with it.

use egui::Key;

use super::folders::{Card, FILES, set};
use super::*;

/// When the library's new list and `note_moved` happen, and what is painted between.
#[derive(Clone, Copy, Debug)]
pub(super) enum Order {
    /// The list changes and the pane is told in the same frame, as the app does.
    Together,
    /// The pane is told, and paints its old rows before the list changes.
    ToldFirst,
    /// The new rows are painted before the pane is told.
    PaintedFirst,
}

pub(super) const ORDERS: [Order; 3] = [Order::Together, Order::ToldFirst, Order::PaintedFirst];

/// Moves `files[n]` to `new`, and settles.
pub(super) fn moved(card: &mut Card, files: &mut [String], n: usize, new: &str, order: Order) {
    let old = std::mem::replace(&mut files[n], new.to_string());
    let folder = Folder::local(PathBuf::from(DIR));
    match order {
        Order::Together => {
            set(&mut card.lib, files);
            card.pane.note_moved(&folder, &old, new);
        }
        Order::ToldFirst => {
            card.pane.note_moved(&folder, &old, new);
            card.frame();
            set(&mut card.lib, files);
        }
        Order::PaintedFirst => {
            set(&mut card.lib, files);
            card.frame();
            card.pane.note_moved(&folder, &old, new);
        }
    }
    card.settle();
}

fn files() -> Vec<String> {
    FILES.map(String::from).to_vec()
}

/// [`FILES`], with `closed` folders closed in turn and the row named `select` selected.
fn card_with(closed: &[&str], select: &str) -> Card {
    let mut card = Card::new(&FILES);
    for name in closed {
        card.click_row(name);
    }
    card.pane.selected = Some(card.row(select));
    card.settle();
    card
}

#[test]
fn the_selection_follows_a_note_into_an_open_folder_and_to_the_top() {
    for order in ORDERS {
        for (n, name, new) in [(0, "b", "archive/b.md"), (2, "y", "y.md"), (1, "x", "New/x.md")] {
            let mut card = card_with(&[], name);
            moved(&mut card, &mut files(), n, new, order);
            assert_eq!(card.pane.selected, Some(card.row(name)), "{order:?} {new}");
        }
    }
}

#[test]
fn a_note_moved_into_a_closed_folder_leaves_its_outermost_closed_folder_selected() {
    for order in ORDERS {
        for (closed, holder) in [(&["Plans"][..], "Plans"), (&["Q1", "Plans"][..], "Plans"), (&["Q1"][..], "Q1")] {
            let mut card = card_with(closed, "b");
            moved(&mut card, &mut files(), 0, "Plans/Q1/b.md", order);
            assert_eq!(card.pane.selected, Some(card.row(holder)), "{order:?} {closed:?}");
            assert!(!card.names().contains(&"b".to_string()), "the folder stays closed");
        }
    }
}

#[test]
fn another_selected_row_stays_selected() {
    for order in ORDERS {
        let mut card = card_with(&[], "z");
        moved(&mut card, &mut files(), 0, "archive/b.md", order);
        assert_eq!(card.pane.selected, Some(card.row("z")), "{order:?}");
    }
}

#[test]
fn the_selection_stays_on_the_same_card() {
    for order in ORDERS {
        let mut card = Card::new(&FILES);
        card.agents = Agents::new(vec![at(1, DIR), at(2, DIR)]);
        card.pane.expanded.insert(key(2));
        card.pane.notes_open.insert(Folder::local(PathBuf::from(DIR)), true);
        card.settle();
        let second = |card: &Card| laid(&card.pane).rows.rows.iter().filter(|r| r.name == "b").nth(1).map(Row::key).expect("two cards");
        card.pane.selected = Some(second(&card));
        moved(&mut card, &mut files(), 0, "archive/b.md", order);
        assert_eq!(card.pane.selected, Some(second(&card)), "{order:?}");
    }
}

#[test]
fn delete_after_a_move_asks_about_the_note_at_its_new_file() {
    for order in ORDERS {
        let mut card = card_with(&[], "b");
        card.pane.highlight(card.row("b"));
        moved(&mut card, &mut files(), 0, "archive/b.md", order);
        assert_eq!(card.pane.highlighted(), Some(card.row("b")), "{order:?}: the highlight goes with it");
        card.press(Key::Delete);
        let asked: Vec<_> = card.pane.requests.iter().map(|r| matches!(r, Request::DeleteNote { file, .. } if file == "archive/b.md")).collect();
        assert_eq!(asked, [true], "{order:?}: {:?}", card.pane.requests);
    }
}

#[test]
fn a_move_shows_no_highlight_that_wasnt_showing() {
    for order in ORDERS {
        let mut card = card_with(&[], "b");
        moved(&mut card, &mut files(), 0, "archive/b.md", order);
        assert_eq!((card.pane.selected, card.pane.highlighted()), (Some(card.row("b")), None), "{order:?}");
    }
    // One put away by a click before the move is told of stays away.
    let (mut card, folder) = (card_with(&[], "b"), Folder::local(PathBuf::from(DIR)));
    card.pane.highlight(card.row("b"));
    let mut files = files();
    files[0] = "archive/b.md".into();
    set(&mut card.lib, &files);
    card.settle();
    card.pane.view.unkey();
    card.pane.note_moved(&folder, "b.md", "archive/b.md");
    card.settle();
    assert_eq!((card.pane.selected, card.pane.highlighted()), (Some(card.row("b")), None));
}

#[test]
fn a_note_that_is_gone_is_not_waited_for() {
    let mut card = card_with(&[], "b");
    let folder = Folder::local(PathBuf::from(DIR));
    // Neither file is listed: the move was followed by a delete.
    set(&mut card.lib, &files()[1..]);
    card.pane.note_moved(&folder, "b.md", "archive/b.md");
    card.settle();
    let fallen = card.pane.selected;
    assert!(fallen.is_some());
    let mut later = files();
    later[0] = "archive/b.md".into();
    set(&mut card.lib, &later);
    card.settle();
    assert_eq!(card.pane.selected, fallen, "a later note of that name takes nothing");
}
