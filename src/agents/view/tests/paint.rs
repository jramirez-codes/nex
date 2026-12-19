//! Rows, badges, step bars and links as painted.

use super::*;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::{
    BLUE, CardLook, GREEN, ORANGE, PURPLE, RowHits, RowLook, badge_color, card_border, label_rooms, row, run_phase, step_bar,
};
use crate::agents::view::rows::{Badge, Meta, Row, RowKind, RunLink, StepGroup};
use crate::ui::theme::ACCENT;
use egui::Shape;

/// A row of `kind` for `agent`, with nothing else on it.
fn bare(agent: Agent, kind: RowKind, badge: Badge) -> Row {
    Row {
        agent: Arc::new(agent),
        kind,
        team: 0,
        parent: None,
        level: 0,
        linked: false,
        last: false,
        badge,
        name: "Nova".into(),
        task: None,
        meta: Vec::new(),
        steps: Vec::new(),
        links: Vec::new(),
    }
}

fn placed(m: &Metrics, width: f32, h: f32) -> Placed {
    let rect = Rect::from_min_size(Pos2::new(10.0, 40.0), Vec2::new(width, h));
    let avatar = Rect::from_min_size(rect.min + Vec2::new(m.pad, 10.0), Vec2::splat(m.avatar));
    Placed { row: 0, rect, level: 0, avatar, text_x: avatar.right() + m.gap, links: usize::MAX }
}

fn texts(s: &Shape, out: &mut Vec<(String, Color32)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        Shape::Text(t) => out.push((t.galley.job.text.clone(), t.galley.job.sections.first().map_or(t.fallback_color, |s| s.format.color))),
        _ => {}
    }
}

/// What `row` paints: its hit boxes, and each text drawn with its color.
fn paint_row(r: &Row, placed: &Placed, m: &Metrics, look: &RowLook, viewing: &Viewing) -> (RowHits, Vec<(String, Color32)>) {
    let ctx = reveal_ctx();
    let theme = Theme::from_config(&crate::config::Config::default());
    let mut result = None;
    let mut out = None;
    for time in [0.0, 0.1] {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(time), ..Default::default() };
        out = Some(ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let f = Frame {
                    base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                    viewing,
                    now: Instant::now(),
                    time,
                    animate: true,
                };
                result = Some(row(&f, ui.painter(), placed, r, m, look));
            });
        }));
    }
    let mut found = Vec::new();
    for s in &out.unwrap().shapes {
        texts(&s.shape, &mut found);
    }
    (result.unwrap(), found)
}

fn color_of(found: &[(String, Color32)], text: &str) -> Option<Color32> {
    found.iter().find(|(t, _)| t == text).map(|(_, c)| *c)
}

fn link(n: u64, name: &str) -> RunLink {
    RunLink { pipeline: key(n), name: name.into(), badge: Badge::Working }
}

#[test]
fn a_step_bar_splits_by_stage_count() {
    let r = Rect::from_min_size(Pos2::new(5.0, 7.0), Vec2::new(318.0, 4.0));
    let bars = step_bar(r, &[1, 2, 3]);
    assert_eq!(bars.len(), 3);
    // 318 less two 8 pt gaps, shared 1:2:3.
    let room = 302.0;
    for ((g, _), n) in bars.iter().zip([1.0, 2.0, 3.0]) {
        assert!((g.width() - room * n / 6.0).abs() < 0.01, "{g:?}");
        assert_eq!((g.top(), g.height()), (7.0, 4.0));
    }
    assert!((bars[1].0.left() - bars[0].0.right() - 8.0).abs() < 0.01);
    assert!((bars[2].0.left() - bars[1].0.right() - 8.0).abs() < 0.01);
    assert_eq!(bars[0].0.left(), r.left());
    assert!((bars[2].0.right() - r.right()).abs() < 0.01);
    for (g, segs) in &bars {
        assert!((segs[0].left() - g.left()).abs() < 0.01);
        assert!((segs.last().unwrap().right() - g.right()).abs() < 0.01);
        for w in segs.windows(2) {
            assert!((w[1].left() - w[0].right() - 2.0).abs() < 0.01);
            assert!((w[0].width() - w[1].width()).abs() < 0.01);
        }
    }
    assert_eq!([bars[0].1.len(), bars[1].1.len(), bars[2].1.len()], [1, 2, 3]);
}

