//! Keys and clicks.

use super::*;

#[test]
fn the_keys_go_through_pipelines_then_needs_you_working_done_and_idle() {
    let ctx = context(false);
    let agents = Agents::new(vec![
        with_status(agent(14, None), Status::Done),
        agent(13, None),
        with_status(agent(12, None), Status::Working),
        with_status(agent(11, None), Status::NeedsYou),
        pipeline(20, Status::Working),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    let mut seen = vec![num(pane.selected.unwrap())];
    for _ in 0..4 {
        assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
        seen.push(num(pane.selected.unwrap()));
    }
    assert_eq!(seen, [20, 11, 12, 14, 13], "Idle last");
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13, "nothing after the last");
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20);
    assert!(pane.key(egui::Key::ArrowUp, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20, "nothing before the first");
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13);
}

#[test]
fn the_arrow_keys_follow_the_order_by_type_and_name() {
    let ctx = context(false);
    let named = |pane, kind, name: &str| Agent { kind, name: name.into(), tab: Some(pane as usize), ..agent(pane, None) };
    let agents = Agents::new(vec![
        named(1, AgentKind::CODEX, "ant"),
        named(2, AgentKind::CLAUDE, "build-10"),
        named(3, AgentKind::CLAUDE, "build-2"),
        named(4, AgentKind::CLAUDE, "($) Alpha"),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    let mut seen = vec![num(pane.selected.unwrap())];
    for _ in 0..3 {
        assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
        seen.push(num(pane.selected.unwrap()));
    }
    assert_eq!(seen, [4, 3, 2, 1]);
}

#[test]
fn enter_on_a_row_asks_to_focus_it() {
    let ctx = context(true);
    let agents = Agents::new((1..=3).map(|k| agent(k, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(2));
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(2))]);
}

#[test]
fn clicking_a_row_jumps_and_clicking_its_chevron_toggles_without_jumping() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    let at = on_row(&pane, 9);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
    assert_eq!(pane.highlighted(), None, "a jump shows no keyboard highlight");
    pane.requests.clear();

    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.requests.is_empty(), "the chevron isn't the row");
    assert!(pane.expanded.contains(&key(1)));
    assert_eq!((pane.selected, pane.highlighted()), (Some(key(1)), None), "the keyboard follows, silently");
    assert_eq!(stops(&pane), [1, 2, 9]);
    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.expanded.is_empty() && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 9]);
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
