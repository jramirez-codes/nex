//! Whole frames: keys, clicks, links, motion, scrolling, notices and caching.

use super::*;
use crate::agents::{Request, Target};
use crate::ui::glide::set_animations;

/// An egui context with fonts and animations `on` or off.
pub(super) fn context(on: bool) -> egui::Context {
    let ctx = reveal_ctx();
    set_animations(&ctx, on);
    ctx
}

/// Frames until nothing moves any more (a second's worth).
pub(super) fn settle(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) {
    for _ in 0..24 {
        frame(ctx, pane, agents, time, vec![]);
    }
}

/// The layout the pane last drew.
fn laid(pane: &AgentsPane) -> Arc<LaidOut> {
    Arc::clone(pane.view.laid.as_ref().expect("painted"))
}

/// Where the row of `k` is on screen (the body starts 6 down).
pub(super) fn row_rect(pane: &AgentsPane, k: u64) -> Rect {
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key(k))).expect("a stop").1;
    r.translate(Vec2::new(0.0, 6.0 - pane.scroll.pos))
}

/// A point on the row of `k` clear of its chevron and links.
pub(super) fn on_row(pane: &AgentsPane, k: u64) -> Pos2 {
    row_rect(pane, k).left_top() + Vec2::new(120.0, 20.0)
}

/// Where the row of `k`'s chevron is.
fn chevron(pane: &AgentsPane, k: u64) -> Pos2 {
    let l = laid(pane);
    let at = l.rows.find(key(k)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("shown");
    let r = row_rect(pane, k);
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// Where the first link of the row of `k` is (an agent's row: its third line's place).
fn on_link(pane: &AgentsPane, k: u64) -> Pos2 {
    let l = laid(pane);
    let at = l.rows.find(key(k)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("shown");
    Pos2::new(at.text_x + 20.0, row_rect(pane, k).top() + 76.0)
}

/// The keys of the rows in the order the pane's stops go.
fn stops(pane: &AgentsPane) -> Vec<u64> {
    pane.targets.iter().filter_map(|(t, _)| if let Target::Row(k) = t { Some(num(*k)) } else { None }).collect()
}

/// Where the row of `k` is drawn now, in content coordinates.
fn drawn_y(pane: &AgentsPane, time: f64, k: u64) -> f32 {
    pane.view.motion.rows.get(&key(k)).expect("drawn").y(time)
}

fn with_status(mut a: Agent, status: Status) -> Agent {
    a.status = status;
    a
}

/// [`frame_with`] in a window `width` wide, returning the shapes drawn.
fn frame_wide(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, width: f32) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))), time: Some(*time), ..Default::default() };
    let viewing = Viewing::default();
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: true, c: &theme, agents, notes: &[], viewing: &viewing });
        });
    })
    .shapes
}

#[test]
fn a_host_notice_fades_out_once_the_host_is_back() {
    use crate::ui::notice::{FADE, Notice, Tone};
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let none = Viewing::default();
    let down = [Notice { key: "devbox".into(), title: "Not connected".into(), detail: "devbox \u{00b7} trying again".into(), tone: Tone::Warning }];
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    assert_eq!(pane.view.notices.update(time, &down, true), [(&down[0], 1.0)]);

    // The host is back: the notice stays while it fades, then goes.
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
fn host_notices_push_the_list_down() {
    use crate::ui::notice::{Notice, Tone};
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None)]);
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    // Where the row is, to click on its top.
    let old = row_rect(&pane, 1).left_top() + Vec2::new(120.0, 4.0);
    let down = [Notice { key: "devbox".into(), title: "Not connected".into(), detail: "trying again".into(), tone: Tone::Warning }];
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let click_at = |pane: &mut AgentsPane, time: &mut f64, at: Pos2| {
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            frame_with(&ctx, pane, &list, time, events, &none, &down);
        }
    };
    click_at(&mut pane, &mut time, old);
    assert!(pane.requests.is_empty(), "the row isn't there any more: the notice is");
    // It's lower down, past the notice.
    let mut y = old.y;
    while pane.requests.is_empty() && y < 400.0 {
        y += 4.0;
        click_at(&mut pane, &mut time, Pos2::new(old.x, y));
    }
    assert_eq!(pane.requests, vec![Request::Focus(key(1))]);
    assert!(y > old.y + 20.0, "{y}");
}

