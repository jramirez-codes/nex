//! Whole frames: the selection's glass, where it sits, glides, opens and fades.

use super::*;

/// Every shape drawn once the pane has settled with `viewing` on screen (`focused` or not).
fn viewing_shapes(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, viewing: &Viewing, focused: bool) -> Vec<egui::Shape> {
    let theme = Theme::from_config(&crate::config::Config::default());
    let mut shapes = Vec::new();
    for _ in 0..12 {
        *time += 0.05;
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0))), time: Some(*time), ..Default::default() };
        shapes = ctx
            .run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let rect = ui.max_rect();
                    pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused, c: &theme, agents, notes: &[], viewing });
                });
            })
            .shapes;
    }
    fn walk(s: egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.into_iter().for_each(|s| walk(s, out)),
            s => out.push(s),
        }
    }
    let mut out = Vec::new();
    shapes.into_iter().for_each(|s| walk(s.shape, &mut out));
    out
}

/// Whether `c` is the accent, at any strength.
fn is_accent(c: Color32) -> bool {
    let a = c.a() as f32;
    if a < 4.0 {
        return false;
    }
    let accent = crate::ui::theme::ACCENT;
    let un = |v: u8| v as f32 * 255.0 / a;
    (un(c.r()) - accent.r() as f32).abs() < 14.0 && (un(c.g()) - accent.g() as f32).abs() < 14.0 && (un(c.b()) - accent.b() as f32).abs() < 14.0
}

/// The glass the pane drew last frame, by row: how strong.
fn glass_of(pane: &AgentsPane) -> HashMap<AgentKey, f32> {
    pane.view.drawn_glass.iter().map(|(k, _, s)| (*k, *s)).collect()
}

/// In any state (selected, on screen in the focused pane or another, pinned, a member on
/// screen, the pane focused or not), nothing on a card or a member's row is drawn in the
/// accent but its glass: no ring, border, fill or glow.
#[test]
fn no_card_or_row_has_an_accent_stroke_or_fill_but_its_glass() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), helper(4, "build", None, 4), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    pane.selected = Some(key(3));
    for (viewing, focused) in [
        (Viewing::default(), true),
        (Viewing { panes: vec![1, 2, 4], primary: Some(1), pinned: vec![2] }, true),
        (Viewing { panes: vec![1, 3, 4], primary: Some(4), pinned: vec![] }, false),
    ] {
        let shapes = viewing_shapes(&ctx, &mut pane, &list, &mut time, &viewing, focused);
        let glass: Vec<Rect> = pane.view.drawn_glass.iter().map(|(_, r, _)| *r).collect();
        for s in &shapes {
            match s {
                egui::Shape::Rect(r) => {
                    assert!(!(r.stroke.width > 0.0 && is_accent(r.stroke.color)), "an accent stroke: {r:?}");
                    if is_accent(r.fill) {
                        assert!(glass.iter().any(|g| close(*g, r.rect)), "an accent fill that isn't glass: {r:?} (glass {glass:?})");
                    }
                }
                egui::Shape::Circle(c) => assert!(!is_accent(c.fill) && !is_accent(c.stroke.color), "{c:?}"),
                egui::Shape::Path(p) => {
                    assert!(!is_accent(p.fill) && !matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if is_accent(c)), "{p:?}")
                }
                _ => {}
            }
        }
    }
}

/// The agent in the focused pane has full glass at rest, even with the selection elsewhere
/// and with nothing selected (jumped from the Agents tab); an agent on screen in another pane
/// has fainter glass; one not on screen, none.
#[test]
fn the_focused_panes_agent_has_glass_at_rest_and_another_panes_fainter_glass() {
    use crate::agents::view::paint::{GLASS_FAINT, GLASS_FULL};
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None), agent(5, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let on = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![] };
    pane.selected = Some(key(3));
    viewing_shapes(&ctx, &mut pane, &list, &mut time, &on, true);
    let g = glass_of(&pane);
    assert_eq!(g.get(&key(3)), Some(&GLASS_FULL), "the selection: {g:?}");
    assert_eq!(g.get(&key(1)), Some(&GLASS_FULL), "the focused pane's agent: {g:?}");
    assert!((g[&key(2)] - GLASS_FAINT).abs() < 0.01, "another pane's, fainter: {g:?}");
    assert!(!g.contains_key(&key(5)), "{g:?}");
    // Nothing selected (jumped from): the gliding glass is on the focused pane's agent.
    pane.view.jumped = true;
    viewing_shapes(&ctx, &mut pane, &list, &mut time, &on, true);
    let g = glass_of(&pane);
    assert_eq!(g.get(&key(1)), Some(&GLASS_FULL), "{g:?}");
    assert!(!g.contains_key(&key(3)), "the jumped-from card isn't left highlighted: {g:?}");
    assert_eq!(g.len(), 2, "{g:?}");
}

