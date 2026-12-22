//! Drives an explorer pane through egui with synthetic pointer events, finding widgets by
//! their accessibility labels, to check what menus and buttons actually do.

use std::path::PathBuf;

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::file_explorer::FileExplorer;
use crate::file_explorer::tests::fixture;
use crate::ui::theme::Theme;

pub(in crate::file_explorer) struct Harness {
    pub(in crate::file_explorer) ctx: egui::Context,
    pub(in crate::file_explorer) b: FileExplorer,
    theme: Theme,
    /// Labeled widgets and where they are. Accessibility updates only carry what changed,
    /// so this keeps every node seen, newest first.
    pub(in crate::file_explorer) nodes: Vec<(String, Rect)>,
    seen: std::collections::HashMap<u64, (String, Rect, u64)>,
    time: f64,
    pass: u64,
    /// Modifier keys held down.
    pub(in crate::file_explorer) mods: Modifiers,
    /// The pane's width.
    pub(in crate::file_explorer) width: f32,
}

impl Harness {
    pub(in crate::file_explorer) fn new(dir: PathBuf) -> Self {
        Self::with(FileExplorer::new(dir), 800.0)
    }

    /// A harness around `b` in a pane `width` wide, after its first two frames (no input).
    pub(in crate::file_explorer) fn with(b: FileExplorer, width: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let theme = Theme::from_config(&crate::config::Config::default());
        let mut h = Self { ctx, b, theme, nodes: Vec::new(), seen: Default::default(), time: 0.0, pass: 0, mods: Modifiers::NONE, width };
        h.frame(vec![]);
        h.frame(vec![]);
        h
    }

    pub(in crate::file_explorer) fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 600.0))),
            time: Some(self.time),
            modifiers: self.mods,
            events,
            ..Default::default()
        };
        let (b, theme) = (&mut self.b, &self.theme);
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                b.paint(ui, ui.painter(), rect, 1, theme);
            });
        });
        self.pass += 1;
        if let Some(update) = out.platform_output.accesskit_update {
            for (id, node) in update.nodes {
                if let (Some(label), Some(r)) = (node.label(), node.bounds()) {
                    let r = Rect::from_min_max(Pos2::new(r.x0 as f32, r.y0 as f32), Pos2::new(r.x1 as f32, r.y1 as f32));
                    self.seen.insert(id.0, (label.to_string(), r, self.pass));
                }
            }
        }
        let mut nodes: Vec<_> = self.seen.values().cloned().collect();
        nodes.sort_by_key(|n| std::cmp::Reverse(n.2));
        self.nodes = nodes.into_iter().map(|(l, r, _)| (l, r)).collect();
    }

    pub(in crate::file_explorer) fn click_at(&mut self, at: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(vec![]);
    }

    /// Press and release in one frame, as a quick click often arrives.
    pub(in crate::file_explorer) fn quick_click_at(&mut self, at: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true), press(false)]);
        self.frame(vec![]);
    }

    pub(in crate::file_explorer) fn find(&self, label: &str) -> Option<Rect> {
        self.nodes.iter().find(|(l, _)| l == label).map(|(_, r)| *r)
    }

    pub(in crate::file_explorer) fn click_label(&mut self, label: &str) {
        let r = self.find(label).unwrap_or_else(|| panic!("no “{label}” in {:?}", self.nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
        self.click_at(r.center(), PointerButton::Primary);
    }

    /// The center of row `i` of the list view.
    pub(in crate::file_explorer) fn row(&self, i: usize) -> Pos2 {
        Pos2::new(200.0, 30.0 + 4.0 + 24.0 * i as f32 + 12.0)
    }
}

/// The listing's layout as last painted: its rect, columns and item size.
fn layout_of(h: &Harness) -> (Rect, usize, Vec2) {
    let l = h.b.layout.expect("the first frames lay the listing out");
    (l.list, l.cols, l.item)
}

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

/// A folder with enough files to overflow the pane.
fn long_folder(name: &str) -> (PathBuf, Harness) {
    let dir = fixture(name);
    for i in 0..40 {
        std::fs::write(dir.join(format!("file{i:02}.txt")), "x").unwrap();
    }
    let h = Harness::new(dir.clone());
    (dir, h)
}

/// Run frames until scrolling (a smoothed wheel, a fling) has stopped.
fn settle(h: &mut Harness) {
    for _ in 0..120 {
        h.frame(vec![]);
    }
}

/// One finger at `pos`, with the pointer events a touch screen also sends.
fn touch(h: &mut Harness, phase: TouchPhase, pos: Pos2) {
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }];
    match phase {
        TouchPhase::Start => ev.extend([Event::PointerMoved(pos), button(true)]),
        TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
        _ => ev.extend([button(false), Event::PointerGone]),
    }
    h.frame(ev);
}