#[test]
fn the_keys_go_through_pipelines_then_needs_you_working_idle_and_done() {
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
    assert_eq!(seen, [20, 11, 12, 13, 14]);
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 14, "nothing after the last");
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20);
    assert!(pane.key(egui::Key::ArrowUp, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20, "nothing before the first");
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 14);
}

#[test]
fn a_closed_teams_members_arent_stops_and_an_open_teams_are() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(stops(&pane), [1, 9]);
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(stops(&pane), [1, 2, 3, 9]);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, Some(key(2)));
}

#[test]
fn space_opens_and_closes_a_team_and_closing_moves_a_members_selection_to_the_top_row() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.contains(&key(1)) && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 2, 3, 9]);

    pane.selected = Some(key(3));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.is_empty());
    assert_eq!(pane.selected, Some(key(1)), "the member's selection went up to its team's top row");
    assert_eq!(stops(&pane), [1, 9]);
    // Space on a row with no team jumps to it.
    pane.selected = Some(key(9));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
}

#[test]
fn space_on_a_sub_agents_row_jumps_to_its_tab_and_leaves_the_team_open() {
    use crate::agents::model::sub_key;
    let ctx = context(false);
    let (first, second) = (sub_key(key(1), "s1"), sub_key(key(1), "s2"));
    let subs = [(first, "Explore", 10), (second, "Plan", 20)].map(|(k, kind, started)| Agent { pane: k, ..sub(2, Some(kind), started) });
    let agents = Agents::new(vec![agent(1, None), subs[0].clone(), subs[1].clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(pane.targets.len(), 3);
    pane.selected = Some(first);
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(first)]);
    assert!(pane.expanded.contains(&key(1)));
    // Clicking its row asks for it too.
    pane.requests.clear();
    let at =
        pane.targets.iter().find(|(t, _)| *t == Target::Row(second)).unwrap().1.translate(Vec2::new(0.0, 6.0)).left_top() + Vec2::new(120.0, 15.0);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(second)]);
}

/// Agent `lead` having started the pipeline 5 (and `lead` is idle), in a list of `n` idle
/// agents before it.
fn with_link(n: u64, lead: u64) -> Agents {
    let mut run = pipeline(5, Status::Working);
    run.team.parent = Some(key(lead));
    run.name = "Feature".into();
    Agents::new(std::iter::once(run).chain((1..=n).map(|p| agent(p, None))).collect())
}

#[test]
fn enter_on_a_row_asks_to_focus_it_and_on_a_link_selects_the_pipeline_scrolls_to_it_and_flashes_it() {
    let ctx = context(true);
    // The agent that started the run is last of forty, a long way under the pipeline.
    let agents = with_link(40, 40);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(7));
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(7))]);
    pane.requests.clear();

    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!((pane.selected, pane.link), (Some(key(40)), Some(key(5))), "the last stop is the link, right after its row");
    assert!(pane.scroll.pos > 0.0, "scrolled down to it");
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(pane.requests.is_empty(), "a link jumps nowhere");
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!((pane.selected, pane.link), (Some(key(5)), None));
    assert_eq!(pane.view.flash.map(|(k, _)| k), Some(key(5)), "flashing");
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.scroll.pos, 0.0, "scrolled up to the pipeline");
    assert_eq!(pane.view.flash, None, "the flash has faded");

    // With animations off the selection is enough.
    set_animations(&ctx, false);
    pane.selected = Some(key(40));
    pane.link = Some(key(5));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!((pane.selected, pane.view.flash), (Some(key(5)), None));
}

