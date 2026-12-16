//! Whole frames (`view/mod.rs`): what the keys move through, layout caching, clicks opening
//! tabs, notices, gliding and fading rows, and scrolling.

use super::*;

#[test]
fn a_host_notice_fades_out_once_the_host_is_back() {
    use crate::ui::notice::{FADE, Notice, Tone};
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    let list = Agents::new(vec![agent(1, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let none = Viewing::default();
    let down = [Notice { key: "devbox".into(), title: "Not connected".into(), detail: "devbox \u{00b7} trying again".into(), tone: Tone::Warning }];
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    assert_eq!(pane.view.notices.update(time, &down, true), [(&down[0], 1.0)]);

    // The host is back: the card stays while it fades, then goes.
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    let fading = pane.view.notices.update(time, &[], true);
    assert!(fading.len() == 1 && fading[0].1 > 0.0 && fading[0].1 < 1.0, "{fading:?}");
    let gone = time + FADE;
    while time < gone {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    }
    assert!(pane.view.notices.update(time, &[], true).is_empty());
}

#[test]
fn the_chevron_drawn_on_a_pipelines_card_opens_and_closes_it() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let mut lead = agent(1, None);
    lead.kind = AgentKind::Pipeline;
    let agents = Agents::new(vec![lead, agent(2, Some(1)), agent(3, Some(1))]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }

    // Where the card and its chevron are drawn: under its section header, the chevron
    // left of the status pill.
    let body = Rect::from_min_max(Pos2::new(0.0, 6.0), Pos2::new(800.0, 600.0));
    let teams = groups(&agents);
    let card = layout(&teams, body.width() - 2.0 * SIDE, &HashMap::new()).cards[0].1.translate(body.min.to_vec2());
    let head = Rect::from_min_size(card.min, Vec2::new(card.width(), CARD_H));
    let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), body);
    let label_w = painter.layout_no_wrap(Status::Idle.label().to_string(), ui::paint::bold(11.0), Color32::WHITE).size().x;
    let pill = pill_rect(head, label_w);
    let arrow = chevron_center(pill);
    assert!(chevron_hit(pill).contains(arrow) && !chevron_hit(pill).intersects(pill), "the box is around the arrow, short of the pill");

    click(&ctx, &mut pane, &agents, &mut time, arrow);
    assert_eq!(pane.expanded.get(&key(1)), Some(&false), "the arrow opens the list");
    assert!(pane.requests.is_empty(), "rather than jumping to the pipeline");
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    // Open, it spans the row, so its arrow moved with the pill. Its edge closes it too,
    // a few points off the arrow.
    let wide = layout(&teams, body.width() - 2.0 * SIDE, &pane.expanded).cards[0].1.translate(body.min.to_vec2());
    let arrow = chevron_center(pill_rect(Rect::from_min_size(wide.min, Vec2::new(wide.width(), CARD_H)), label_w));
    click(&ctx, &mut pane, &agents, &mut time, arrow + Vec2::new(-10.0, 8.0));
    assert!(pane.expanded.is_empty(), "and closes it again");
    assert!(pane.requests.is_empty());

    // The capsules under a closed card open it; the rest of the header jumps.
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    click(&ctx, &mut pane, &agents, &mut time, Pos2::new(card.center().x, head.bottom() + STRIP_H / 2.0));
    assert_eq!(pane.expanded.get(&key(1)), Some(&false));
    // Open, its rows are where they're drawn: the second stage's.
    let open = layout(&teams, body.width() - 2.0 * SIDE, &pane.expanded).cards[0].1.translate(body.min.to_vec2());
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    click(&ctx, &mut pane, &agents, &mut time, row_rect(open, 1).center());
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(key(3))]);
    assert_eq!((pane.selected, pane.highlighted()), (Some(key(3)), None), "a jump leaves no highlight drawn");
    pane.requests.clear();
    click(&ctx, &mut pane, &agents, &mut time, head.left_center() + Vec2::new(30.0, 0.0));
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(key(1))]);
}

