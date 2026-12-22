//! Scrolling the listing: the wheel, finger swipes and flings, and taps during them.

use super::*;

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
