//! What floats over the listing: the action bar and the type-to-find pill.

use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, TouchPhase};

use super::{Harness, layout_of, long_folder, settle, swipe, touch};
use crate::file_explorer::FileExplorer;
use crate::file_explorer::tests::fixture;

/// Mark item `i`, which brings up the action bar, and return the bar's rect.
fn mark(h: &mut Harness, i: usize) -> Rect {
    h.b.toggle_mark(i);
    h.frame(vec![]);
    h.b.bar_rect.expect("a marked item shows the bar")
}

/// The top of row `i` of the list view, as scrolled.
fn row_top(h: &Harness, i: usize) -> f32 {
    let (list, _, item) = layout_of(h);
    list.top() + i as f32 * item.y - h.b.scroll.pos
}

/// The row under the height `y`.
fn row_at(h: &Harness, y: f32) -> usize {
    let (list, _, item) = layout_of(h);
    ((y - list.top() + h.b.scroll.pos) / item.y) as usize
}

/// A spot on the bar left of its buttons, with a row under it.
fn bare_bar(bar: Rect) -> Pos2 {
    Pos2::new(bar.left() + 120.0, bar.center().y)
}

/// Where in the last frame's paint order the text `s` is, and where it was drawn.
fn text_shape(h: &Harness, s: &str) -> (usize, Rect) {
    let found = h.shapes.iter().enumerate().find_map(|(i, shape)| match shape {
        Shape::Text(t) if t.galley.text() == s => Some((i, t.visual_bounding_rect())),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no text “{s}”"))
}

/// Drag from `from` to `to` with the mouse, and drop there.
fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(true, from)]);
    for k in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 10.0))]);
    }
    h.frame(vec![button(false, to)]);
}

