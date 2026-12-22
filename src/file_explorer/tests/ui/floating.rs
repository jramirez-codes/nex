//! What floats over the listing: the action bar and the type-to-find pill.

use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, TouchPhase};

use super::{Harness, OTHER_ACCENT, drop_fill, layout_of, long_folder, settle, swipe, touch};
use crate::file_explorer::FileExplorer;
use crate::file_explorer::input::ExplorerDrag;
use crate::file_explorer::tests::fixture;
use crate::file_explorer::view::action_bar::{BAR_MARGIN, BAR_MAX_WIDTH};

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

/// In the gap between the bar and the pane's bottom.
fn below_bar(bar: Rect) -> Pos2 {
    Pos2::new(bar.left() + 120.0, bar.bottom() + BAR_MARGIN / 2.0)
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// Drag from `from` to `to` with the mouse, and hold there.
fn drag_to(h: &mut Harness, from: Pos2, to: Pos2) {
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 10.0))]);
    }
}

fn release(h: &mut Harness, at: Pos2) {
    h.frame(vec![button(at, false)]);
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
        assert!((list.bottom() - bar.bottom() - BAR_MARGIN).abs() < 0.5);
        if width < BAR_MAX_WIDTH {
            assert!((bar.left() - list.left() - BAR_MARGIN).abs() < 0.5 && (list.right() - bar.right() - BAR_MARGIN).abs() < 0.5);
        } else {
            assert!((bar.width() - BAR_MAX_WIDTH).abs() < 0.5 && (bar.center().x - list.center().x).abs() < 0.5, "{bar:?}");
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
    for at in [at, below_bar(bar)] {
        h.click_at(at, PointerButton::Primary);
        assert_eq!((h.b.selected, h.b.marked.clone()), before, "a click at {at:?}");
        h.click_at(at, PointerButton::Secondary);
        assert_eq!((h.b.selected, h.b.marked.clone()), before, "a right-click at {at:?}");
        assert!(!egui::Popup::is_any_open(&h.ctx));
    }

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
    let bar = mark(&mut h, 0);
    let under = &h.b.entries[row_at(&h, bar.center().y)];
    assert!(under.is_dir, "a folder is under the bar");
    let dragged = h.b.entries[0].path.clone();
    let from = h.row(0);
    // Copying, so that dropping into this very folder would do something too: `copy_drag` reads
    // Ctrl on Linux and Alt on macOS.
    let copy = Modifiers { ctrl: true, alt: true, ..Modifiers::COMMAND };
    // On the bar, and in the gap under it.
    for at in [bare_bar(bar), below_bar(bar)] {
        h.b.marked = [dragged.clone()].into();
        h.frame(vec![]);
        h.mods = copy;
        drag_to(&mut h, from, at);
        let payload = egui::DragAndDrop::payload::<ExplorerDrag>(&h.ctx).expect("a drag under way");
        assert_eq!(payload.paths, [dragged.clone()]);
        release(&mut h, at);
        assert!(h.b.job_summary().is_none() && h.b.status.is_none(), "dropped at {at:?}");
        h.mods = Modifiers::NONE;
        h.frame(vec![]);
        assert!(h.b.job_summary().is_none() && h.b.status.is_none(), "dropped at {at:?}");
    }
    // The same drop above the bar does copy.
    h.b.marked = [dragged.clone()].into();
    h.mods = copy;
    let above = Pos2::new(bar.left() + 120.0, bar.top() - 20.0);
    drag_to(&mut h, from, above);
    release(&mut h, above);
    assert!(h.b.job_summary().is_some() || h.b.status.is_some());
    for _ in 0..200 {
        if h.b.job_summary().is_none() {
            break;
        }
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_wheel_over_the_bar_scrolls_the_listing() {
    let (dir, mut h) = long_folder("float-wheel");
    let at = bare_bar(mark(&mut h, 0));
    let delta = egui::vec2(0.0, -120.0);
    let modifiers = Modifiers::NONE;
    h.frame(vec![Event::PointerMoved(at), Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, modifiers }]);
    settle(&mut h);
    assert!(h.b.scroll.pos > 0.0);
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
    h.theme.accent = OTHER_ACCENT;
    h.frame(vec![]);
    let any = |h: &Harness, look: &dyn Fn(&egui::epaint::RectShape) -> bool| {
        h.shapes.iter().any(|s| matches!(s, Shape::Rect(r) if r.rect.contains(over) && look(r)))
    };
    let rim = |h: &Harness| any(h, &|r| r.stroke.width == 1.5 && r.stroke.color == OTHER_ACCENT);
    let fill = |h: &Harness| any(h, &|r| r.fill == drop_fill(OTHER_ACCENT));
    assert!(!rim(&h) && !fill(&h));
    let from = h.row(0);
    drag_to(&mut h, from, over);
    h.frame(vec![]);
    assert!(rim(&h) && fill(&h));
    std::fs::remove_dir_all(dir).unwrap();
}
