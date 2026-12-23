//! Whole frames: the wheel, the scrollbar and a card's border at the list's edge.

use super::*;

#[test]
fn the_wheel_scrolls_the_rows_and_shows_the_scrollbar() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (agents, mut pane) = overflowing(&ctx, &mut time);
    let wheel = |modifiers| {
        vec![
            egui::Event::PointerMoved(Pos2::new(400.0, 300.0)),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -200.0), modifiers },
        ]
    };
    let before = time;
    frame(&ctx, &mut pane, &agents, &mut time, wheel(Default::default()));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert!(pane.scroll.pos > 0.0);
    assert_eq!(pane.scroll.pos, pane.scroll.target);
    assert!(pane.scroll.active_at > before, "the scrollbar shows");

    let at = pane.scroll.pos;
    frame(&ctx, &mut pane, &agents, &mut time, wheel(egui::Modifiers::COMMAND));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.scroll.pos, at, "Ctrl / Cmd+wheel zooms, it doesn't scroll");
}

#[test]
fn scrolling_keeps_a_selection_moved_to_by_key_in_view() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (agents, mut pane) = overflowing(&ctx, &mut time);
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let selected = pane.highlighted().unwrap();
    assert!(pane.scroll.pos > 0.0);
    let r = row_rect(&pane, num(selected));
    assert!(r.top() >= 0.0 && r.bottom() <= 600.0, "{r:?}");
    // And back to the first: its section header comes along.
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.scroll.pos, 0.0);
}

/// A card's border, hovered or not, is drawn whole: inside its rect, which is inside the
/// list's clip, so the first card's rounded corners aren't cut by the pane's top.
#[test]
fn a_cards_border_is_never_cut_by_the_lists_edge() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let first = laid(&pane).layout.cards[0].1;
    // Hover the first card.
    let at = first.left_top() + Vec2::new(60.0, 10.0);
    let input = |time: f64| egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0))),
        time: Some(time),
        events: vec![egui::Event::PointerMoved(at)],
        ..Default::default()
    };
    let theme = Theme::from_config(&crate::config::Config::default());
    let viewing = Viewing::default();
    let mut shapes = Vec::new();
    for _ in 0..3 {
        time += 0.2;
        shapes = ctx
            .run(input(time), |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let rect = ui.max_rect();
                    pane.paint(
                        ui,
                        ui.painter(),
                        rect,
                        PaintArgs {
                            pane: 1,
                            focused: true,
                            c: &theme,
                            agents: &list,
                            traffic: &Traffic::default(),
                            notes: &[],
                            viewing: &viewing,
                            project_notes: &crate::project_notes::Library::new(),
                            open_note: None,
                        },
                    );
                });
            })
            .shapes;
    }
    let borders: Vec<_> = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius.nw == crate::agents::view::paint::CARD_RADIUS => Some((r, s.clip_rect)),
            _ => None,
        })
        .collect();
    assert_eq!(borders.len(), 2, "a border per card");
    for (r, clip) in borders {
        assert_eq!(r.stroke_kind, egui::StrokeKind::Inside);
        assert!(clip.contains_rect(r.rect), "{:?} cut by {clip:?}", r.rect);
    }
}