#[test]
fn a_step_bar_with_one_stage_or_many() {
    let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 4.0));
    let one = step_bar(r, &[1]);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, r);
    assert_eq!(one[0].1, vec![r]);
    let many = step_bar(r, &[1; 5]);
    assert_eq!(many.len(), 5);
    assert!((many[4].0.right() - 100.0).abs() < 0.01);
    assert!((many[0].0.width() - 13.6).abs() < 0.01);
    assert!(step_bar(r, &[]).is_empty());
}

#[test]
fn a_teams_top_row_has_a_chevron_only_when_it_opens() {
    let m = Metrics::WIDE;
    let r = bare(agent(1, None), RowKind::Agent, Badge::Idle);
    let at = placed(&m, 400.0, m.agent_h);
    let (hits, _) = paint_row(&r, &at, &m, &RowLook { open: Some(0.0), ..Default::default() }, &Viewing::default());
    let c = hits.chevron.expect("a chevron");
    assert_eq!(c.size(), Vec2::splat(32.0));
    assert!(c.center().x >= at.rect.right() - 20.0 && c.center().x < at.rect.right());
    assert!((c.center().y - at.avatar.center().y).abs() < 0.01);
    let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.chevron, None);
}

#[test]
fn links_get_a_box_each_left_to_right_inside_the_row() {
    let m = Metrics::WIDE;
    let mut r = bare(agent(1, None), RowKind::Agent, Badge::Idle);
    r.links = vec![link(2, "export"), link(3, "review"), link(4, "ship")];
    let at = placed(&m, 500.0, m.agent_h + m.links_h);
    let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.links.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [key(2), key(3), key(4)]);
    for (_, c) in &hits.links {
        assert_eq!(c.height(), 22.0);
        assert!(c.left() >= at.text_x && c.right() <= at.rect.right() - m.pad);
        assert_eq!(c.top(), hits.links[0].1.top());
    }
    for w in hits.links.windows(2) {
        assert!((w[1].1.left() - w[0].1.right() - 6.0).abs() < 0.01);
    }
    assert!(hits.links[0].1.top() > at.rect.top() + 52.5);
    assert!(hits.links[0].1.bottom() <= at.rect.bottom());

    // A row with room for two of them leaves the third out.
    let narrow = placed(&m, hits.links[1].1.right() - at.rect.left() + m.pad + 4.0, m.agent_h + m.links_h);
    let (hits, _) = paint_row(&r, &narrow, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.links.len(), 2);
    // Only the ones the layout found room for (the keys stop on no others).
    let (hits, _) = paint_row(&r, &Placed { links: 1, ..at.clone() }, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.links.len(), 1);
}

/// Every kind of row draws its links in the band the layout keeps at its foot: a pipeline's
/// (whose third line has no place) under its step bar, not over its first line.
#[test]
fn links_sit_in_the_rows_links_band_whatever_its_kind() {
    for m in [Metrics::WIDE, Metrics::NARROW] {
        for (kind, h) in [(RowKind::Pipeline, m.pipeline_h), (RowKind::Agent, m.agent_h), (RowKind::Sub, m.sub_h)] {
            let mut r = bare(agent(1, None), kind, Badge::Working);
            r.links = vec![link(2, "export")];
            let at = placed(&m, 500.0, h + m.links_h);
            let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
            let cap = hits.links[0].1;
            assert!(
                cap.top() >= at.rect.top() + h - 3.0 && cap.bottom() <= at.rect.bottom(),
                "{kind:?} narrow {}: {cap:?} in {:?}",
                m.narrow,
                at.rect
            );
        }
    }
}