/// An agent that started more pipelines than its row has room for: the keys stop on the
/// links drawn and no others, so Down never lands on one that isn't there.
#[test]
fn only_the_links_drawn_are_stops() {
    let ctx = context(false);
    let runs = (10..22).map(|p| {
        let mut run = pipeline(p, Status::Working);
        run.team.parent = Some(key(1));
        run.name = format!("a-long-pipeline-name-{p}");
        run
    });
    let agents = Agents::new(std::iter::once(agent(1, None)).chain(runs).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for _ in 0..3 {
        frame_wide(&ctx, &mut pane, &agents, &mut time, 420.0);
    }
    let l = laid(&pane);
    let shown = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(1)).unwrap().links;
    let stops = pane.targets.iter().filter(|(t, _)| matches!(t, Target::Link { row, .. } if *row == key(1))).count();
    assert!(shown > 0 && shown < 12, "{shown} of 12 fit");
    assert_eq!(stops, shown);
}

#[test]
fn a_link_stop_comes_right_after_its_row() {
    let ctx = context(false);
    let agents = with_link(3, 2);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    let order: Vec<Target> = pane.targets.iter().map(|(t, _)| *t).collect();
    assert_eq!(
        order,
        [Target::Row(key(5)), Target::Row(key(1)), Target::Row(key(2)), Target::Link { row: key(2), pipeline: key(5) }, Target::Row(key(3))]
    );
    pane.selected = Some(key(2));
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!((pane.selected, pane.link), (Some(key(2)), Some(key(5))));
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!((pane.selected, pane.link), (Some(key(3)), None));
}

#[test]
fn clicking_a_link_does_what_enter_on_it_does() {
    let ctx = context(true);
    let agents = with_link(3, 2);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(1));
    let at = on_link(&pane, 2);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.requests.is_empty(), "the capsule isn't the row");
    assert_eq!((pane.selected, pane.link), (Some(key(5)), None));
    assert_eq!(pane.view.flash.map(|(k, _)| k), Some(key(5)));
    assert!(!pane.view.jumped);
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
    assert!(pane.view.jumped && pane.highlighted().is_none(), "the highlight is put away until a key moves it");
    pane.requests.clear();

    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.requests.is_empty(), "the chevron isn't the row");
    assert!(pane.expanded.contains(&key(1)));
    assert_eq!(pane.selected, Some(key(1)));
    assert_eq!(stops(&pane), [1, 2, 9]);
    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.expanded.is_empty() && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 9]);
}

#[test]
fn a_member_coming_on_screen_opens_its_team_and_closing_it_keeps_it_closed_while_looking() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.expanded.is_empty());
    let on = Viewing { panes: vec![2], primary: Some(2), pinned: vec![] };
    frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    assert!(pane.expanded.contains(&key(1)), "its row is there to see");
    assert_eq!(stops(&pane), [1, 2]);
    pane.toggle_team(key(1));
    for _ in 0..3 {
        frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    }
    assert!(pane.expanded.is_empty(), "still looking: it stays closed");
}

#[test]
fn rows_glide_when_the_list_changes_and_snap_with_animations_off() {
    for animate in [true, false] {
        let ctx = context(animate);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        let list = Agents::new(vec![agent(1, None), agent(2, None)]);
        settle(&ctx, &mut pane, &list, &mut time);
        let was = drawn_y(&pane, time, 2);
        // 2 needs you now: it moves up into its own section, over 1.
        let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::NeedsYou)]);
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
        let to = pane.view.motion.rows.get(&key(2)).unwrap().target_y();
        assert!(to < was);
        if animate {
            frame(&ctx, &mut pane, &list, &mut time, vec![]);
            let mid = drawn_y(&pane, time, 2);
            assert!(mid < was && mid > to, "gliding: {to} < {mid} < {was}");
            assert!(pane.view.motion.busy(time));
            settle(&ctx, &mut pane, &list, &mut time);
        }
        assert_eq!(drawn_y(&pane, time, 2), to);
        assert!(!pane.view.motion.busy(time));
    }
}