#[test]
fn the_bar_floats_over_a_listing_that_keeps_its_rect() {
    let (dir, _) = long_folder("float-rect");
    for width in [500.0, 1200.0] {
        let mut h = Harness::with(FileExplorer::new(dir.clone()), width);
        assert_eq!(h.b.bar_rect, None);
        let list = layout_of(&h).0;
        let bar = mark(&mut h, 0);
        assert_eq!(layout_of(&h).0, list);
        assert!(list.contains_rect(bar), "{bar:?} in {list:?}");
        assert!((list.bottom() - bar.bottom() - 6.0).abs() < 0.5);
        if width < 640.0 {
            assert!((bar.left() - list.left() - 6.0).abs() < 0.5 && (list.right() - bar.right() - 6.0).abs() < 0.5);
        } else {
            assert!((bar.width() - 640.0).abs() < 0.5 && (bar.center().x - list.center().x).abs() < 0.5, "{bar:?}");
        }
        h.b.toggle_mark(0);
        h.frame(vec![]);
        assert_eq!(h.b.bar_rect, None);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_last_row_scrolls_clear_of_the_bar() {
    let (dir, mut h) = long_folder("float-end");
    let bar = mark(&mut h, 0);
    let n = h.b.entries.len();
    h.b.scroll.set(f32::MAX);
    h.frame(vec![]);
    assert!(row_top(&h, n) <= bar.top(), "{} under {bar:?}", row_top(&h, n));

    h.b.scroll.set(0.0);
    h.frame(vec![]);
    assert!(h.b.key(Key::End, Modifiers::NONE));
    settle(&mut h);
    assert_eq!(h.b.selected, n - 1);
    assert!(row_top(&h, n) <= bar.top() && row_top(&h, n - 1) >= layout_of(&h).0.top());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_scrollbar_ends_above_the_bar() {
    let (dir, mut h) = long_folder("float-scrollbar");
    let bar = mark(&mut h, 0);
    h.b.scroll.set(f32::MAX);
    // The scrollbar shows while the pointer is over the listing.
    let at = h.row(3);
    h.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..5 {
        h.frame(vec![]);
    }
    let edge = layout_of(&h).0.right() - 3.0;
    let thumb = h.shapes.iter().find_map(|s| match s {
        Shape::Rect(r) if (r.rect.right() - edge).abs() < 0.1 && r.rect.width() < 10.0 => Some(r.rect),
        _ => None,
    });
    let thumb = thumb.expect("the scrollbar's thumb");
    assert!(thumb.bottom() <= bar.top() && thumb.bottom() > bar.top() - 12.0, "{thumb:?} by {bar:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_bar_keeps_clicks_and_swipes_from_the_listing() {
    let (dir, mut h) = long_folder("float-input");
    let bar = mark(&mut h, 0);
    let at = bare_bar(bar);
    assert!(row_at(&h, at.y) < h.b.entries.len(), "a row is under the bar");
    let before = (h.b.selected, h.b.marked.clone());
    h.click_at(at, PointerButton::Primary);
    assert_eq!((h.b.selected, h.b.marked.clone()), before);
    h.click_at(at, PointerButton::Secondary);
    assert_eq!((h.b.selected, h.b.marked.clone()), before);
    assert!(!egui::Popup::is_any_open(&h.ctx));

    swipe(&mut h, at, at - egui::vec2(0.0, 250.0), 8);
    settle(&mut h);
    assert_eq!(h.b.scroll.pos, 0.0);
    // The same swipe from above the bar does scroll.
    touch(&mut h, TouchPhase::Start, Pos2::new(at.x, bar.top() - 20.0));
    for k in 1..=8 {
        touch(&mut h, TouchPhase::Move, Pos2::new(at.x, bar.top() - 20.0 - 30.0 * k as f32));
    }
    assert!(h.b.scroll.pos > 0.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dropping_on_the_bar_moves_nothing() {
    let dir = fixture("float-drop");
    for i in 0..40 {
        std::fs::create_dir(dir.join(format!("dir{i:02}"))).unwrap();
    }
    let mut h = Harness::new(dir.clone());
    // Dragging a marked item keeps the marks, and so the bar.
    let bar = mark(&mut h, 0);
    let at = bare_bar(bar);
    let under = &h.b.entries[row_at(&h, at.y)];
    assert!(under.is_dir, "a folder is under the bar");
    let (under, dragged) = (under.path.clone(), h.b.entries[0].path.clone());
    let from = h.row(0);
    drag(&mut h, from, at);
    for _ in 0..20 {
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(dragged.exists() && !under.join(dragged.file_name().unwrap()).exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_listing_is_painted_under_the_bar() {
    let (dir, mut h) = long_folder("float-paint");
    let bar = mark(&mut h, 0);
    let name = h.b.entries[row_at(&h, bar.center().y)].name.clone();
    let (row, at) = text_shape(&h, &name);
    assert!(at.intersects(bar), "{at:?} under {bar:?}");
    let (status, _) = text_shape(&h, "1 item selected");
    assert!(row < status, "{row} then {status}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_find_pill_sits_above_the_bar() {
    let (dir, mut h) = long_folder("float-find");
    // Typing first: a match moves the cursor, which drops any marks.
    assert!(h.b.text("file3"));
    let bar = mark(&mut h, 0);
    let (_, query) = text_shape(&h, "file3");
    assert!(query.bottom() < bar.top(), "{query:?} above {bar:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_crumb_dragged_over_gets_an_accent_rim() {
    let dir: PathBuf = fixture("float-crumb");
    std::fs::write(dir.join("beta/inner.txt"), "i").unwrap();
    let mut h = Harness::with(FileExplorer::new(dir.join("beta")), 1200.0);
    let parent = dir.file_name().unwrap().to_string_lossy().into_owned();
    let over = text_shape(&h, &parent).1.center();
    let accent = h.theme.accent;
    let rim = |h: &Harness| {
        h.shapes.iter().any(|s| matches!(s, Shape::Rect(r) if r.stroke.width == 1.5 && r.stroke.color == accent && r.rect.contains(over)))
    };
    assert!(!rim(&h));
    let from = h.row(0);
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(true, from)]);
    for k in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (over - from) * (k as f32 / 10.0))]);
    }
    h.frame(vec![]);
    assert!(rim(&h));
    std::fs::remove_dir_all(dir).unwrap();
}