#[test]
fn a_worktree_has_a_box_with_its_full_path() {
    let m = Metrics::WIDE;
    let mut r = bare(agent(1, None), RowKind::Agent, Badge::Idle);
    r.meta = vec![Meta::Text("claude".into()), Meta::Worktree { short: "fix-it".into(), path: "/home/u/code/nex-fix-it".into() }];
    let at = placed(&m, 400.0, m.agent_h);
    let (hits, found) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    let (rect, path) = hits.worktree.expect("a worktree box");
    assert_eq!(path, "/home/u/code/nex-fix-it");
    assert!(rect.width() > 10.0 && rect.left() > at.text_x);
    assert!(found.iter().any(|(t, _)| t == "\u{e725} fix-it"));
    r.meta = vec![Meta::Text("claude".into())];
    let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.worktree, None);
}

#[test]
fn a_task_is_orange_only_when_the_agent_needs_you() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    for (badge, orange) in [(Badge::NeedsYou, true), (Badge::Working, false)] {
        let mut r = bare(agent(1, None), RowKind::Agent, badge);
        r.task = Some("Wait for a go".into());
        let (_, found) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
        let c = color_of(&found, "Wait for a go").expect("the task is painted");
        assert_eq!(c == ORANGE, orange, "{badge:?}");
    }
}

#[test]
fn a_tab_is_accented_while_the_agent_is_on_screen() {
    let m = Metrics::WIDE;
    let mut r = bare(pipeline(1, Status::Working), RowKind::Pipeline, Badge::Working);
    r.meta = vec![Meta::Tab(2)];
    let at = placed(&m, 500.0, m.pipeline_h);
    let seen = Viewing { panes: vec![1], primary: Some(1), pinned: vec![] };
    let (_, found) = paint_row(&r, &at, &m, &RowLook::default(), &seen);
    assert_eq!(color_of(&found, "Tab 3"), Some(ACCENT));
    let (_, found) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    let dim = color_of(&found, "Tab 3").expect("painted");
    assert_ne!(dim, ACCENT);
}

#[test]
fn badges_have_their_colors() {
    assert_eq!(badge_color(Badge::Working), GREEN);
    assert_eq!(badge_color(Badge::NeedsYou), ORANGE);
    assert_eq!(badge_color(Badge::InReview), PURPLE);
    assert_eq!(badge_color(Badge::Done), BLUE);
    assert_eq!(badge_color(Badge::Queued), badge_color(Badge::Idle));
}

#[test]
fn a_held_long_task_scrolls_and_a_short_one_does_not() {
    let m = Metrics::WIDE;
    let at = placed(&m, 300.0, m.agent_h);
    let mut r = bare(agent(1, None), RowKind::Agent, Badge::Working);
    r.task = Some("Read every file under the source tree and write down what each of them is for".into());
    let held = RowLook { held: Some(1.5), ..Default::default() };
    let (hits, _) = paint_row(&r, &at, &m, &held, &Viewing::default());
    assert!(hits.shifted > 0.0, "{}", hits.shifted);
    let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    assert_eq!(hits.shifted, 0.0);
    r.task = Some("Short".into());
    let (hits, _) = paint_row(&r, &at, &m, &held, &Viewing::default());
    assert_eq!(hits.shifted, 0.0);
}

#[test]
fn a_pipeline_row_labels_its_steps() {
    let m = Metrics::WIDE;
    let mut r = bare(pipeline(1, Status::Working), RowKind::Pipeline, Badge::Working);
    let step = |name: &str, stages: Vec<Badge>, finished, done, current| StepGroup { name: name.into(), stages, finished, done, current };
    r.steps = vec![step("Plan", vec![Badge::Done], 1, true, false), step("Build", vec![Badge::Done, Badge::Working, Badge::Queued], 1, false, true)];
    let at = placed(&m, 500.0, m.pipeline_h);
    let (_, found) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
    assert!(color_of(&found, "Plan ✓").is_some());
    assert!(color_of(&found, "Build").is_some());
    assert!(color_of(&found, " 1 of 3 in").is_some());
}

