//! The right-click menu and the action bar: what their buttons do, and how they fit the pane.

use super::*;

#[test]
fn a_new_phone_explorer_is_sized_for_its_pane_before_any_input() {
    use crate::config::View;
    use crate::file_explorer::view::items::sizes;
    let dir = fixture("ui-first-size");
    for view in [View::List, View::Grid] {
        // As `App::explorer_at` makes it on a phone.
        let mut b = FileExplorer::new(dir.clone());
        b.view = view;
        b.touch = true;
        let mut h = Harness::with(b, 360.0);
        let s = sizes(true, 1.0);
        let (list, cols, item) = layout_of(&h);
        // The listing fills the pane's width, under a touch-sized path bar.
        assert_eq!((list.left(), list.right()), (0.0, 360.0), "{view:?}: {list:?}");
        assert_eq!(list.top(), s.bar + 4.0, "{view:?}: {list:?}");
        match view {
            View::List => assert_eq!((cols, item), (1, Vec2::new(360.0, s.row))),
            View::Grid => {
                let cols_fit = (360.0 / s.tile.x).floor() as usize;
                assert_eq!((cols, item), (cols_fit, Vec2::new(360.0 / cols_fit as f32, s.tile.y)), "{view:?}");
            }
        }
        // A tap (on empty space below the items) changes nothing about the size.
        let below = Pos2::new(180.0, list.bottom() - 10.0);
        let touch = |phase, extra: Vec<Event>| {
            let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos: below, force: None }];
            ev.extend(extra);
            ev
        };
        h.frame(touch(
            TouchPhase::Start,
            vec![
                Event::PointerMoved(below),
                Event::PointerButton { pos: below, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            ],
        ));
        h.frame(touch(
            TouchPhase::End,
            vec![Event::PointerButton { pos: below, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }, Event::PointerGone],
        ));
        h.frame(vec![]);
        assert!(h.b.touch, "{view:?}: the tap came from a touch screen");
        assert_eq!(layout_of(&h), (list, cols, item), "{view:?}: the tap resized the explorer");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn menu_delete_asks_first() {
    let dir = fixture("ui-delete");
    let mut h = Harness::new(dir.clone());
    h.click_at(h.row(3), PointerButton::Secondary);
    h.click_label("Delete…");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert_eq!(h.b.confirm_delete.as_deref(), Some(&[dir.join("zeta.txt")][..]), "nodes: {:?}", h.nodes.iter().map(|n| &n.0).collect::<Vec<_>>());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn menu_properties_opens() {
    let dir = fixture("ui-props");
    let mut h = Harness::new(dir.clone());
    h.click_at(h.row(3), PointerButton::Secondary);
    h.click_label("Properties…");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.b.properties.is_some(), "nodes: {:?}", h.nodes.iter().map(|n| &n.0).collect::<Vec<_>>());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn quick_clicks_in_the_menu() {
    let dir = fixture("ui-quick");
    let mut h = Harness::new(dir.clone());
    h.quick_click_at(h.row(3), PointerButton::Secondary);
    let r = h.find("Delete…").expect("menu open");
    h.quick_click_at(r.center(), PointerButton::Primary);
    h.frame(vec![]);
    assert!(h.b.confirm_delete.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A folder with enough files that the menu opens over other rows, and `file03.txt`
/// left-clicked (as people do) then right-clicked. Returns its path.
fn menu_over_rows(h: &mut Harness, dir: &std::path::Path) -> PathBuf {
    for i in 0..20 {
        std::fs::write(dir.join(format!("file{i:02}.txt")), "x").unwrap();
    }
    h.b.refresh();
    h.frame(vec![]);
    let target = h.b.entries.iter().position(|e| e.name == "file03.txt").unwrap();
    h.click_at(h.row(target), PointerButton::Primary);
    h.click_at(h.row(target), PointerButton::Secondary);
    dir.join("file03.txt")
}

#[test]
fn menu_delete_over_other_rows_asks_first() {
    let dir = fixture("ui-rows-delete");
    let mut h = Harness::new(dir.clone());
    let file = menu_over_rows(&mut h, &dir);
    h.click_label("Delete…");
    assert_eq!(h.b.confirm_delete.as_deref(), Some(&[file.clone()][..]));
    // The dialog stays up, and nothing is deleted until it's confirmed.
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert!(h.find("Delete").is_some() && h.find("Cancel").is_some() && file.exists());
    h.click_label("Delete");
    for _ in 0..10 {
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!file.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn menu_properties_over_other_rows() {
    let dir = fixture("ui-rows-props");
    let mut h = Harness::new(dir.clone());
    let file = menu_over_rows(&mut h, &dir);
    h.click_label("Properties…");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.find("Close").is_some(), "no dialog: {:?}", h.nodes.iter().map(|n| &n.0).collect::<Vec<_>>());
    assert!(h.nodes.iter().any(|(l, _)| l.contains("file03.txt")) || h.b.properties.as_ref().is_some_and(|p| p.path() == file));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn menu_open_with_over_other_rows() {
    let dir = fixture("ui-rows-openwith");
    let mut h = Harness::new(dir.clone());
    // A stand-in app (`true` ignores the file) so the test doesn't start a real one.
    let app = crate::platform::AppChoice { name: "Stand-in".into(), command: "true".into(), default: true };
    h.b.open_with = Some(crate::file_explorer::input::edit::OpenWith::known(dir.join("file03.txt"), vec![app]));
    menu_over_rows(&mut h, &dir);
    let r = h.find("Open With ⏵").expect("Open With in the menu");
    h.frame(vec![Event::PointerMoved(r.center())]);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    h.click_label("Stand-in  (default)");
    let status = h.b.status.as_ref().map(|s| s.text.clone());
    assert_eq!(status.as_deref(), Some("Opening with Stand-in…"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn open_with_apps_of_the_same_name_are_separate_rows() {
    let dir = fixture("ui-openwith-twins");
    let mut h = Harness::new(dir.clone());
    let app = |command: &str| crate::platform::AppChoice { name: "Stand-in".into(), command: command.into(), default: false };
    h.b.open_with = Some(crate::file_explorer::input::edit::OpenWith::known(dir.join("file03.txt"), vec![app("true"), app("cp %f picked.txt")]));
    menu_over_rows(&mut h, &dir);
    let r = h.find("Open With ⏵").expect("Open With in the menu");
    h.frame(vec![Event::PointerMoved(r.center())]);
    for _ in 0..3 {
        h.frame(vec![]);
    }
    let mut rows: Vec<Rect> = h.nodes.iter().filter(|(l, _)| l == "Stand-in").map(|(_, r)| *r).collect();
    rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[0].bottom() <= rows[1].top(), "{rows:?}");
    h.click_at(rows[1].center(), PointerButton::Primary);
    let status = h.b.status.as_ref().map(|s| s.text.clone());
    assert_eq!(status.as_deref(), Some("Opening with Stand-in…"));
    h.frame(vec![]);
    assert!(!drawn(&h, "Stand-in"), "the pick closes the menu");
    // The second app copies the file. (Only Linux runs an app's command line.)
    if cfg!(target_os = "linux") {
        let picked = dir.join("picked.txt");
        let ran = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            picked.exists()
        });
        assert!(ran, "the second app wasn't the one picked");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the menu offers follows the pane: its clipboard, marks, view and hidden files.
#[test]
fn the_menu_follows_the_panes_state() {
    use crate::config::View;
    use crate::file_explorer::fs::transfer::{Clip, set_clipboard};
    let dir = fixture("ui-menu-state");
    let clip = || Some(Clip { paths: vec![dir.join("zeta.txt")], cut: false, origin: Default::default() });
    // Which of `labels` the menu over `at` draws, in a pane set up by `set`.
    let offers = |set: &dyn Fn(&mut FileExplorer), at: Pos2, labels: &[&str]| -> Vec<bool> {
        let mut h = Harness::new(dir.clone());
        set(&mut h.b);
        h.frame(vec![]);
        h.click_at(at, PointerButton::Secondary);
        h.frame(vec![]);
        assert!(egui::Popup::is_any_open(&h.ctx));
        labels.iter().map(|l| drawn(&h, l)).collect()
    };
    let empty = Pos2::new(400.0, 400.0);
    let labels = ["Paste here", "Grid view", "List view", "Show hidden files", "Hide hidden files"];
    assert_eq!(offers(&|_| {}, empty, &labels), [false, true, false, true, false]);
    assert_eq!(offers(&|b| b.view = View::Grid, empty, &labels), [false, false, true, true, false]);
    assert_eq!(offers(&|b| b.show_hidden = true, empty, &labels), [false, true, false, false, true]);
    set_clipboard(clip());
    assert_eq!(offers(&|_| {}, empty, &labels), [true, true, false, true, false]);
    set_clipboard(None);

    let first = Pos2::new(200.0, 46.0);
    let labels = ["Open", "Copy path", "Copy paths", "Rename…", "Paste into folder"];
    assert_eq!(offers(&|_| {}, first, &labels), [true, true, false, true, false]);
    let mark_all = |b: &mut FileExplorer| b.marked = b.entries.iter().map(|e| e.path.clone()).collect();
    assert_eq!(offers(&mark_all, first, &labels), [false, false, true, false, false]);
    set_clipboard(clip());
    assert_eq!(offers(&|_| {}, first, &labels), [true, true, false, true, true]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tabbing_through_the_menu_lights_the_focused_row() {
    let dir = fixture("ui-menu-focus");
    let mut h = Harness::new(dir.clone());
    h.click_at(Pos2::new(400.0, 400.0), PointerButton::Secondary);
    h.frame(vec![Event::PointerGone]);
    let lit = |h: &Harness| -> Vec<Rect> {
        let fill = crate::ui::theme::white_alpha(18);
        h.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = s { (r.fill == fill).then_some(r.rect) } else { None }).collect()
    };
    let row = h.find("Select all").expect("in the menu");
    let on_row = |h: &Harness| lit(h).iter().any(|r| row.contains_rect(*r));
    assert!(!on_row(&h));
    let tab = Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let reached = (0..60).any(|_| {
        h.frame(vec![tab.clone()]);
        h.frame(vec![]);
        on_row(&h)
    });
    assert!(reached, "Tab never lit “Select all”");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn action_bar_delete_asks_first() {
    let dir = fixture("ui-bar-delete");
    let mut h = Harness::new(dir.clone());
    // Ctrl+click marks an item, which brings up the action bar.
    let at = h.row(3);
    h.mods = Modifiers::COMMAND;
    h.click_at(at, PointerButton::Primary);
    h.mods = Modifiers::NONE;
    h.frame(vec![]);
    h.click_label("Delete");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.b.confirm_delete.is_some() && h.find("Cancel").is_some());
    assert!(dir.join("zeta.txt").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

/// In a narrow pane the action bar's icon buttons all stay inside it, side by side without
/// overlapping, and still work.
#[test]
fn action_bar_fits_a_narrow_pane() {
    let dir = fixture("ui-bar-narrow");
    let mut h = Harness::new(dir.clone());
    h.width = 150.0;
    h.frame(vec![]);
    // Select one item, then Ctrl+click it: just that one is marked, so Rename shows too.
    let at = Pos2::new(60.0, h.row(3).y);
    h.click_at(at, PointerButton::Primary);
    h.mods = Modifiers::COMMAND;
    h.click_at(at, PointerButton::Primary);
    h.mods = Modifiers::NONE;
    h.frame(vec![]);
    let labels = ["Select all", "Copy", "Cut", "Rename", "Delete", "Done"];
    let rects: Vec<Rect> = labels.iter().map(|l| h.find(l).unwrap_or_else(|| panic!("no “{l}” button"))).collect();
    for (k, r) in rects.iter().enumerate() {
        assert!(r.left() >= 0.0 && r.right() <= 150.0, "{} at {r:?}", labels[k]);
        assert!(r.width() >= 16.0, "{} is {r:?}", labels[k]);
        if k > 0 {
            assert!(rects[k - 1].right() <= r.left(), "{} overlaps {}", labels[k - 1], labels[k]);
        }
    }
    h.click_label("Delete");
    for _ in 0..3 {
        h.frame(vec![]);
    }
    assert!(h.b.confirm_delete.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Whether the last frame drew `text`.
fn drawn(h: &Harness, text: &str) -> bool {
    h.shapes.iter().any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == text))
}

#[test]
fn a_long_press_opens_a_finger_sized_menu_and_escape_closes_it() {
    let dir = fixture("ui-long-press");
    let mut h = Harness::new(dir.clone());
    let at = h.row(3);
    touch(&mut h, TouchPhase::Start, at);
    for _ in 0..25 {
        h.frame(vec![]);
    }
    for label in ["Open", "Copy", "Delete…"] {
        let r = h.find(label).unwrap_or_else(|| panic!("no “{label}” in the menu"));
        assert_eq!(r.height(), crate::ui::overlays::edit_menu::HEIGHT, "{label}: {r:?}");
        assert!(r.width() >= 200.0, "{label}: {r:?}");
    }
    assert!(drawn(&h, "Delete…"));
    touch(&mut h, TouchPhase::End, at);
    h.frame(vec![]);
    assert!(drawn(&h, "Delete…"), "lifting the finger leaves the menu open");

    let escape = Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    h.frame(vec![escape]);
    for _ in 0..10 {
        h.frame(vec![]);
    }
    assert!(!drawn(&h, "Delete…"), "the menu is still up");
    assert!(h.b.confirm_delete.is_none() && h.b.properties.is_none() && h.b.status.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_menu_stays_on_screen_near_the_bottom_right_corner() {
    let dir = fixture("ui-menu-corner");
    let mut h = Harness::new(dir.clone());
    h.click_at(Pos2::new(790.0, 590.0), PointerButton::Secondary);
    h.frame(vec![]);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    for label in ["Create Folder…", "Select all", "Show hidden files", "Folder Properties…"] {
        let r = h.find(label).unwrap_or_else(|| panic!("no “{label}” in the menu"));
        assert!(screen.contains_rect(r), "{label}: {r:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