/// Only the selected card is glass: one piece, over its whole card, none on the others; and
/// none when the selection was jumped from (a card jumped to isn't left highlighted).
#[test]
fn only_the_selected_card_gets_glass() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    pane.selected = Some(key(2));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert_eq!(fills.len(), 1, "{fills:?}");
    assert!(close(fills[0], row_rect(&pane, 2)), "over card 2: {fills:?} vs {:?}", row_rect(&pane, 2));
    pane.view.jumped = true;
    assert!(selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0)).is_empty());
}

/// When the selection moves, the glass heads for the newly selected card and glides there,
/// not jumping: a frame after, it's on its way, between the two.
#[test]
fn the_glass_follows_the_selection() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(1));
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    let (first, last) = (row_rect(&pane, 1), row_rect(&pane, 3));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && close(fills[0], first), "{fills:?}");
    pane.selected = Some(key(3));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    let heading = pane.glass_heading().expect("glass");
    assert!((heading.top() - (last.top() + pane.scroll.pos)).abs() < 0.5, "heading for card 3: {heading:?} vs {last:?}");
    assert!(fills.len() == 1 && close(fills[0], first), "it sets off from card 1: {fills:?}");
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && fills[0].top() > first.top() && fills[0].top() < last.top(), "gliding: {fills:?}");
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && close(fills[0], last), "there: {fills:?}");
}

/// While a selected team opens or closes, its glass is its card as drawn, frame by frame:
/// they grow and shrink as one, not the glass easing after the card.
#[test]
fn the_glass_opens_and_closes_with_its_card() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "review", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(1));
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    for _ in 0..2 {
        pane.toggle_team(key(1));
        let mut heights = Vec::new();
        for _ in 0..12 {
            let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
            let glass = selection_fills(&shapes);
            assert_eq!(glass.len(), 1);
            let card = card_rects(&shapes).into_iter().find(|c| (c.top() - glass[0].top()).abs() < 0.5).expect("its card");
            assert!(close(glass[0], card), "glass {:?} vs card {card:?}", glass[0]);
            heights.push(card.height());
        }
        assert!(heights.windows(2).any(|w| w[0] != w[1]), "it moved: {heights:?}");
    }
}