#[test]
fn clicking_a_sub_agent_opens_its_tab_from_its_capsule_and_its_row() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    // An agent running two sub-agents.
    let agents = Agents::new(vec![agent(1, None), sub(2, Some("Explore"), 10), sub(3, Some("Plan"), 20)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let body = Rect::from_min_max(Pos2::new(0.0, 6.0), Pos2::new(800.0, 600.0));
    let teams = groups(&agents);
    let card = layout(&teams, body.width() - 2.0 * SIDE, &HashMap::new()).cards[0].1.translate(body.min.to_vec2());
    let strip_y = card.top() + CARD_H + STRIP_H / 2.0;

    // The first capsule, at the start of the strip, is a sub-agent's: it asks for its tab
    // (the app opens or focuses it), and the card stays closed.
    let first = teams[0].strip()[0].agent().unwrap().pane;
    click(&ctx, &mut pane, &agents, &mut time, Pos2::new(card.left() + 14.0 + 12.0, strip_y));
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(first)]);
    assert!(pane.expanded.is_empty(), "rather than opening the card");
    pane.requests.clear();

    // The strip past the capsules still opens it.
    click(&ctx, &mut pane, &agents, &mut time, Pos2::new(card.right() - 20.0, strip_y));
    assert_eq!(pane.expanded.get(&key(1)), Some(&false));
    assert!(pane.requests.is_empty());

    // Open, a sub-agent's row asks for it too.
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    let open = layout(&teams, body.width() - 2.0 * SIDE, &pane.expanded).cards[0].1.translate(body.min.to_vec2());
    let second = shown_members(&teams[0], false)[1].agent.pane;
    click(&ctx, &mut pane, &agents, &mut time, row_rect(open, 1).center());
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(second)]);

    // So does one under a pipeline's stage, in the pipeline's card.
    let mut pipe = agent(1, None);
    pipe.kind = AgentKind::Pipeline;
    let mut stage = helper(2, "build", Some("build"), 5);
    stage.team.parent = Some(key(1));
    let mut under = sub(3, Some("Explore"), 10);
    under.team.parent = Some(key(2));
    let agents = Agents::new(vec![pipe, stage, under]);
    let mut pane = AgentsPane::new();
    pane.expanded.insert(key(1), false);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let teams = groups(&agents);
    let open = layout(&teams, body.width() - 2.0 * SIDE, &pane.expanded).cards[0].1.translate(body.min.to_vec2());
    assert_eq!(shown_members(&teams[0], false)[1].agent.pane, key(3));
    click(&ctx, &mut pane, &agents, &mut time, row_rect(open, 1).center());
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(key(3))]);
}

#[test]
fn a_helper_changing_state_glides_its_row_to_its_new_slot() {
    use crate::agents::motion::MOVE;
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    let mut agents = vec![agent(1, None), agent(2, Some(1)), agent(3, Some(1))];
    // A poll that finds an agent changed makes a new list (a new generation).
    let mut list = Agents::new(agents.clone());
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let frames = |pane: &mut AgentsPane, agents: &Agents, time: &mut f64, n: usize| {
        for _ in 0..n {
            frame(&ctx, pane, agents, time, vec![]);
        }
    };
    // Open the team and let its card grow: the rows are simply there, in start order.
    frames(&mut pane, &list, &mut time, 2);
    pane.expanded.insert(key(1), false);
    frames(&mut pane, &list, &mut time, 14);
    let ys = |pane: &AgentsPane, time: f64| {
        let rows = &pane.view.motion.teams[&key(1)].rows;
        (rows[&key(2)].y.get(time), rows[&key(3)].y.get(time))
    };
    assert_eq!(ys(&pane, time), (0.0, ROW_H));
    assert!(!pane.view.motion.teams[&key(1)].busy(time));
    let order = |pane: &AgentsPane| pane.targets.iter().map(|(id, _)| num(*id)).collect::<Vec<_>>();
    assert_eq!(order(&pane), [1, 2, 3]);

    // Helper 3 finishes: it belongs above 2. The keys go by the new order at once...
    agents[2].status = Status::Done;
    list = Agents::new(agents.clone());
    frames(&mut pane, &list, &mut time, 1);
    let started = time;
    assert_eq!(order(&pane), [1, 3, 2]);
    assert_eq!(ys(&pane, time), (0.0, ROW_H), "...while the rows set off from where they were");
    // ...halfway, the rows are between slots and the pane keeps repainting...
    frames(&mut pane, &list, &mut time, 4);
    assert!(time < started + MOVE);
    let (two, three) = ys(&pane, time);
    assert!(0.0 < two && two < ROW_H && 0.0 < three && three < ROW_H, "{two} {three}");
    let team = &pane.view.motion.teams[&key(1)];
    assert!(team.busy(time) && team.rows[&key(3)].status_change && !team.rows[&key(2)].status_change);
    // ...and after MOVE they have settled where the keys already had them.
    frames(&mut pane, &list, &mut time, 6);
    assert!(time > started + MOVE);
    assert_eq!(ys(&pane, time), (ROW_H, 0.0));
    assert!(!pane.view.motion.teams[&key(1)].busy(time));
    assert_eq!(order(&pane), [1, 3, 2]);
    assert!(pane.targets[1].1.top() < pane.targets[2].1.top());

    // With animations off the next change jumps.
    crate::ui::glide::set_animations(&ctx, false);
    agents[1].status = Status::NeedsYou;
    list = Agents::new(agents.clone());
    frames(&mut pane, &list, &mut time, 1);
    assert_eq!(ys(&pane, time), (0.0, ROW_H));
    assert!(!pane.view.motion.teams[&key(1)].busy(time));
}