#[test]
fn a_gone_row_fades_out_where_it_was_and_a_new_one_fades_in() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let at = drawn_y(&pane, time, 2);
    let list = Agents::new(vec![agent(1, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let it = pane.view.motion.rows.get(&key(2)).expect("still drawn");
    assert!(it.leaving && it.opacity(time) < 1.0 && it.opacity(time) > 0.0, "{}", it.opacity(time));
    assert_eq!(it.y(time), at, "where it was");
    assert_eq!(stops(&pane), [1], "and no stop");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none(), "gone once faded");

    let list = Agents::new(vec![agent(1, None), agent(3, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let fresh = pane.view.motion.rows.get(&key(3)).unwrap();
    assert!(fresh.opacity(time) < 1.0, "fading in");
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.rows.get(&key(3)).unwrap().opacity(time), 1.0);
}

#[test]
fn the_last_row_going_leaves_the_empty_state_once_it_has_faded() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &Agents::new(vec![agent(1, None)]), &mut time);
    let none = Agents::new(vec![]);
    frame(&ctx, &mut pane, &none, &mut time, vec![]);
    assert!(!pane.view.motion.rows.is_empty(), "fading");
    settle(&ctx, &mut pane, &none, &mut time);
    assert!(pane.view.motion.rows.is_empty());
}

#[test]
fn opening_a_team_slides_its_members_out_from_under_its_top_row_and_closing_slides_them_back() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let top = drawn_y(&pane, time, 1);
    let below = drawn_y(&pane, time, 9);
    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert_eq!((member.y(time - 0.05), member.opacity(time - 0.05)), (top, 0.0), "starts under the top row, unseen");
    assert!(pane.view.motion.teams.get(time, &key(1)) < 1.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(
        drawn_y(&pane, time, 9) > below && drawn_y(&pane, time, 9) < pane.view.motion.rows.get(&key(9)).unwrap().target_y(),
        "the rows below glide down"
    );
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.teams.get(time, &key(1)), 1.0, "the chevron has turned");

    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert!(member.leaving && member.target_y() == top, "slides back under the top row");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none());
    assert_eq!(drawn_y(&pane, time, 9), below);
}

#[test]
fn a_pipeline_whose_stage_changes_state_stays_where_it_was() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let stage = |status| {
        let mut s = with_status(helper(2, "build", Some("build"), 5), status);
        s.team.parent = Some(key(1));
        s
    };
    let mut older = pipeline(3, Status::Working);
    older.team.started = 1;
    let mut newer = pipeline(1, Status::Working);
    newer.team.started = 9;
    let list = Agents::new(vec![older.clone(), newer.clone(), stage(Status::Working), agent(7, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let before: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    // The stage needs you: the pipeline is Needs you, and still in Pipelines.
    let list = Agents::new(vec![older, newer, stage(Status::NeedsYou), agent(7, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(!pane.view.motion.busy(time), "nothing moves");
    let after: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    assert_eq!(before, after);
    assert_eq!(stops(&pane), [1, 3, 7]);
}

#[test]
fn the_rows_arent_made_again_while_the_generation_is_the_same() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let rows = Arc::clone(pane.view.rows.as_ref().unwrap());
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
    // A new list, even of the same agents, is new rows.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame(&ctx, &mut pane, &again, &mut time, vec![]);
    assert!(!Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
}

#[test]
fn the_layout_is_kept_until_the_rows_the_width_or_an_open_team_change() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let first = laid(&pane);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&first, &laid(&pane)), "nothing changed: the same layout");

    // A team opens: laid out again, with its rows.
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let open = laid(&pane);
    assert!(!Arc::ptr_eq(&first, &open));
    assert!(Arc::ptr_eq(&open.rows, &first.rows), "the rows themselves are kept");
    assert_eq!(stops(&pane), [1, 2, 3]);

    // A narrower pane: laid out again.
    frame_wide(&ctx, &mut pane, &list, &mut time, 400.0);
    let narrow = laid(&pane);
    assert!(!Arc::ptr_eq(&open, &narrow) && narrow.width == 400.0);
    assert!(narrow.layout.metrics.narrow);

    // A new list (even of the same agents): new rows, laid out again.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame_wide(&ctx, &mut pane, &again, &mut time, 400.0);
    let relisted = laid(&pane);
    assert!(!Arc::ptr_eq(&relisted.rows, &narrow.rows));
}

#[test]
fn narrow_and_wide_each_agent_is_a_card() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::Working)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [400.0, 800.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        assert_eq!(laid(&pane).layout.cards.len(), 2, "{width}");
        assert_eq!(stops(&pane), [2, 1]);
    }
}