/// Focus moving to another pane's agent glides the glass from the old card to the new one
/// in `GLASS_GLIDE`, through the rects between; neither card's own glass pops: the new
/// card's fades out as the glass arrives, the old card's fades in as it leaves.
#[test]
fn a_focus_change_glides_the_glass_to_the_new_card_and_hands_off_without_popping() {
    use crate::agents::view::paint::{GLASS_FAINT, GLASS_FULL};
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.view.jumped = true;
    let first = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![] };
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &first);
    }
    let card = |pane: &AgentsPane, n: u64| row_rect(pane, n);
    let (from, to) = (glasses_on(&pane, key(1)).last().unwrap().0, card(&pane, 2));
    assert_eq!(from, card(&pane, 1), "on the focused pane's agent");
    let second = Viewing { panes: vec![1, 2], primary: Some(2), pinned: vec![] };
    let (mut tops, mut own_1, mut own_2) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..20 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &second);
        let on_2 = glasses_on(&pane, key(2));
        if pane.view.glass.as_ref().is_some_and(|g| g.key == key(2)) {
            tops.push(on_2.last().expect("the gliding glass").0.top());
        }
        // A card's own glass: its entries but the gliding glass's (drawn last) while that's on it.
        let own = |pane: &AgentsPane, n: u64| {
            let mut on = glasses_on(pane, key(n));
            if pane.view.glass.as_ref().is_some_and(|g| g.key == key(n)) {
                on.pop();
            }
            on.first().map_or(0.0, |g| g.1)
        };
        own_2.push(own(&pane, 2));
        own_1.push(own(&pane, 1));
    }
    // Along the rects between, steadily, to the new card.
    let between = tops.iter().filter(|y| **y > from.top() + 1.0 && **y < to.top() - 1.0).count();
    assert!(between >= 3, "through the rects between: {tops:?}");
    assert!(tops.windows(2).all(|w| w[1] >= w[0] - 0.01), "steadily: {tops:?}");
    assert_eq!(*tops.last().unwrap(), to.top(), "and onto it");
    // In the glide's time (frames are 0.05 s apart), and no sooner.
    let frames = (crate::agents::motion::GLASS_GLIDE / 0.05).round() as usize;
    let landed = tops.iter().position(|y| *y == to.top()).unwrap();
    assert!((frames - 1..=frames + 1).contains(&landed), "landed after {landed} frames, not about {frames}: {tops:?}");
    // The hand-off: no own glass jumps.
    for (name, own) in [("the old card's", &own_1), ("the new card's", &own_2)] {
        assert!(own.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3), "{name} own glass pops: {own:?}");
    }
    assert!(own_1.last().unwrap() > &(GLASS_FAINT * 0.9), "the old card keeps its faint glass: {own_1:?}");
    assert!(own_2[0] > 0.05 && *own_2.last().unwrap() < 0.05, "the new card's own glass gives way: {own_2:?}");
    let _ = GLASS_FULL;
}

/// An agent coming on screen in another pane gets its faint glass gradually, from nothing.
#[test]
fn a_faint_glass_fades_in_from_nothing() {
    use crate::agents::view::paint::GLASS_FAINT;
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.view.jumped = true;
    let before = Viewing { panes: vec![1], primary: Some(1), pinned: vec![] };
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &before);
    }
    assert!(glasses_on(&pane, key(3)).is_empty());
    let after = Viewing { panes: vec![1, 3], primary: Some(1), pinned: vec![] };
    let mut strengths = vec![0.0];
    for _ in 0..12 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &after);
        strengths.push(glasses_on(&pane, key(3)).first().map_or(0.0, |g| g.1));
    }
    assert!(strengths.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < GLASS_FAINT * 0.6), "fades in: {strengths:?}");
    assert!(strengths.iter().any(|s| *s > 0.01 && *s < GLASS_FAINT * 0.9), "through the strengths between: {strengths:?}");
    assert!((strengths.last().unwrap() - GLASS_FAINT).abs() < 0.01, "to faint: {strengths:?}");
}

/// Scrolling the list carries the glass with its card in the same frame: it never lags.
#[test]
fn the_glass_stays_on_its_card_while_the_list_scrolls() {
    let ctx = context(true);
    let list = Agents::new((1..30).map(|n| agent(n, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(3));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -40.0), modifiers: egui::Modifiers::NONE };
    let (mut moved, mut seen) = (false, 0);
    for i in 0..20 {
        let start = pane.scroll.pos;
        let events = if i < 6 { vec![egui::Event::PointerMoved(Pos2::new(300.0, 300.0)), wheel.clone()] } else { vec![] };
        frame(&ctx, &mut pane, &list, &mut time, events);
        moved |= pane.scroll.pos != start;
        let glass = glasses_on(&pane, key(3)).last().map(|g| g.0);
        if let Some(g) = glass {
            seen += 1;
            let card = row_rect(&pane, 3);
            assert!(
                (g.top() - card.top()).abs() < 0.5 && (g.bottom() - card.bottom()).abs() < 0.5,
                "frame {i}: the glass {g:?} lags its card {card:?}"
            );
        }
    }
    assert!(moved, "the list scrolled");
    assert_eq!(seen, 20, "the glass was drawn every frame");
}
