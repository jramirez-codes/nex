//! Dragging: items onto folders, and telling a drag of files from one of the scrollbar.

use super::*;

/// Dragging an item holds its own icon, at the size it has in the listing, where it was
/// grabbed; the picture handed to the compositor for outside the window matches it.
#[test]
fn drag_shows_the_items_icon_at_its_size() {
    let dir = fixture("drag-ghost");
    for view in [crate::config::View::List, crate::config::View::Grid] {
        let mut h = Harness::new(dir.clone());
        h.b.view = view;
        h.frame(vec![]);
        let layout = h.b.layout.expect("laid out");
        let s = crate::file_explorer::view::items::sizes(false, 1.0);
        let item = layout.item_rect(0, 0.0);
        let icon = match view {
            crate::config::View::List => crate::file_explorer::view::items::row_icon_rect(item, &s, false),
            crate::config::View::Grid => crate::file_explorer::view::items::tile_icon_rect(item, &s, h.b.entries[0].is_dir),
        };
        let at = icon.center() + Vec2::new(2.0, 1.0);
        let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![button(true, at)]);
        h.frame(vec![Event::PointerMoved(at + Vec2::new(30.0, 30.0))]);
        let drag = egui::DragAndDrop::payload::<crate::file_explorer::ExplorerDrag>(&h.ctx).expect("dragging");
        assert_eq!(drag.ghost.size, icon.size());
        assert_eq!(drag.ghost.grab, at - icon.min);

        let mut image = None;
        let _ = h.ctx.run(RawInput::default(), |ctx| image = crate::file_explorer::drag_image(ctx, &h.theme, &drag));
        let img = image.expect("an image");
        // The icon plus a pixel of margin, with the pointer where it was grabbed.
        assert!(img.size[0] as f32 >= icon.width() && img.size[0] as f32 <= icon.width() + 4.0, "{:?} vs {icon:?}", img.size);
        assert!((img.hotspot[0] - drag.ghost.grab.x.round() as i32).abs() <= 2, "{:?}", img.hotspot);
        let opaque = img.pixels.iter().filter(|p| p[3] > 200).count();
        assert!(opaque > img.pixels.len() / 4, "{opaque} of {} pixels drawn", img.pixels.len());
        if std::env::var_os("NEX_DUMP_GHOST").is_some() {
            for row in img.pixels.chunks(img.size[0]) {
                eprintln!(
                    "{}",
                    row.iter()
                        .map(|p| match p[3] {
                            0..=40 => ' ',
                            41..=200 => '+',
                            _ => '#',
                        })
                        .collect::<String>()
                );
            }
        }
        egui::DragAndDrop::clear_payload(&h.ctx);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Dragging a file onto a folder moves it, and the listing drops it once the move finishes.
#[test]
fn drag_onto_folder_moves_and_updates_listing() {
    let dir = fixture("drag-move");
    let mut h = Harness::new(dir.clone());
    let src_i = h.b.entries.iter().position(|e| e.name == "zeta.txt").unwrap();
    let dst_i = h.b.entries.iter().position(|e| e.name == "beta").unwrap();
    let (from, to) = (h.row(src_i), h.row(dst_i));
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(true, from)]);
    for k in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 10.0))]);
    }
    h.frame(vec![button(false, to)]);
    for _ in 0..20 {
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(dir.join("beta/zeta.txt").exists() && !dir.join("zeta.txt").exists());
    assert!(!h.b.entries.iter().any(|e| e.name == "zeta.txt"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_touch_drag_of_selected_items_does_not_scroll() {
    let (dir, mut h) = long_folder("ui-drag-marked");
    h.b.selecting = true;
    h.b.toggle_mark(8);
    h.frame(vec![]);
    let from = h.row(8);
    touch(&mut h, TouchPhase::Start, from);
    for k in 1..=5 {
        touch(&mut h, TouchPhase::Move, from - Vec2::new(0.0, 20.0 * k as f32));
    }
    assert!(egui::DragAndDrop::payload::<crate::file_explorer::ExplorerDrag>(&h.ctx).is_some(), "not dragging");
    assert_eq!(h.b.scroll.pos, 0.0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The scrollbar's thumb lies over the rows: dragging it with the mouse scrolls, and leaves the
/// files under it alone; a finger there just scrolls the listing.
#[test]
fn dragging_the_scrollbar_does_not_drag_files() {
    let (dir, mut h) = long_folder("ui-scrollbar");
    let (list, ..) = layout_of(&h);
    let from = Pos2::new(list.right() - 6.0, list.top() + 20.0);
    let to = from + Vec2::new(0.0, 100.0);
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let dragging = |h: &Harness| egui::DragAndDrop::payload::<crate::file_explorer::ExplorerDrag>(&h.ctx).is_some();
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(true, from)]);
    for k in 1..=5 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 5.0))]);
        assert!(!dragging(&h), "the mouse picked up a file");
    }
    h.frame(vec![button(false, to)]);
    assert!(h.b.scroll.pos > 50.0, "the thumb didn't scroll: {}", h.b.scroll.pos);

    // A finger on the thumb scrolls the listing as anywhere else: it follows the finger (a
    // swipe up scrolls down), not the thumb.
    h.b.scroll.set(0.0);
    settle(&mut h);
    let edge = Pos2::new(list.right() - 6.0, list.top() + 200.0);
    swipe(&mut h, edge, edge - Vec2::new(0.0, 100.0), 20);
    settle(&mut h);
    assert!((h.b.scroll.pos - 100.0).abs() < 15.0 && !dragging(&h), "a finger on the thumb: {}", h.b.scroll.pos);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Only the scrollbar's thumb takes the mouse: a click on a row's right edge below it, where the
/// sizes and dates are, still selects the row.
#[test]
fn a_rows_right_edge_below_the_thumb_is_the_rows() {
    let (dir, mut h) = long_folder("ui-scrollbar-edge");
    let (list, ..) = layout_of(&h);
    h.b.selected = 0;
    let at = Pos2::new(list.right() - 5.0, h.row(20).y);
    h.click_at(at, PointerButton::Primary);
    assert_eq!(h.b.selected, 20, "the click went to the scrollbar");
    std::fs::remove_dir_all(dir).unwrap();
}
