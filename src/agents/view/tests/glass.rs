//! The selection's glass gliding to every kind of row: each status, asleep agents, pipelines
//! and their stages, nested helpers; by key and by a jump to the agent.

use super::*;

use super::frame::{close, context, glasses_on, row_rect, selection_fills, with_status};
use crate::agents::motion::GLASS_GLIDE;
use crate::agents::view::paint::GLASS_FULL;

/// [`frame_with`]'s one frame with no events and no notes, returning the shapes drawn.
fn frame_shapes(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, viewing: &Viewing) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        time: Some(*time),
        events: vec![],
        ..Default::default()
    };
    ctx.run(input, |ctx| {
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
                    agents,
                    traffic: &Traffic::default(),
                    notes: &[],
                    viewing,
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    })
    .shapes
}

/// Runs `n` frames with `viewing`; each frame, the gliding glass's (rect, strength) when it's
/// on `target`, else `None`.
fn glide(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    viewing: &Viewing,
    target: u64,
    n: usize,
) -> Vec<Option<(Rect, f32)>> {
    (0..n)
        .map(|_| {
            frame_viewing(ctx, pane, agents, time, vec![], viewing);
            if pane.view.glass.as_ref().map(|g| g.key) == Some(key(target)) { glasses_on(pane, key(target)).last().copied() } else { None }
        })
        .collect()
}

fn asleep(mut a: Agent) -> Agent {
    a.source = Source::Remote {
        host: "devbox".into(),
        target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
        session: "s".into(),
        pane: None,
        asleep: true,
    };
    a
}

/// What a glide to `to` from `from` should look like; the problems with it, if any.
fn glide_problems(got: &[Option<(Rect, f32)>], from: Rect, to: Rect) -> Vec<String> {
    let mut bad = Vec::new();
    let rects: Vec<_> = got.iter().flatten().map(|(r, s)| (r.top(), *s)).collect();
    let (lo, hi) = (from.top().min(to.top()), from.top().max(to.top()));
    let between = rects.iter().filter(|(y, _)| *y > lo + 1.0 && *y < hi - 1.0).count();
    if between < 2 {
        bad.push(format!("not through the rects between ({between} frames)"));
    }
    let dir = (to.top() - from.top()).signum();
    if !rects.windows(2).all(|w| (w[1].0 - w[0].0) * dir >= -0.01) {
        bad.push("goes backwards".into());
    }
    match got.iter().flatten().last() {
        Some((r, s)) => {
            if !close(*r, to) {
                bad.push(format!("lands on {r:?}, not {to:?}"));
            }
            if (s - GLASS_FULL).abs() > 0.01 {
                bad.push(format!("ends at strength {s}, not {GLASS_FULL}"));
            }
        }
        None => bad.push("no glass on the target".into()),
    }
    bad
}

/// The frames the glide took to land (the first on the target's rect).
fn landed(got: &[Option<(Rect, f32)>], to: Rect) -> Option<usize> {
    got.iter().position(|g| g.is_some_and(|(r, _)| close(r, to)))
}

