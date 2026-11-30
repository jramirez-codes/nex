//! `explorer-view` picks the layout of every new file explorer, with the sidebar tab bar too;
//! on a phone (the sidebar tab bar) new explorers are touch-sized from the start.

use egui::Vec2;

use crate::app::tests::TestApp;
use crate::config::View;
use crate::config::{Config, TabBar};
use crate::pane::{Axis, PaneKind};

/// One frame in a window `width` wide and 800 tall.
fn run(s: &mut TestApp, width: f32) {
    s.screen = Vec2::new(width, 800.0);
    s.frame(Vec::new());
}

/// Open the Files tab and split another explorer off it; the layouts of both.
fn explorer_views(tab_bar: TabBar, view: View) -> Vec<View> {
    let cfg = Config { tab_bar, explorer_view: view, ..Default::default() };
    let mut s = TestApp::new(cfg, Vec2::new(400.0, 800.0));
    run(&mut s, 400.0);
    s.app.toggle_explorer(&s.ctx);
    let first = s.app.panes.ids(PaneKind::Explorer).next().unwrap();
    s.app.split_explorer(&s.ctx, first, Axis::Vertical);
    run(&mut s, 400.0);
    assert_eq!(s.app.panes.ids(PaneKind::Explorer).count(), 2);
    s.app.panes.explorers().map(|b| b.view).collect()
}

#[test]
fn the_sidebar_keeps_the_configured_explorer_view() {
    for tab_bar in [TabBar::Top, TabBar::Sidebar] {
        for view in [View::List, View::Grid] {
            assert_eq!(explorer_views(tab_bar, view), vec![view, view], "tab-bar = {tab_bar:?}, explorer-view = {view:?}");
        }
    }
}

/// Explorers made on a phone are touch-sized from their first frame, not after the first tap.
#[test]
fn phone_explorers_start_touch_sized() {
    for (tab_bar, touch) in [(TabBar::Top, false), (TabBar::Sidebar, true)] {
        let mut s = TestApp::new(Config { tab_bar, ..Default::default() }, Vec2::new(400.0, 800.0));
        run(&mut s, 400.0);
        s.app.toggle_explorer(&s.ctx);
        let first = s.app.panes.ids(PaneKind::Explorer).next().unwrap();
        s.app.split_explorer(&s.ctx, first, Axis::Vertical);
        assert_eq!(s.app.panes.explorers().map(|b| b.touch).collect::<Vec<_>>(), vec![touch, touch], "tab-bar = {tab_bar:?}");
    }
}