/// What a frame leaves for the keys: the cards in reading order (by section, a team's card
/// before the single ones), an open team's rows after its card, and the highlight on the
/// first card until a key moves it. A highlighted helper whose row is no longer drawn hands
/// the highlight to its team's card; one that's gone, to the first card.
#[test]
fn a_frame_leaves_the_cards_and_an_open_teams_rows_for_the_keys_in_reading_order() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let mut working = agent(5, None);
    working.status = Status::Working;
    let list = |helpers: &[u64]| {
        let mut agents = vec![agent(1, None), agent(4, None), working.clone()];
        agents.extend(helpers.iter().map(|&p| agent(p, Some(1))));
        Agents::new(agents)
    };
    let agents = list(&[2, 3]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    let targets = |pane: &AgentsPane| pane.targets.iter().map(|(p, _)| num(*p)).collect::<Vec<_>>();
    assert_eq!(targets(&pane), [5, 1, 4], "working first; idle: the team, then the single card");
    assert_eq!(pane.selected, Some(key(5)), "the first card is highlighted");
    assert_eq!(pane.team_of, HashMap::from([(key(1), key(1)), (key(2), key(1)), (key(3), key(1))]));

    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE), "space opens the team");
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(targets(&pane), [5, 1, 2, 3, 4], "its rows follow its card");
    pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE);
    pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE);
    assert_eq!(pane.selected, Some(key(3)));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(pane.selected, Some(key(3)), "a frame that changes nothing keeps the highlight");

    // The team is closed with 3 highlighted: the highlight goes up to its card.
    pane.expanded.clear();
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!((targets(&pane), pane.selected), (vec![5, 1, 4], Some(key(1))));

    // Open again, helper 3 highlighted, and then gone: the first card is highlighted.
    pane.expanded.insert(key(1), false);
    pane.selected = Some(key(3));
    let fewer = list(&[2]);
    frame(&ctx, &mut pane, &fewer, &mut time, vec![]);
    assert_eq!(targets(&pane), [5, 1, 2, 4]);
    assert_eq!(pane.selected, Some(key(5)));

    // The team breaks up: it closes, and opens closed should it come back.
    frame(&ctx, &mut pane, &list(&[]), &mut time, vec![]);
    assert!(pane.expanded.is_empty() && pane.team_of.is_empty());
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(targets(&pane), [5, 1, 4]);
}