/// Enough agents that their rows overflow [`frame`]'s window, and a pane that has drawn
/// them once.
fn overflowing(ctx: &egui::Context, time: &mut f64) -> (Agents, AgentsPane) {
    let agents = Agents::new((1..40).map(|p| agent(p, None)).collect());
    let mut pane = AgentsPane::new();
    frame(ctx, &mut pane, &agents, time, vec![]);
    (agents, pane)
}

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

#[test]
fn a_selection_that_is_gone_moves_to_its_teams_top_row_or_the_first_row() {
    let ctx = context(false);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    pane.selected = Some(key(2));
    // The helper is gone: the team broke up, so there's no top row to go to.
    let list = Agents::new(vec![agent(1, None), agent(9, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert_eq!(pane.selected, Some(key(1)), "the first row");
    assert!(pane.expanded.is_empty(), "no longer a team: it closes");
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
                    pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: true, c: &theme, agents: &list, notes: &[], viewing: &viewing });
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

/// The cards drawn with `viewing` on screen, `width` wide: each card border's stroke color.
fn card_borders(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, viewing: &Viewing) -> Vec<Color32> {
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
                    pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: false, c: &theme, agents, notes: &[], viewing });
                });
            })
            .shapes;
    }
    shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius.nw == crate::agents::view::paint::CARD_RADIUS => Some(r.stroke.color),
            _ => None,
        })
        .collect()
}

/// An agent on screen in the shown tab, or in a pinned pane, has its card ringed in the
/// accent, the focused pane's most strongly; one not on screen doesn't.
#[test]
fn an_agent_on_screen_has_its_card_ringed() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    // The selected card has no ring (its glass is its mark): select one off screen.
    pane.selected = Some(key(3));
    let accent = |c: &Color32| c.r() < c.b() && c.a() > 40;
    let none = card_borders(&ctx, &mut pane, &list, &mut time, &Viewing::default());
    assert_eq!(none.iter().filter(|c| accent(c)).count(), 0, "{none:?}");
    // 1 in the focused pane, 2 beside it in a pinned one.
    let on = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![2] };
    let borders = card_borders(&ctx, &mut pane, &list, &mut time, &on);
    assert_eq!(borders.iter().filter(|c| accent(c)).count(), 2, "{borders:?}");
    let alphas: Vec<u8> = borders.iter().filter(|c| accent(c)).map(|c| c.a()).collect();
    assert!(alphas.iter().max() > alphas.iter().min(), "the focused pane's strongest: {alphas:?}");
}

/// Every text a frame drew, whether it was cut short (with an ellipsis), and whether it's in
/// the bold font (a card's first line).
fn drawn_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, bool, bool)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, bool, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let bold = t
                    .galley
                    .job
                    .sections
                    .first()
                    .is_some_and(|s| s.format.font_id.family == egui::FontFamily::Name(crate::ui::paint::UI_BOLD.into()));
                out.push((t.galley.text().to_string(), t.galley.elided, bold));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// An agent `status`, asleep or not, with a long name and no task, in a pane of the usual