/// A pipeline's tile moves while its run works, as its badge breathes and its tab's tile
/// moves, even when a stage that finished unseen made its team's status Done.
#[test]
fn a_pipelines_tile_moves_while_its_run_works() {
    let mut r = bare(Agent { status: Status::Done, ..pipeline(1, Status::Done) }, RowKind::Pipeline, Badge::Working);
    assert!(run_phase(&r, true, 0.3).is_some(), "the run works: it moves");
    assert_eq!(run_phase(&r, false, 0.3), None, "animations off: still");
    for badge in [Badge::Done, Badge::NeedsYou, Badge::Idle, Badge::InReview] {
        r.badge = badge;
        assert_eq!(run_phase(&r, true, 0.3), None, "{badge:?}: still");
    }
}

/// On a phone-width bar with 1 plan, 6 build and 1 merge stage, each step's label stops
/// short of the next one's: "Plan ✓" can't run over "Build 3 of 6 in".
#[test]
fn step_labels_stop_before_the_next_step() {
    let bar = Rect::from_min_size(Pos2::new(70.0, 0.0), Vec2::new(260.0, 4.0));
    let groups: Vec<Rect> = step_bar(bar, &[1, 6, 1]).into_iter().map(|(g, _)| g).collect();
    let rooms = label_rooms(&groups, 340.0);
    for i in 0..2 {
        assert!(groups[i].left() + rooms[i] < groups[i + 1].left(), "label {i} runs into the next: {rooms:?}");
    }
    assert!(rooms[0] < 35.0, "the plan's group is narrower than its label: {}", rooms[0]);
    assert_eq!(groups[2].left() + rooms[2], 340.0, "the last one runs to the row's right");
}

/// A top row on screen has a pill saying so, by its name: `Viewing`, or `Pinned` when the pane
/// showing it is pinned; one not on screen has none.
#[test]
fn a_top_row_on_screen_says_viewing_or_pinned() {
    let m = Metrics::WIDE;
    let r = bare(agent(1, None), RowKind::Agent, Badge::Working);
    let at = placed(&m, 600.0, m.agent_h);
    let words = |look: RowLook| paint_row(&r, &at, &m, &look, &Viewing::default()).1.into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    let on = RowLook { seen: 1.0, primary: 1.0, ..Default::default() };
    assert!(words(on).contains(&"Viewing".to_string()));
    let pinned = words(RowLook { pinned: true, ..on });
    assert!(pinned.contains(&"Pinned".to_string()) && !pinned.contains(&"Viewing".to_string()));
    let off = words(RowLook::default());
    assert!(!off.contains(&"Viewing".to_string()) && !off.contains(&"Pinned".to_string()));
}

/// A card's border: the accent only for what's on screen (the ring, stronger for the
/// focused pane's), and never on the selected card, even on screen: its tinted glass is its
/// one mark. A hairline otherwise, brighter under the pointer.
#[test]
fn a_cards_border_says_viewed_or_hovered_and_never_doubles_the_selection() {
    let plain = card_border(&CardLook::default());
    let hovered = card_border(&CardLook { hover: 1.0, ..Default::default() });
    assert!(hovered.0.a() > plain.0.a());
    let selected = card_border(&CardLook { selected: true, seen: 1.0, primary: 1.0, ..Default::default() });
    assert_eq!(selected, plain, "selected and on screen: no ring");
    // The selection's glass is the accent, tinted; its fallback the accent, translucent.
    let tint = crate::agents::view::paint::selection_material().tint;
    assert!(tint.a() > 0 && tint.b() > tint.r(), "{tint:?}");
    let fill = crate::agents::view::paint::selection_fill();
    assert!(fill.a() > 0 && fill.a() < 255 && fill.b() > fill.r(), "{fill:?}");
    let primary = card_border(&CardLook { seen: 1.0, primary: 1.0, ..Default::default() });
    let shared = card_border(&CardLook { seen: 1.0, primary: 0.0, ..Default::default() });
    assert_eq!(primary, (ACCENT.gamma_multiply(0.75), 1.5));
    assert!(shared.0.a() < primary.0.a() && shared.1 < primary.1);
}