#[test]
fn the_glass_glides_from_a_working_card_to_an_asleep_one_and_back_undimmed() {
    let ctx = context(true);
    let list = Agents::new(vec![with_status(agent(1, None), Status::Working), asleep(agent(2, None))]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.view.jumped = true;
    let first = Viewing { panes: vec![1], primary: Some(1), pinned: vec![] };
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &first);
    }
    assert_eq!(glasses_on(&pane, key(1)).last().expect("glass on card 1").0, row_rect(&pane, 1));
    let frames = (GLASS_GLIDE / 0.05).round() as usize;
    let mut problems = Vec::new();
    for (name, from, to, viewing) in [
        ("to the asleep card", 1, 2, Viewing { panes: vec![1, 99], primary: Some(99), pinned: vec![] }),
        ("back", 2, 1, Viewing { panes: vec![1, 99], primary: Some(1), pinned: vec![] }),
    ] {
        let (a, b) = (row_rect(&pane, from), row_rect(&pane, to));
        pane.jump(key(to));
        let got = glide(&ctx, &mut pane, &list, &mut time, &viewing, to, 20);
        let tops: Vec<_> = got.iter().map(|g| g.map(|(r, s)| (r.top(), s))).collect();
        let mut bad = glide_problems(&got, a, b);
        match landed(&got, b) {
            Some(n) if (frames - 1..=frames + 1).contains(&n) => {}
            other => bad.push(format!("landed after {other:?} frames, not about {frames}")),
        }
        let fills = selection_fills(&frame_shapes(&ctx, &mut pane, &list, &mut time, &viewing));
        if !(fills.len() == 1 && close(fills[0], b)) {
            bad.push(format!("fills {fills:?}, not one on {b:?}"));
        }
        problems.extend(bad.into_iter().map(|p| format!("{name}: {p}; tops/strengths {tops:?}")));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

struct Case {
    name: &'static str,
    list: Vec<Agent>,
    open: Vec<u64>,
    target: u64,
    member: bool,
}

fn stage(status: Status) -> Agent {
    let mut s = with_status(helper(2, "build", Some("build"), 5), status);
    s.team.parent = Some(key(1));
    s
}

fn cases() -> Vec<Case> {
    let top = |name, a: Agent| Case { name, list: vec![a], open: vec![], target: 1, member: false };
    let under = |name, parent: Agent, h: Agent| Case { name, list: vec![parent, h], open: vec![1], target: 2, member: true };
    let mut nested = agent(2, Some(1));
    nested.name = "mid".into();
    let mut deep = agent(3, Some(2));
    deep.name = "deep".into();
    vec![
        top("needs you", with_status(agent(1, None), Status::NeedsYou)),
        top("done", with_status(agent(1, None), Status::Done)),
        top("working", with_status(agent(1, None), Status::Working)),
        top("idle awake", agent(1, None)),
        top("asleep", asleep(agent(1, None))),
        Case {
            name: "a pipeline's top row",
            list: vec![pipeline(1, Status::Working), stage(Status::Working)],
            open: vec![],
            target: 1,
            member: false,
        },
        Case { name: "an open team's top row", list: vec![agent(1, None), helper(2, "h", None, 5)], open: vec![1], target: 1, member: false },
        Case { name: "a pipeline's stage", list: vec![pipeline(1, Status::Working), stage(Status::Working)], open: vec![1], target: 2, member: true },
        under("a helper", agent(1, None), helper(2, "h", None, 5)),
        Case { name: "a nested helper", list: vec![agent(1, None), nested, deep], open: vec![1], target: 3, member: true },
        under("an asleep helper", agent(1, None), asleep(helper(2, "h", None, 5))),
        under("a helper that needs you", agent(1, None), with_status(helper(2, "h", None, 5), Status::NeedsYou)),
    ]
}

#[test]
fn the_glass_glides_to_every_kind_of_row() {
    let mut failures = Vec::new();
    for case in cases() {
        for by_jump in [false, true] {
            let way = if by_jump { "jump" } else { "key" };
            let ctx = context(true);
            let mut list = case.list.clone();
            list.push(with_status(agent(100, None), Status::Working));
            let list = Agents::new(list);
            let (mut pane, mut time) = (AgentsPane::new(), 0.0);
            for k in &case.open {
                pane.expanded.insert(key(*k));
            }
            pane.selected = Some(key(100));
            pane.view.jumped = false;
            let start = Viewing { panes: vec![100], primary: Some(100), pinned: vec![] };
            for _ in 0..30 {
                frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &start);
            }
            let from = row_rect(&pane, 100);
            let (target, viewing) = (case.target, if by_jump { Viewing { panes: vec![100, 99], primary: Some(99), pinned: vec![] } } else { start });
            let to = if case.member { super::frame::member_glass(&pane, target) } else { row_rect(&pane, target) };
            if by_jump {
                pane.jump(key(target));
            } else {
                pane.selected = Some(key(target));
            }
            let got = glide(&ctx, &mut pane, &list, &mut time, &viewing, target, 20);
            let bad = glide_problems(&got, from, to);
            if !bad.is_empty() {
                let tops: Vec<_> = got.iter().map(|g| g.map(|(r, s)| (r.top(), s))).collect();
                failures.push(format!("{} by {way}: {bad:?}; tops/strengths {tops:?}", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// One frame, `focused` or not as the Agents pane, returning the shapes drawn.
fn frame_focused(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    viewing: &Viewing,
    focused: bool,
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        time: Some(*time),
        events: vec![],
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(
                ui,
                ui.painter(),
                rect,
                PaintArgs {
                    pane: 1,
                    focused,
                    c: &theme,
                    agents,
                    traffic: &Traffic::default(),
                    notes: &[],
                    viewing,
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    })
    .shapes
}

/// A pass where the Agents pane isn't drawn (its tab is hidden).
fn frame_hidden(ctx: &egui::Context, time: &mut f64) {
    *time += 0.05;
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(*time), ..Default::default() };
    let _ = ctx.run(input, |_| {});
}

fn frames(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, viewing: &Viewing, focused: bool, n: usize) {
    for _ in 0..n {
        frame_focused(ctx, pane, agents, time, viewing, focused);
    }
}

fn on_1() -> Viewing {
    Viewing { panes: vec![1], primary: Some(1), pinned: vec![] }
}

fn tab_99() -> Viewing {
    Viewing { panes: vec![1, 99], primary: Some(99), pinned: vec![] }
}

fn three() -> Agents {
    Agents::new(vec![with_status(agent(1, None), Status::Working), asleep(agent(2, None)), agent(3, None)])
}

/// The glass went back to card 1: held no more, on card 1 alone at full strength, none on card 2.
fn assert_back_on_1(pane: &AgentsPane) {
    assert_eq!(pane.jumping(), None, "the jump has ended");
    assert_eq!(pane.glass_key(), Some(key(1)), "the glass goes to card 1");
    let full: Vec<_> = pane.view.drawn_glass.iter().filter(|(_, _, s)| *s > 0.9).collect();
    assert!(full.len() == 1 && full[0].0 == key(1) && close(full[0].1, row_rect(pane, 1)), "one full glass, on card 1: {:?}", pane.view.drawn_glass);
    assert!(glasses_on(pane, key(2)).iter().all(|(_, s)| *s <= 0.01), "none on card 2: {:?}", pane.view.drawn_glass);
}

/// A jump made from the Agents pane's own tab (no agent's pane has the focus) isn't held when
/// the tab comes back after being hidden: the glass isn't left on the card jumped to.
#[test]
fn a_jump_from_the_agents_own_tab_isnt_highlighted_when_you_come_back() {
    let ctx = context(true);
    let list = three();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let v = Viewing::default();
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &v);
    }
    pane.jump(key(2));
    frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &v);
    for _ in 0..5 {
        frame_hidden(&ctx, &mut time);
    }
    for _ in 0..20 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &v);
    }
    assert_eq!(pane.jumping(), None, "the jump has ended");
    assert_eq!(pane.glass_key(), None, "no glass goes to card 2");
    assert!(glasses_on(&pane, key(2)).iter().all(|(_, s)| *s < 0.01), "no glass on card 2: {:?}", pane.view.drawn_glass);
}