/// width: its card shows its whole name on its first line, as one at work does, with no
/// ellipsis (it showed its folder there, its name only on the line under it).
fn shows_its_whole_name(status: Status, asleep: bool) {
    let name = "Rework the tracker so remote panes follow their transcripts";
    let mut a = Agent { name: name.into(), task: None, session: Some(name.into()), status, ..agent(1, None) };
    if asleep {
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep: true,
        };
    }
    let ctx = context(false);
    let list = Agents::new(vec![a]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(texts.iter().any(|(t, cut, bold)| t == name && !cut && *bold), "its name, whole, on its first line: {texts:?}");
    assert!(!texts.iter().any(|(_, cut, _)| *cut), "nothing cut short: {texts:?}");
    // Too narrow for it: cut short with an ellipsis, not faded out.
    frame_wide(&ctx, &mut pane, &list, &mut time, 300.0);
    let narrow = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 300.0));
    assert!(narrow.iter().any(|(t, cut, bold)| t == name && *cut && *bold), "{narrow:?}");
}

#[test]
fn a_sleeping_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, true);
}

#[test]
fn an_idle_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, false);
}

/// The selection drawn in a frame `width` wide: each rect filled with the selection's flat
/// fill (its glass where glass can't draw, as here with no GPU).
fn selection_fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.fill == crate::agents::view::paint::selection_fill() => out.push(r.rect),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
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
    assert!((heading.top() - (last.top() - 6.0 + pane.scroll.pos)).abs() < 0.5, "heading for card 3: {heading:?} vs {last:?}");
    assert!(fills.len() == 1 && close(fills[0], first), "it sets off from card 1: {fills:?}");
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && fills[0].top() > first.top() && fills[0].top() < last.top(), "gliding: {fills:?}");
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && close(fills[0], last), "there: {fills:?}");
}

/// The card selected while its agent is on screen has one mark, the tinted glass: no accent
/// ring round it as well. The other card on screen keeps its ring.
#[test]
fn a_selected_card_on_screen_has_no_ring_as_well_as_its_glass() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let accent = |c: &Color32| c.r() < c.b() && c.a() > 40;
    let on = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![] };
    pane.selected = Some(key(1));
    let borders = card_borders(&ctx, &mut pane, &list, &mut time, &on);
    assert_eq!(borders.iter().filter(|c| accent(c)).count(), 1, "only card 2 ringed: {borders:?}");
    pane.selected = Some(key(3));
    let borders = card_borders(&ctx, &mut pane, &list, &mut time, &on);
    assert_eq!(borders.iter().filter(|c| accent(c)).count(), 2, "both ringed once 3 is selected: {borders:?}");
}

/// A sleeping agent's card says its whole title, as `nex-host ls` does (its name and its
/// role): on one line where it fits, run on into the next where it doesn't, never cut short
/// at a pane's usual widths.
#[test]
fn a_sleeping_agents_card_shows_its_whole_title() {
    let title = "Agents pane redesign (build)";
    let mut a = Agent { name: "Agents pane redesign".into(), task: None, session: Some("Agents pane redesign".into()), ..agent(1, None) };
    a.team.role = Some("build".into());
    a.source = Source::Remote {
        host: "devbox".into(),
        target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
        session: "s".into(),
        pane: None,
        asleep: true,
    };
    let ctx = context(false);
    let list = Agents::new(vec![a.clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [760.0, 420.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, width));
        assert!(texts.iter().any(|(t, cut, bold)| t == title && !cut && *bold), "{width}: {texts:?}");
    }
    // Too long for its line: on two, whole.
    let long = "Rework the tracker so remote panes follow their transcripts (build)";
    let mut b = Agent { name: long.trim_end_matches(" (build)").into(), ..a };
    b.session = Some(b.name.clone());
    let list = Agents::new(vec![b]);
    frame_wide(&ctx, &mut pane, &list, &mut time, 420.0);
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 420.0);
    let mut rows = None;
    fn walk(s: &egui::Shape, long: &str, rows: &mut Option<(usize, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, long, rows)),
            egui::Shape::Text(t) if t.galley.text() == long => *rows = Some((t.galley.rows.len(), t.galley.elided)),
            _ => {}
        }
    }
    shapes.iter().for_each(|s| walk(&s.shape, long, &mut rows));
    assert_eq!(rows, Some((2, false)), "two lines, nothing cut");
}