fn swipe(h: &mut Harness, from: Pos2, to: Pos2, steps: usize) {
    touch(h, TouchPhase::Start, from);
    for k in 1..=steps {
        touch(h, TouchPhase::Move, from + (to - from) * (k as f32 / steps as f32));
    }
    touch(h, TouchPhase::End, to);
}

#[test]
fn the_wheel_scrolls_and_ctrl_wheel_does_not() {
    let (dir, mut h) = long_folder("ui-wheel");
    let wheel = |h: &mut Harness, modifiers: Modifiers| {
        h.mods = modifiers;
        let delta = Vec2::new(0.0, -120.0);
        h.frame(vec![Event::PointerMoved(h.row(3)), Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, modifiers }]);
        settle(h);
    };
    wheel(&mut h, Modifiers::NONE);
    let at = h.b.scroll.pos;
    assert!(at > 0.0, "the wheel didn't scroll");
    wheel(&mut h, Modifiers::COMMAND);
    assert_eq!(h.b.scroll.pos, at, "Ctrl+wheel (zoom) scrolled");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_finger_swipe_scrolls_and_flings_on() {
    let (dir, mut h) = long_folder("ui-swipe");
    let from = Pos2::new(200.0, 400.0);
    swipe(&mut h, from, from - Vec2::new(0.0, 200.0), 4);
    let lifted = h.b.scroll.pos;
    assert!(lifted > 100.0, "the finger moved it only {lifted}");
    settle(&mut h);
    assert!(h.b.scroll.pos > lifted + 20.0, "no fling: {lifted} -> {}", h.b.scroll.pos);

    h.b.scroll.set(0.0);
    swipe(&mut h, from, from - Vec2::new(0.0, 100.0), 20);
    settle(&mut h);
    assert!((h.b.scroll.pos - 100.0).abs() < 15.0, "a slow 100pt swipe scrolled {}", h.b.scroll.pos);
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

#[test]
fn arrow_keys_navigate_but_letters_type_to_find() {
    let (dir, mut h) = long_folder("ui-keys");
    h.b.view = crate::config::View::Grid;
    h.frame(vec![]);
    let cols = h.b.cols;
    assert!(cols > 1);
    h.b.selected = 0;
    assert!(h.b.key(egui::Key::ArrowDown, Modifiers::NONE));
    assert_eq!(h.b.selected, cols);
    assert!(!h.b.key(egui::Key::J, Modifiers::NONE), "letters are text here");
    assert!(!h.b.key(egui::Key::ArrowDown, Modifiers::CTRL));
    assert_eq!(h.b.selected, cols);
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

/// A tap that stops a fling only stops it: it doesn't open what's under the finger. A tap once
/// the listing is still opens as ever.
#[test]
fn a_tap_that_stops_a_fling_opens_nothing() {
    let dir = fixture("ui-stop-fling");
    for i in 0..40 {
        std::fs::create_dir_all(dir.join(format!("d{i:02}"))).unwrap();
    }
    let mut h = Harness::new(dir.clone());
    let from = Pos2::new(200.0, 400.0);
    swipe(&mut h, from, from - Vec2::new(0.0, 200.0), 4);
    h.frame(vec![]);
    assert!(h.b.scroll.pan.flinging(&h.ctx), "no fling to stop");
    let at = Pos2::new(200.0, 300.0);
    touch(&mut h, TouchPhase::Start, at);
    touch(&mut h, TouchPhase::End, at);
    settle(&mut h);
    assert_eq!(h.b.dir, dir, "the tap that stopped the fling opened a folder");
    touch(&mut h, TouchPhase::Start, at);
    touch(&mut h, TouchPhase::End, at);
    settle(&mut h);
    assert_ne!(h.b.dir, dir, "a tap on a still listing didn't open the folder");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A press on the very pass a hidden explorer is drawn again isn't taken as stopping its old,
/// stale fling: the tap opens the item.
#[test]
fn a_tap_on_the_pass_a_hidden_explorer_returns_opens_the_item() {
    let dir = fixture("ui-stale-fling-tap");
    for i in 0..40 {
        std::fs::create_dir_all(dir.join(format!("d{i:02}"))).unwrap();
    }
    let mut h = Harness::new(dir.clone());
    let from = Pos2::new(200.0, 400.0);
    swipe(&mut h, from, from - Vec2::new(0.0, 200.0), 4);
    h.frame(vec![]);
    assert!(h.b.scroll.pan.flinging(&h.ctx), "no fling to go stale");
    for _ in 0..3 {
        let _ = h.ctx.run(RawInput::default(), |_| {});
    }
    let at = Pos2::new(200.0, 300.0);
    touch(&mut h, TouchPhase::Start, at);
    touch(&mut h, TouchPhase::End, at);
    settle(&mut h);
    assert_ne!(h.b.dir, dir, "the tap on the returning pass was swallowed as stopping the stale fling");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A finger dragging in the rename field moves its caret; it doesn't scroll the listing.
#[test]
fn a_drag_in_the_rename_field_does_not_scroll() {
    let (dir, mut h) = long_folder("ui-rename-drag");
    h.b.selected = 5;
    h.b.start_rename();
    h.frame(vec![]);
    let field = h.b.rename_rect.expect("the rename field is drawn");
    swipe(&mut h, field.center(), field.center() - Vec2::new(0.0, 120.0), 10);
    settle(&mut h);
    assert_eq!(h.b.scroll.pos, 0.0, "the drag in the field scrolled the listing");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Home / End / Page Up / Page Down still move with Ctrl or Cmd held (Ctrl+End goes to the last
/// item, as in other file managers); the arrows with Ctrl are left to shortcuts.
#[test]
fn ctrl_home_and_end_still_move() {
    let (dir, mut h) = long_folder("ui-ctrl-keys");
    h.b.selected = 3;
    assert!(h.b.key(egui::Key::End, Modifiers::COMMAND));
    assert_eq!(h.b.selected, h.b.entries.len() - 1);
    assert!(h.b.key(egui::Key::Home, Modifiers::CTRL));
    assert_eq!(h.b.selected, 0);
    assert!(h.b.key(egui::Key::PageDown, Modifiers::COMMAND));
    assert!(h.b.selected > 0);
    assert!(!h.b.key(egui::Key::ArrowDown, Modifiers::CTRL));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Fling the listing down from the top; returns with the fling still going.
fn fling(h: &mut Harness) {
    let from = Pos2::new(200.0, 400.0);
    swipe(h, from, from - Vec2::new(0.0, 200.0), 4);
    h.frame(vec![]);
    assert!(h.b.scroll.pan.flinging(&h.ctx), "no fling");
}

/// Going to another folder during a fling shows the new folder from the top: the fling stops.
#[test]
fn a_new_folder_during_a_fling_starts_at_the_top() {
    let (dir, mut h) = long_folder("ui-fling-navigate");
    for i in 0..40 {
        std::fs::write(dir.join("Alpha").join(format!("f{i:02}")), "x").unwrap();
    }
    fling(&mut h);
    h.b.navigate(dir.join("Alpha"));
    settle(&mut h);
    assert_eq!(h.b.scroll.pos, 0.0, "the fling scrolled the new folder");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A key moving the selection during a fling brings it into view, and the fling doesn't carry
/// it off again.
#[test]
fn a_key_during_a_fling_keeps_the_selection_in_view() {
    let (dir, mut h) = long_folder("ui-fling-key");
    fling(&mut h);
    assert!(h.b.key(egui::Key::Home, Modifiers::NONE));
    settle(&mut h);
    assert_eq!((h.b.selected, h.b.scroll.pos), (0, 0.0), "the fling carried the selection off screen");
    std::fs::remove_dir_all(dir).unwrap();
}
