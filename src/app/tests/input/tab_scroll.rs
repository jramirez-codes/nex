//! Phone title-bar tabs (`platform::WINDOW.scroll_tabs`): one width, two and a half to the track, and
//! a strip that swipes sideways, and no hover × on the tabs.

use egui::{Event, Pos2, Rect, Vec2};

use crate::app::tests::{TestApp, btn};

/// The frames these tests run to let the strip settle.
const STRIP_SETTLE: usize = 90;

/// A phone-sized window with `tabs` tabs; `scroll` is `platform::WINDOW.scroll_tabs`: phone
/// tabs, or desktop ones.
fn phone_tabs(tabs: usize, scroll: bool) -> TestApp {
    let mut s = TestApp::new(crate::config::Config::default(), Vec2::new(420.0, 800.0));
    s.app.chrome.strip.scroll = crate::app::chrome::titlebar::TabScroll::new(scroll);
    s.frames(STRIP_SETTLE);
    s.open_tabs(tabs - 1);
    s.frames(STRIP_SETTLE);
    s
}

impl TestApp {
    /// Where each tab was drawn, in tab order.
    fn rects(&self) -> Vec<Rect> {
        self.app.tabs.iter().map(|t| self.app.chrome.strip.tab_rects[&t.uid].rect).collect()
    }
    fn track(&self) -> Rect {
        let r = self.rects();
        // The first tab sits flush with the track's left edge when unscrolled.
        Rect::from_min_max(Pos2::new(r[0].left() + self.app.chrome.strip.scroll.offset, r[0].top()), r[0].max)
    }
}

#[test]
fn tabs_keep_one_width_two_and_a_half_to_the_track() {
    let mut s = phone_tabs(2, true);
    let two = s.rects()[0].width();
    let c = s.ctx.clone();
    for _ in 0..4 {
        s.app.new_tab(&c, None, None);
    }
    s.frames(STRIP_SETTLE);
    let rects = s.rects();
    assert_eq!(rects.len(), 6, "every tab is laid out, scrolled or not");
    for r in &rects {
        assert!((r.width() - two).abs() < 0.01, "tabs don't shrink as more open: {} vs {two}", r.width());
    }
    // The newest tab (shown) was scrolled into view at the end of the track.
    let offset = s.app.chrome.strip.scroll.offset;
    assert!((offset - two * 3.5).abs() < 0.5, "scrolled so the last tab ends the track: {offset}");
    let track = s.track();
    let right = track.left() + 2.5 * two;
    assert!((rects[5].right() - right).abs() < 0.5);
}

#[test]
fn swipe_scrolls_and_tap_still_switches() {
    let mut s = phone_tabs(6, true);
    let before = s.app.chrome.strip.scroll.offset;
    assert!(before > 0.0);
    let shown = s.app.tabs.active();
    let at = s.rects()[shown].center();
    // Swipe right: back toward the first tabs, without switching or reordering.
    let order: Vec<u64> = s.app.tabs.iter().map(|t| t.uid).collect();
    s.drag(at, at + Vec2::new(120.0, 0.0), 10, 0);
    let after = s.app.chrome.strip.scroll.offset;
    assert!(after < before - 100.0, "swipe moved the strip: {before} -> {after}");
    assert_eq!(s.app.tabs.active(), shown);
    assert_eq!(order, s.app.tabs.iter().map(|t| t.uid).collect::<Vec<_>>());
    // It stops at the first tab.
    s.drag(at, at + Vec2::new(400.0, 0.0), 10, 0);
    s.frames(STRIP_SETTLE);
    assert_eq!(s.app.chrome.strip.scroll.offset, 0.0);
    // A tap on the (now visible) first tab shows it.
    let first = s.rects()[0].center();
    s.frame(vec![Event::PointerMoved(first), btn(first, true)]);
    s.frame(vec![btn(first, false)]);
    s.frames(STRIP_SETTLE);
    assert_eq!(s.app.tabs.active(), 0);
}

#[test]
fn active_tab_comes_into_view_once_the_window_has_its_size() {
    let mut s = phone_tabs(4, true);
    // As at launch: the active tab was revealed while the window was still tiny, then the
    // window grew.
    s.app.chrome.strip.scroll.offset = 0.0;
    s.screen.x = 200.0;
    s.frames(STRIP_SETTLE);
    s.screen.x = 420.0;
    s.frames(STRIP_SETTLE);
    let rects = s.rects();
    let track = s.track();
    let right = track.left() + 2.5 * rects[0].width();
    assert!(rects[s.app.tabs.active()].right() <= right + 0.5, "active tab cut off: {:?} past {right}", rects[s.app.tabs.active()]);
}

#[test]
fn long_press_then_drag_reorders() {
    let mut s = phone_tabs(3, true);
    let rects = s.rects();
    let first = s.app.tabs[0].uid;
    // Held ~0.5 s before moving: the tab is picked up rather than the strip swiped.
    s.drag(rects[0].center(), rects[2].center(), 10, 30);
    assert_eq!(s.app.tabs[2].uid, first);
}

/// Taps the × spot on the active tab and reports whether its close button was there.
fn tap_close_spot(s: &mut TestApp) -> bool {
    let uid = s.app.tabs[s.app.tabs.active()].uid;
    let at = s.app.chrome.strip.tab_rects[&uid].close.center();
    s.frame(vec![Event::PointerMoved(at)]);
    s.frame(vec![]);
    let registered = s.ctx.read_response(egui::Id::new(("tab-close", uid))).is_some();
    s.frame(vec![btn(at, true)]);
    s.frame(vec![btn(at, false)]);
    s.frames(STRIP_SETTLE);
    registered
}

#[test]
fn phone_tabs_have_no_close_button() {
    let mut s = phone_tabs(2, true);
    s.screen.x = 1000.0;
    s.frames(STRIP_SETTLE);
    assert!(!tap_close_spot(&mut s), "no × registered on phone tabs");
    assert_eq!(s.app.tabs.len(), 2, "a tap where the × would be doesn't close the tab");
}

#[test]
fn desktop_hover_close_still_closes() {
    let mut s = phone_tabs(2, false);
    // Wide enough for both desktop tabs.
    s.screen.x = 1000.0;
    s.frames(STRIP_SETTLE);
    assert!(tap_close_spot(&mut s), "the × shows on hover");
    assert_eq!(s.app.tabs.len(), 1, "clicking it closes the tab");
}