/// The cards are made once per list and the layout once per list, width and set of open
/// teams: frames that change none of them reuse both, and each change makes them again.
#[test]
fn the_layout_is_kept_until_the_list_the_width_or_an_open_team_changes() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let agents = Agents::new(vec![agent(1, None), agent(2, Some(1)), agent(3, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let laid = |pane: &AgentsPane| Arc::clone(pane.view.laid.as_ref().expect("painted"));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    let first = laid(&pane);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&first, &laid(&pane)), "nothing changed: the same layout");

    // A team opens: laid out again, the team spanning the row.
    pane.expanded.insert(key(1), false);
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    let open = laid(&pane);
    assert!(!Arc::ptr_eq(&first, &open));
    assert!(Arc::ptr_eq(&open.cards, &first.cards), "the cards themselves are kept");
    assert_eq!(open.layout.cards.iter().find(|(c, _)| c.key() == key(1)).unwrap().1.width(), 800.0 - 2.0 * SIDE);
    assert_eq!(pane.targets.iter().map(|(p, _)| num(*p)).collect::<Vec<_>>(), [1, 2, 3]);

    // A narrower pane: laid out again.
    let theme = Theme::from_config(&crate::config::Config::default());
    time += 0.05;
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 600.0))), time: Some(time), ..Default::default() };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            let viewing = Viewing::default();
            pane.paint(
                ui,
                ui.painter(),
                rect,
                PaintArgs { pane: 1, focused: true, c: &theme, agents: &agents, notes: &[], shown_tab: None, viewing: &viewing },
            );
        });
    });
    let narrow = laid(&pane);
    assert!(!Arc::ptr_eq(&open, &narrow) && narrow.width == 400.0 - 2.0 * SIDE);

    // A new list (even of the same agents): new cards, laid out again.
    let again = Agents::new(vec![agent(1, None), agent(2, Some(1)), agent(3, None)]);
    frame(&ctx, &mut pane, &again, &mut time, vec![]);
    let relisted = laid(&pane);
    assert!(!Arc::ptr_eq(&relisted.cards, &narrow.cards));
    assert!(Arc::ptr_eq(&pane.view.cards[&key(1)], &relisted.cards[0]), "the card drawn is the new one");
}

/// A sub-agent that's gone fades out where it was drawn, one step in off its agent, not a
/// step left of it: its row keeps the level it was last listed at.
#[test]
fn a_row_fading_out_keeps_its_level() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    let sub = |pane| Agent { team: Team { sub: true, ..agent(pane, Some(1)).team }, ..agent(pane, Some(1)) };
    let mut list = Agents::new(vec![agent(1, None), agent(2, Some(1)), sub(3)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    pane.expanded.insert(key(1), false);
    for _ in 0..14 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    let level = |pane: &AgentsPane, p: u64| pane.view.motion.teams[&key(1)].rows[&key(p)].level;
    assert_eq!((level(&pane, 2), level(&pane, 3)), (0, 1), "a plain helper flush, the sub-agent a step in");

    // The sub-agent is gone: its row fades at the level it had.
    list = Agents::new(vec![agent(1, None), agent(2, Some(1))]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let row = &pane.view.motion.teams[&key(1)].rows[&key(3)];
    assert!(row.leaving);
    assert_eq!(row.level, 1);
}

/// Enough agents that their cards overflow [`frame`]'s window, and a pane that has drawn
/// them once.
fn overflowing(ctx: &egui::Context, time: &mut f64) -> (Agents, AgentsPane) {
    let agents = Agents::new((1..40).map(|p| agent(p, None)).collect());
    let mut pane = AgentsPane::new();
    frame(ctx, &mut pane, &agents, time, vec![]);
    (agents, pane)
}

#[test]
fn the_wheel_scrolls_the_cards_and_shows_the_scrollbar() {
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
fn a_key_moving_the_highlight_off_screen_scrolls_it_into_view() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (agents, mut pane) = overflowing(&ctx, &mut time);
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    for _ in 0..5 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let selected = pane.highlighted().unwrap();
    let r = pane.targets.iter().find(|(t, _)| *t == selected).unwrap().1.translate(Vec2::new(0.0, -pane.scroll.pos));
    assert!(pane.scroll.pos > 0.0);
    assert!(r.top() >= 0.0 && r.bottom() <= 600.0, "{r:?}");
}

#[test]
fn keys_with_ctrl_or_alt_are_not_navigation() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (_, mut pane) = overflowing(&ctx, &mut time);
    let at = pane.selected;
    assert!(!pane.key(egui::Key::J, egui::Modifiers::CTRL));
    assert!(!pane.key(egui::Key::ArrowDown, egui::Modifiers::ALT));
    assert_eq!(pane.selected, at);
    assert!(pane.key(egui::Key::J, egui::Modifiers::SHIFT));
    let by_j = pane.selected;
    assert_ne!(by_j, at);
    pane.selected = at;
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, by_j, "Shift+J moves like ArrowDown");
}
