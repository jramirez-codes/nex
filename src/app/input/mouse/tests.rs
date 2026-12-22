//! Tests of hit-testing terminals and of the frames held-back search results ask for.

use super::*;
use crate::render;
use egui::Vec2;

/// Held-back search results ask for a frame only while the searched pane is drawn: a
/// hidden or closed pane would never rescan, so it would ask forever.
#[test]
fn held_back_search_results_repaint_only_while_their_pane_is_drawn() {
    // A program that stays quiet, so its output asks for no frames of its own.
    let cfg = crate::config::Config { command: Some("sleep 1000".into()), ..Default::default() };
    let mut h = crate::app::tests::TestApp::new(cfg, crate::app::tests::DESKTOP);
    h.frames(5);
    let (id, _) = *h.app.frame.term_rects.first().expect("no terminal shown");
    let mut search = crate::terminal::search::Search::new(id);
    search.query = "x".into();
    {
        let t = h.app.panes.terminal(id).unwrap();
        let term = t.term.lock();
        search.refresh(&term, 1);
        search.refresh(&term, 2);
    }
    assert!(search.rescan_due().is_some(), "output right after a scan is held back");
    h.app.input.search = Some(search);

    // The delay of the next frame asked for by a pass that only schedules the rescan.
    let rescan_asked = |h: &mut crate::app::tests::TestApp| {
        let app = &mut h.app;
        let out = h.ctx.run(Default::default(), |ctx| app.schedule_search_rescan(ctx));
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay <= std::time::Duration::from_millis(150)
    };
    assert!(rescan_asked(&mut h), "drawn: a frame when the rescan is due");
    h.app.frame.term_rects.clear();
    assert!(!rescan_asked(&mut h), "not drawn: no frames asked for");
}

/// The cell under a position doesn't depend on the scroll offset; the point's line does.
#[test]
fn point_in_cell_ignores_the_offset() {
    let mut h = crate::app::tests::TestApp::new(crate::config::Config::default(), crate::app::tests::DESKTOP);
    h.frames(5);
    let (id, rect) = *h.app.frame.term_rects.first().expect("no terminal shown");
    let m = h.app.pane_metrics(id);
    let size = h.app.panes.terminal(id).unwrap().size();
    let positions = [
        rect.min,
        rect.min + Vec2::new(m.width * 3.4, m.height * 2.6),
        rect.center(),
        rect.max - Vec2::splat(0.5),
        rect.min - Vec2::new(50.0, 40.0),
        rect.max + Vec2::new(300.0, 300.0),
        Pos2::new(rect.left() - 10.0, rect.center().y),
    ];
    for pos in positions {
        let (p0, _, col0, line0) = render::point_in(pos, rect, m, size, 0);
        let (p7, _, col7, line7) = render::point_in(pos, rect, m, size, 7);
        assert_eq!((col0, line0), (col7, line7), "at {pos:?}");
        assert_eq!(p0.line.0 - p7.line.0, 7, "at {pos:?}");
        assert_eq!(p0.column, p7.column, "at {pos:?}");
    }
}

/// Output arriving while the view is scrolled back moves the live offset (the view stays
/// still) before the next draw: hit-testing must use the live offset, not the drawn one.
#[test]
fn point_at_follows_output_that_arrives_while_scrolled_back() {
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    let mut h = crate::app::tests::TestApp::new(crate::config::Config::default(), crate::app::tests::DESKTOP);
    h.frames(5);
    let (id, rect) = *h.app.frame.term_rects.first().expect("no terminal shown");
    let lines = |from: usize, to: usize| (from..to).map(|n| format!("line {n}\r\n")).collect::<String>();
    {
        let t = h.app.panes.terminal(id).unwrap();
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut *t.term.lock(), lines(0, 400).as_bytes());
    }
    h.app.panes.terminal_mut(id).unwrap().scroll(5);
    h.frames(3);
    let m = h.app.pane_metrics(id);
    let t = h.app.panes.terminal(id).unwrap();
    let drawn = t.drawn_display_offset().expect("no frame drawn");
    assert!(drawn > 0, "not scrolled back");
    // Output as the PTY thread delivers it, with no frame drawn after.
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(&mut *t.term.lock(), lines(400, 410).as_bytes());
    let live = t.term.lock().grid().display_offset();
    assert_ne!(live, drawn, "the output didn't move the offset");
    assert_eq!(t.drawn_display_offset(), Some(drawn));
    let pos = rect.min + Vec2::new(m.width * 2.5, m.height * 3.5);
    let (point, ..) = render::point_at(pos, rect, m, t);
    assert_eq!(point.line.0, 3 - live as i32);
}
