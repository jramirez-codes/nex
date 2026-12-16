//! The "Viewing" mark and its rings, as they move with what's on screen.

use super::*;
use crate::agents::view::viewing;

#[test]
fn a_viewed_card_has_an_accent_ring_that_fades_over_its_border() {
    use crate::agents::model::Seen;
    let c = Theme::from_config(&crate::config::Config::default());
    let (primary, shared) = (viewing::ring(Seen::Primary), viewing::ring(Seen::Shared));
    assert!(primary.1 > shared.1 && primary.0.a() > shared.0.a(), "the focused pane's agent is ringed more strongly");
    let base = border_for(Status::NeedsYou, false, true, false, &c);
    // All the way in it is the ring, exactly (over "needs you" too: its pill still says
    // that); all the way out, exactly the border it had.
    assert_eq!(viewing::ring_over(base, 1.0, 1.0), primary);
    assert_eq!(viewing::ring_over(base, 1.0, 0.0), shared);
    assert_eq!(viewing::ring_over(base, 0.0, 1.0), base);
    // Halfway, a blend of the two.
    let (mid, w) = viewing::ring_over(base, 0.5, 1.0);
    assert!(mid != base.0 && mid != primary.0 && w > base.1 && w < primary.1);
    assert_ne!(border_for(Status::Idle, false, true, false, &c), shared);
}

#[test]
fn a_card_and_a_helper_row_fade_their_viewing_mark_in_and_out() {
    use crate::agents::motion::VIEW;
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    let list = Agents::new(vec![agent(1, None), agent(2, Some(1)), agent(9, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let none = Viewing::default();
    // Open the team and let everything settle, nothing on screen.
    for _ in 0..2 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    pane.expanded.insert(key(1), false);
    for _ in 0..14 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    let card = |pane: &AgentsPane, id, t| pane.view.motion.cards[&key(id)].seen.shown(t);
    let row = |pane: &AgentsPane, t| pane.view.motion.teams[&key(1)].rows[&key(2)].seen.shown(t);
    assert_eq!((card(&pane, 9, time), row(&pane, time)), (0.0, 0.0));

    // Card 9 is in the focused pane, helper 2 shares the tab: both ease in, partway after
    // one frame (shorter than VIEW), all the way once VIEW has passed.
    let on = Viewing { panes: vec![2, 9], primary: Some(9) };
    frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &on);
    let started = time;
    frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &on);
    let (c, r) = (card(&pane, 9, time), row(&pane, time));
    assert!(c > 0.0 && c < 1.0 && r > 0.0 && r < 1.0, "fading in: {c} {r}");
    assert!(pane.view.motion.cards[&key(9)].busy(time));
    while time < started + VIEW {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &on);
    }
    assert_eq!((card(&pane, 9, time), row(&pane, time)), (1.0, 1.0));
    assert_eq!(pane.view.motion.cards[&key(9)].seen.primary(time), 1.0);
    assert!(!pane.view.motion.cards[&key(9)].busy(time) && !pane.view.motion.teams[&key(1)].busy(time), "settled: nothing left to redraw");

    // Off screen again: they ease back out to exactly none.
    frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &none);
    let left = time;
    frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &none);
    assert!(card(&pane, 9, time) > 0.0 && card(&pane, 9, time) < 1.0);
    while time < left + VIEW {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &none);
    }
    assert_eq!((card(&pane, 9, time), row(&pane, time)), (0.0, 0.0));
    assert!(!pane.view.motion.cards[&key(9)].busy(time));
}

/// Viewing a pipeline's stage moves the card's ring and glow onto that stage's row
/// (opening the closed card to show it); viewing the pipeline itself puts them back on
/// the card and off every row.
#[test]
fn a_viewed_stage_takes_the_ring_and_glow_off_its_pipelines_card() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let stage = |pane| Agent { team: Team { role: Some(format!("s{pane}")), ..agent(pane, Some(1)).team }, ..agent(pane, Some(1)) };
    let list = Agents::new(vec![pipeline(1, Status::Working), stage(2), stage(3)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(!pane.expanded.contains_key(&key(1)), "closed to begin with");
    // No keyboard highlight, whose ring would stand in for the viewing one.
    pane.view.jumped = true;

    let card = |pane: &AgentsPane, time| {
        let c = &pane.view.motion.cards[&key(1)];
        (c.seen.shown(time), c.ring.shown(time))
    };
    let row = |pane: &AgentsPane, id, time| {
        pane.view.motion.teams[&key(1)].rows.get(&key(id)).map_or((0.0, 0.0), |r| (r.seen.shown(time), r.seen.primary(time)))
    };

    let child = Viewing { panes: vec![2], primary: Some(2) };
    for _ in 0..3 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &child);
    }
    assert!(pane.expanded.contains_key(&key(1)), "the card opens to show the stage");
    assert_eq!(card(&pane, time), (0.0, 0.0), "no ring or glow on the pipeline's card");
    assert_eq!(row(&pane, 2, time), (1.0, 1.0), "the stage's row has them, at full strength");
    assert_eq!(row(&pane, 3, time), (0.0, 0.0));
    assert_eq!(viewing::glow_strength(row(&pane, 2, time).0, row(&pane, 2, time).1), 1.0);

    let lead = Viewing { panes: vec![1], primary: Some(1) };
    for _ in 0..3 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &lead);
    }
    assert_eq!(card(&pane, time), (1.0, 1.0), "the pipeline in view rings its card");
    assert_eq!((row(&pane, 2, time).0, row(&pane, 3, time).0), (0.0, 0.0), "and no row");
}
