//! The glass on what's selected, and on the folder a drop would go into.

use egui::{Color32, Event, Key, Modifiers, PointerButton, Rect, Shape, StrokeKind, Vec2};

use super::{Harness, OTHER_ACCENT, drop_fill, long_folder};
use crate::config::{Config, View};
use crate::file_explorer::input::{ExplorerDrag, Ghost};
use crate::file_explorer::tests::fixture;
use crate::file_explorer::view::items::{background_rect, sizes};
use crate::file_explorer::view::listing::CURSOR_TINT;
use crate::ui::theme::Theme;

fn accent() -> Color32 {
    Theme::from_config(&Config::default()).accent
}

/// The glass at full strength drawn in the last frame (its flat fallback: there is no GL here).
fn glasses(h: &Harness) -> Vec<Rect> {
    filled(h, accent().gamma_multiply(0.25))
}

/// The soft tint on a selected item, `missing` strong.
fn tint(missing: f32) -> Color32 {
    Color32::from_white_alpha(CURSOR_TINT).gamma_multiply(missing)
}

/// The rectangles filled with `fill` in the last frame.
fn filled(h: &Harness, fill: Color32) -> Vec<Rect> {
    h.shapes.iter().filter_map(|s| if let Shape::Rect(r) = s { (r.fill == fill).then_some(r.rect) } else { None }).collect()
}

fn glass(h: &Harness) -> Rect {
    let all = glasses(h);
    assert_eq!(all.len(), 1, "one glass: {all:?}");
    all[0]
}

/// Where item `i`'s background is on screen.
fn item(h: &Harness, i: usize) -> Rect {
    let l = h.b.layout.expect("laid out");
    background_rect(h.b.view, l.item_rect(i, h.b.scroll.pos), &sizes(false, 1.0))
}

fn close(a: Rect, b: Rect) -> bool {
    a.min.distance(b.min) < 0.5 && a.max.distance(b.max) < 0.5
}

fn run(h: &mut Harness, frames: usize) {
    for _ in 0..frames {
        h.frame(vec![]);
    }
}

/// The glass is on its way from item `from` to item `to`, then lands.
fn assert_glides(h: &mut Harness, from: usize, to: usize) {
    let (a, b) = (item(h, from), item(h, to));
    h.frame(vec![]);
    h.frame(vec![]);
    let mid = glass(h);
    assert!(!close(mid, a) && !close(mid, b), "{mid:?} between {a:?} and {b:?}");
    assert!(a.union(b).expand(0.5).contains_rect(mid), "{mid:?} between {a:?} and {b:?}");
    run(h, 6);
    assert!(close(glass(h), b), "{:?} on {b:?}", glass(h));
}

/// Press on item `i`, so the selection moves there in the last frame.
fn press_item(h: &mut Harness, i: usize) {
    let at = item(h, i).center();
    h.frame(vec![Event::PointerMoved(at)]);
    let button = PointerButton::Primary;
    h.frame(vec![Event::PointerButton { pos: at, button, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::PointerButton { pos: at, button, pressed: false, modifiers: Modifiers::NONE }]);
}

fn click_glides(view: View, name: &str) {
    let dir = fixture(name);
    let mut h = Harness::new(dir.clone());
    h.b.view = view;
    run(&mut h, 8);
    assert!(close(glass(&h), item(&h, 0)));
    let at = item(&h, 2).center();
    h.click_at(at, PointerButton::Primary);
    // The click's last frames have already started the glide.
    let (a, b) = (item(&h, 0), item(&h, 2));
    let mid = glass(&h);
    assert!(!close(mid, a) && !close(mid, b), "{mid:?} between {a:?} and {b:?}");
    assert!(a.union(b).expand(0.5).contains_rect(mid), "{mid:?} between {a:?} and {b:?}");
    run(&mut h, 8);
    assert!(close(glass(&h), b), "{:?} on {b:?}", glass(&h));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clicking_another_row_glides_the_glass_there() {
    click_glides(View::List, "glass-list");
}

#[test]
fn clicking_another_tile_glides_the_glass_there() {
    click_glides(View::Grid, "glass-grid");
}

#[test]
fn arrow_keys_glide_the_glass() {
    let dir = fixture("glass-keys");
    let mut h = Harness::new(dir.clone());
    run(&mut h, 8);
    h.b.key(Key::ArrowDown, Modifiers::NONE);
    assert_glides(&mut h, 0, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn several_marked_items_have_still_glass() {
    let dir = fixture("glass-many");
    let mut h = Harness::new(dir.clone());
    press_item(&mut h, 0);
    h.b.marked = h.b.entries.iter().take(3).map(|e| e.path.clone()).collect();
    h.frame(vec![Event::PointerGone]);
    let now = glasses(&h);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!((0..3).all(|i| close(now[i], item(&h, i))), "{now:?}");
    h.frame(vec![]);
    assert_eq!(glasses(&h), now);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_glass_scrolls_with_its_row() {
    let (dir, mut h) = long_folder("glass-scroll");
    press_item(&mut h, 5);
    run(&mut h, 8);
    let before = glass(&h);
    h.b.scroll.set(30.0);
    h.frame(vec![Event::PointerGone]);
    assert!(close(glass(&h), item(&h, 5)), "{:?} on {:?}", glass(&h), item(&h, 5));
    assert!((before.top() - glass(&h).top() - 30.0).abs() < 0.5);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_folder_under_dragged_files_gets_an_accent_rim() {
    let dir = fixture("glass-drop");
    let mut h = Harness::new(dir.clone());
    h.theme.accent = OTHER_ACCENT;
    let src_i = h.b.entries.iter().position(|e| e.name == "zeta.txt").unwrap();
    let dst_i = h.b.entries.iter().position(|e| e.name == "beta").unwrap();
    let (from, to) = (h.row(src_i), h.row(dst_i));
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(true, from)]);
    for k in 1..=10 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 10.0))]);
    }
    let rims: Vec<Rect> = h
        .shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if r.stroke.color == OTHER_ACCENT && r.stroke.width == 1.5 && r.stroke_kind == StrokeKind::Inside => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(rims.len(), 1, "{rims:?}");
    assert!(close(rims[0], item(&h, dst_i)), "{:?} on {:?}", rims[0], item(&h, dst_i));
    assert_eq!(filled(&h, drop_fill(OTHER_ACCENT)), rims, "its glass");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Files dragged from another pane over the folder that is selected here.