/// A jump from a split is held while the new tab has the focus and the Agents pane doesn't,
/// and ends once the Agents pane has the focus again.
#[test]
fn a_jump_from_a_split_ends_when_the_agents_pane_has_the_focus_again() {
    let ctx = context(true);
    let list = three();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frames(&ctx, &mut pane, &list, &mut time, &on_1(), true, 30);
    pane.jump(key(2));
    frames(&ctx, &mut pane, &list, &mut time, &tab_99(), false, 10);
    assert_eq!(pane.jumping(), Some(key(2)), "held on card 2");
    assert_eq!(pane.glass_key(), Some(key(2)), "the glass is on card 2");
    frames(&ctx, &mut pane, &list, &mut time, &tab_99(), true, 20);
    assert_eq!(pane.jumping(), None, "the jump has ended");
    assert_ne!(pane.glass_key(), Some(key(2)), "the glass left card 2");
}

/// The focus coming back to the agent a jump left ends the jump: the glass goes back to it.
#[test]
fn when_the_focus_comes_back_to_where_a_jump_left_one_glass_goes_back() {
    let ctx = context(true);
    let list = three();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frames(&ctx, &mut pane, &list, &mut time, &on_1(), true, 30);
    pane.jump(key(2));
    frames(&ctx, &mut pane, &list, &mut time, &tab_99(), true, 10);
    frames(&ctx, &mut pane, &list, &mut time, &on_1(), true, 20);
    assert_back_on_1(&pane);
}

/// The app saying the focus request moved nothing ends the jump: the glass goes back.
#[test]
fn a_jump_the_app_couldnt_follow_lets_the_glass_go_back() {
    let ctx = context(true);
    let list = three();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frames(&ctx, &mut pane, &list, &mut time, &on_1(), true, 30);
    pane.jump(key(2));
    pane.jump_missed();
    frames(&ctx, &mut pane, &list, &mut time, &on_1(), true, 20);
    assert_back_on_1(&pane);
}

/// A jump to a row that then goes (a card, or a team's member) ends: the glass goes back.
#[test]
fn a_jump_to_a_row_that_goes_lets_the_glass_go_back() {
    let cases = [
        ("a card", vec![with_status(agent(1, None), Status::Working), asleep(agent(2, None)), agent(3, None)], false),
        ("a member", vec![agent(1, None), helper(2, "h", None, 5), agent(3, None)], true),
    ];
    let mut failures = Vec::new();
    for (name, list, member) in cases {
        let ctx = context(true);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.expanded.insert(key(1));
        let full = Agents::new(list.clone());
        let without = Agents::new(list.into_iter().filter(|a| a.pane != key(2)).collect());
        frames(&ctx, &mut pane, &full, &mut time, &on_1(), true, 30);
        pane.jump(key(2));
        frames(&ctx, &mut pane, &full, &mut time, &on_1(), true, 3);
        frames(&ctx, &mut pane, &without, &mut time, &on_1(), true, 30);
        let glass = glasses_on(&pane, key(1)).last().copied();
        let mut bad = Vec::new();
        if pane.jumping().is_some() {
            bad.push(format!("still jumping to {:?}", pane.jumping()));
        }
        if pane.glass_key() != Some(key(1)) {
            bad.push(format!("the glass goes to {:?}", pane.glass_key()));
        }
        let at = row_rect(&pane, 1);
        match glass {
            Some((r, s)) if s > 0.9 && (if member { r.contains_rect(at) } else { close(r, at) }) => {}
            other => bad.push(format!("no full glass on card 1 ({at:?}): {other:?}")),
        }
        if !bad.is_empty() {
            failures.push(format!("{name}: {bad:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