#[test]
fn a_drop_target_that_is_selected_has_one_glass() {
    let dir = fixture("glass-drop-selected");
    let mut h = Harness::new(dir.clone());
    let beta = h.b.entries.iter().position(|e| e.name == "beta").unwrap();
    press_item(&mut h, beta);
    run(&mut h, 8);
    assert!(close(glass(&h), item(&h, beta)));
    let lead = h.b.entries.iter().find(|e| e.name == "zeta.txt").unwrap().clone();
    let ghost = Ghost { lead, count: 1, size: Vec2::splat(16.0), grab: Vec2::ZERO, large: false, in_home: false, scale: 1.0 };
    let drag = ExplorerDrag { paths: vec!["/elsewhere/file.txt".into()], origin: h.b.origin(), ghost };
    egui::DragAndDrop::set_payload(&h.ctx, drag);
    let at = item(&h, beta).center();
    h.frame(vec![Event::PointerMoved(at)]);
    assert_eq!(filled(&h, drop_fill(accent())).len(), 1);
    assert_eq!(glasses(&h), []);
    assert_eq!(filled(&h, tint(1.0)), []);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Down held for over a second, repeating every 33 ms: every frame marks the selected row, and
/// the glass isn't far behind it.
#[test]
fn a_held_arrow_key_keeps_the_selected_row_marked() {
    let (dir, mut h) = long_folder("glass-held");
    run(&mut h, 8);
    for i in 1..=40 {
        h.b.key(Key::ArrowDown, Modifiers::NONE);
        h.frame_after(0.033, vec![]);
        assert_eq!(h.b.selected, i);
        let row = item(&h, i);
        let marked = filled(&h, tint(1.0));
        assert!(marked.len() == 1 && close(marked[0], row), "{marked:?} on {row:?}");
        let behind = (row.top() - glass(&h).top()) / row.height();
        assert!((0.0..=6.0).contains(&behind), "{behind} rows behind after {i} moves");
    }
    run(&mut h, 8);
    assert!(close(glass(&h), item(&h, 40)));
    assert_eq!(h.shapes.iter().filter(|s| matches!(s, Shape::Rect(r) if close(r.rect, item(&h, 40)))).count(), 1, "only the glass");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_glide_asks_for_frames_until_it_lands() {
    let dir = fixture("glass-repaint");
    let mut h = Harness::new(dir.clone());
    run(&mut h, 12);
    // Another test's file change may make this pane re-read, which takes a frame or two.
    let goes_quiet = |h: &mut Harness| {
        (0..20).any(|_| {
            h.frame(vec![]);
            !h.repaint.is_zero()
        })
    };
    assert!(goes_quiet(&mut h), "at rest");
    h.b.key(Key::ArrowDown, Modifiers::NONE);
    // egui itself asks for the frame after an input; these have none.
    for k in 0..5 {
        h.frame(vec![]);
        assert!(h.repaint.is_zero(), "frame {k} of the glide");
    }
    run(&mut h, 4);
    assert!(close(glass(&h), item(&h, 1)));
    assert!(goes_quiet(&mut h), "landed");
    std::fs::remove_dir_all(dir).unwrap();
}
