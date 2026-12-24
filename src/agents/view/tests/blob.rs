//! The liquid blob badge: which rows have it (an agent's, while a run it started works), and how
//! it is drawn.

use super::*;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::{BADGE_RING, POINTS, RowLook, badge_at, badge_color, outline, row};
use crate::agents::view::rows::{Badge, Row, RowKind, Rows};
use crate::agents::view::state::blobs::{Blobs, Liquid};
use crate::agents::view::state::pulse::STEP;
use crate::agents::view::tests::paint::{bare, circles, placed};
use crate::agents::view::tests::perf::frame_at;
use egui::{Color32, Rect, Shape, Vec2};

fn built(agents: Vec<Agent>) -> Rows {
    Rows::new(&Agents::new(agents), &Library::new())
}

fn found(rows: &Rows, pane: u64) -> &Row {
    &rows.rows[rows.find(key(pane)).unwrap()]
}

/// A pipeline run that agent `parent` started.
fn run(pane: u64, parent: u64, status: Status) -> Agent {
    let mut a = pipeline(pane, status);
    a.team.parent = Some(key(parent));
    a
}

fn at_status(pane: u64, parent: u64, status: Status) -> Agent {
    Agent { status, ..agent(pane, Some(parent)) }
}

/// A sub-agent of `parent`.
fn sub_of(pane: u64, parent: u64, status: Status) -> Agent {
    let mut a = sub(pane, None, pane);
    a.team.parent = Some(key(parent));
    a.status = status;
    a
}

#[test]
fn a_leads_blob_counts_the_agents_at_work_in_its_run_and_its_own_sub_agents() {
    let mut agents = vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        at_status(4, 2, Status::Working),
        sub_of(5, 3, Status::Working),
        at_status(6, 2, Status::Idle),
    ];
    let rows = built(agents.clone());
    assert_eq!(found(&rows, 1).blob, Some(3));
    assert_eq!(found(&rows, 1).badge, Badge::Idle);
    for pane in 2..=6 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
    assert!(rows.breathes);

    agents.extend([sub_of(7, 1, Status::Working), sub_of(8, 1, Status::Idle)]);
    assert_eq!(found(&built(agents), 1).blob, Some(4));
}

#[test]
fn a_run_with_no_stage_yet_counts_none_and_two_runs_add_up() {
    let rows = built(vec![agent(1, None), run(2, 1, Status::Working)]);
    assert_eq!(found(&rows, 1).blob, Some(0));

    let rows = built(vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        run(4, 1, Status::Working),
        at_status(5, 4, Status::Working),
        at_status(6, 4, Status::Working),
    ]);
    assert_eq!(found(&rows, 1).blob, Some(3));
}

#[test]
fn a_run_working_only_through_a_member_still_counts() {
    let rows = built(vec![agent(1, None), run(2, 1, Status::Idle), at_status(3, 2, Status::NeedsYou), at_status(4, 2, Status::Working)]);
    assert_eq!(found(&rows, 1).blob, Some(1));
}

/// Stages needing you hide that the runs work, so no badge says Working: the blob alone moves.
#[test]
fn a_blob_alone_keeps_the_pane_redrawing() {
    let mut agents = vec![
        agent(1, None),
        run(2, 1, Status::Idle),
        at_status(3, 2, Status::NeedsYou),
        run(4, 3, Status::Working),
        at_status(5, 4, Status::NeedsYou),
    ];
    let rows = built(agents.clone());
    assert_eq!(found(&rows, 1).blob, Some(0));
    assert!(rows.rows.iter().all(|r| r.badge != Badge::Working));
    assert!(rows.breathes);
    agents[3].status = Status::Idle;
    assert!(!built(agents).breathes, "with no run at work nothing moves");
}

#[test]
fn no_run_at_work_is_no_blob() {
    for (status, stage) in [(Status::Done, Status::Done), (Status::Done, Status::Idle), (Status::Idle, Status::Idle)] {
        let rows = built(vec![agent(1, None), run(2, 1, status), at_status(3, 2, stage)]);
        assert_eq!(found(&rows, 1).blob, None, "{status:?} {stage:?}");
    }
    let mut worker = helper(2, "one", None, 2);
    worker.status = Status::Working;
    for member in [worker, sub_of(2, 1, Status::Working)] {
        let rows = built(vec![agent(1, None), member]);
        assert_eq!(found(&rows, 1).blob, None);
    }
}

/// Between its stages, or with all of them waiting, a run goes on until its title says it ended.
#[test]
fn a_run_has_its_blob_until_its_title_says_it_ended() {
    for lead in Status::ALL {
        for stage in Status::ALL {
            let blob = |title: &str| {
                let titled = Agent { task: Some(title.to_string()), ..run(2, 1, Status::Idle) };
                let rows = built(vec![Agent { status: lead, ..agent(1, None) }, titled, at_status(3, 2, stage)]);
                found(&rows, 1).blob
            };
            let active = usize::from(stage == Status::Working);
            for title in ["6 building", "stage 1 of 2: build \u{2014} build started"] {
                assert_eq!(blob(title), Some(active), "{lead:?} {stage:?} {title}");
            }
            for title in ["2 merged \u{2014} \u{2713} finished. merge approved 1: build", "stage 1 of 2: build \u{2014} \u{2717} stopped: killed"] {
                assert_eq!(blob(title), None, "{lead:?} {stage:?} {title}");
            }
        }
    }
}

/// The blob of a lead whose run's title is `title`, its one stage at `stage`.
fn blob_titled(title: &str, stage: Status) -> Option<usize> {
    let titled = Agent { task: Some(title.to_string()), ..run(2, 1, Status::Idle) };
    found(&built(vec![agent(1, None), titled, at_status(3, 2, stage)]), 1).blob
}

/// A queue says "finished." once per batch: with another batch still open, the run goes on.
#[test]
fn a_finished_batch_beside_an_open_one_keeps_the_blob() {
    for counts in ["1 building \u{b7} 1 merged", "1 in review \u{b7} 1 merged", "1 merged \u{b7} 1 sent back", "2 building \u{b7} 1 failed"] {
        for event in ["\u{2713} finished. merge approved 1: build", "\u{2717} finished. merge approved 0: nothing; not approved: build"] {
            let title = format!("{counts} \u{2014} {event}");
            assert_eq!(blob_titled(&title, Status::Working), Some(1), "{title}");
            assert_eq!(blob_titled(&title, Status::Idle), Some(0), "{title}");
        }
    }
}

/// A queue with nothing open isn't going on, even when a late report took "finished."'s place.
#[test]
fn a_settled_queue_has_no_blob_whatever_its_event() {
    for title in ["1 merged \u{b7} 2 failed \u{2014} \u{2717} build: timed out", "3 merged \u{2014} \u{25b8} build is next", "1 failed"] {
        assert_eq!(blob_titled(title, Status::Idle), None, "{title}");
    }
}

/// A run that stopped on an error leaves its last counts in its title.
#[test]
fn a_stopped_run_has_no_blob_whatever_its_counts() {
    for counts in ["1 building", "1 in review \u{b7} 1 merged", "stage 1 of 2: build"] {
        let title = format!("{counts} \u{2014} \u{2717} stopped: no such agent");
        assert_eq!(blob_titled(&title, Status::Idle), None, "{title}");
    }
}

/// Through the whole pane, whatever the agents do from one poll to the next: the lead's blob moves
/// at every step while its run goes on and asks for the next one, and is gone once the run ended.
/// The run's title has any counts and any last event.
#[test]
fn a_blob_moves_at_every_step_of_a_run_whatever_the_statuses() {
    for seed in 1..=20_u64 {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) as usize % n
        };
        let (ctx, mut pane) = (reveal_ctx(), AgentsPane::new());
        let mut before: Option<Liquid> = None;
        for step in 0..60 {
            // Each count (the first three are open work) is there or not; with none, a stage title.
            let counts: Vec<usize> = (0..5).filter(|_| below(3) == 0).collect();
            let said = below(4);
            let ended = said == 0 || if counts.is_empty() { said == 1 } else { counts.iter().all(|&i| i > 2) };
            let words = ["building", "in review", "sent back", "merged", "failed"];
            let counts: Vec<String> = counts.iter().map(|&i| format!("{} {}", i + 1, words[i])).collect();
            let counts = if counts.is_empty() { "stage 1 of 2: build".to_string() } else { counts.join(" \u{b7} ") };
            let event =
                ["\u{2717} stopped: killed", "\u{2713} finished. merge approved 1: build", "\u{25b8} build is next", "\u{2717} build: late"][said];
            let title = format!("{counts} \u{2014} {event}");
            let mut status = || Status::ALL[below(4)];
            let mut agents = vec![Agent { status: status(), ..agent(1, None) }, Agent { task: Some(title.clone()), ..run(2, 1, status()) }];
            agents.extend((3..6).map(|pane| at_status(pane, 2, status())));
            let (_, delay) = frame_at(&ctx, &mut pane, &Agents::new(agents), 3600.0 + f64::from(step) * 0.1, true);
            let now = pane.view.blobs.get(key(1));
            assert_eq!(now.is_none(), ended, "seed {seed}, step {step}: {title}");
            if let (Some(was), Some(now)) = (before, now) {
                assert!(now.turned > was.turned, "seed {seed}, step {step}: the blob is still");
            }
            assert!(ended || delay.as_secs_f64() < 0.2, "seed {seed}, step {step}: no next frame for {delay:?}");
            before = now;
        }
    }
}

#[test]
fn a_helpers_run_puts_the_blob_on_the_helper() {
    let rows = built(vec![agent(1, None), helper(2, "one", None, 2), run(3, 2, Status::Working), at_status(4, 3, Status::Working)]);
    assert_eq!(found(&rows, 2).blob, Some(1));
    assert_eq!(found(&rows, 1).blob, None);
}

#[test]
fn nothing_inside_a_pipeline_has_a_blob() {
    // Stage 3 of an agent's run started run 4.
    let rows = built(vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        run(4, 3, Status::Working),
        at_status(5, 4, Status::Working),
    ]);
    assert!(found(&rows, 1).blob.is_some());
    for pane in 2..=5 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
    // The same under a run started from a shell.
    let rows =
        built(vec![pipeline(1, Status::Working), at_status(2, 1, Status::Working), run(3, 2, Status::Working), at_status(4, 3, Status::Working)]);
    for pane in 1..=4 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
}

/// The shapes `row` paints for `r` at `at` seconds, animated or not, with a blob that has run
/// that long with `active` agents at work, if any.
fn paint_at(r: &Row, active: Option<usize>, placed: &Placed, m: &Metrics, at: f64, animate: bool) -> Vec<Shape> {
    let ctx = reveal_ctx();
    let theme = Theme::from_config(&crate::config::Config::default());
    let viewing = Viewing::default();
    let mut out = None;
    for time in [at, at + 0.1] {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(time), ..Default::default() };
        out = Some(ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let f = Frame {
                    base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                    viewing: &viewing,
                    traffic: &Traffic::default(),
                    now: Instant::now(),
                    time,
                    pulse: time,
                    animate,
                };
                row(&f, ui.painter(), placed, r, m, &RowLook { liquid: active.map(|n| liquid(n, time)), ..Default::default() });
            });
        }));
    }
    out.unwrap().shapes.into_iter().map(|s| s.shape).collect()
}

/// `shapes` in drawing order, those in groups too.
fn flat(shapes: &[Shape]) -> Vec<&Shape> {
    shapes
        .iter()
        .flat_map(|s| match s {
            Shape::Vec(v) => flat(v),
            s => vec![s],
        })
        .collect()
}

fn inside(spot: Pos2, size: f32) -> Rect {
    Rect::from_center_size(spot, Vec2::splat(size))
}

/// The vertices (and their colors) of each mesh drawn within the badge `size` across centred on `spot`.
fn blobs(shapes: &[Shape], spot: Pos2, size: f32) -> Vec<Vec<(Pos2, Color32)>> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) if inside(spot, size).contains_rect(m.calc_bounds()) => Some(m.vertices.iter().map(|v| (v.pos, v.color)).collect()),
            _ => None,
        })
        .collect()
}

/// The circles centred on `spot`: radius and fill.
fn discs(shapes: &[Shape], spot: Pos2) -> Vec<(f32, Color32)> {
    let mut found = Vec::new();
    shapes.iter().for_each(|s| circles(s, &mut found));
    found.iter().filter(|c| (c.0 - spot).length() < 0.5).map(|c| (c.1, c.2)).collect()
}

/// A blob with `active` agents at work all along, `turned` into its motion.
fn liquid(active: usize, turned: f64) -> Liquid {
    let mut l = Liquid::new(active);
    l.turned = turned;
    l
}

/// The most the outline is off its radius, as a share of it, with `active` agents at work.
fn swing(active: usize) -> f32 {
    0.10 + 0.15 * (active.clamp(1, 8) - 1) as f32 / 7.0
}

#[test]
fn the_outline_morphs_and_stays_inside_its_backing() {
    let at = Pos2::new(50.0, 50.0);
    assert_ne!(outline(at, 4.5, &liquid(1, 1.0)), outline(at, 4.5, &liquid(1, 1.8)));
    for size in [14.0_f32, 12.0] {
        let r = size / 2.0 - 2.5;
        for active in [0, 1, 4, 8, 50] {
            for step in 0..=600 {
                let time = f64::from(step) * 0.1;
                let points = outline(at, r, &liquid(active, time));
                assert_eq!(points.len(), POINTS);
                for p in points {
                    let d = (p - at).length();
                    assert!((d - r).abs() <= swing(active) * r + 1e-3, "{size}, {active} at {time}: {d} is too far off {r}");
                    assert!(d <= size / 2.0 - 0.5, "{size}, {active} at {time}: {d} leaves the backing");
                }
                assert_eq!(outline(at, r, &liquid(50, time)), outline(at, r, &liquid(8, time)));
                assert_eq!(outline(at, r, &liquid(0, time)), outline(at, r, &liquid(1, time)));
            }
        }
    }
}

#[test]
fn more_agents_at_work_make_it_livelier() {
    let (at, r) = (Pos2::new(50.0, 50.0), 4.5_f32);
    // The furthest a point gets in a quarter of a second, and the furthest off `r`.
    let measure = |active| {
        let (mut moved, mut off) = (0.0_f32, 0.0_f32);
        for step in 0..=600 {
            let time = f64::from(step) * 0.1;
            let at_time = |turned| outline(at, r, &liquid(active, turned));
            let (now, then) = (at_time(time), at_time(time + 0.25));
            for (a, b) in now.iter().zip(then) {
                moved = moved.max((*a - b).length());
                off = off.max(((*a - at).length() - r).abs());
            }
        }
        (moved, off)
    };
    let (one, four, eight) = (measure(1), measure(4), measure(8));
    assert!(four.0 > one.0 && eight.0 > four.0, "speed: {one:?} {four:?} {eight:?}");
    assert!(four.1 > one.1 && eight.1 > four.1, "reach: {one:?} {four:?} {eight:?}");
}

#[test]
fn the_blob_takes_the_agents_color_and_moves() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0)] {
        for badge in [Badge::Idle, Badge::Working, Badge::Done, Badge::NeedsYou, Badge::InReview, Badge::Failed, Badge::Queued] {
            let r = bare(agent(1, None), kind, badge);
            let (first, later) = (paint_at(&r, Some(2), &at, &m, 1.0, true), paint_at(&r, Some(2), &at, &m, 1.8, true));
            let (a, b) = (blobs(&first, spot, size), blobs(&later, spot, size));
            assert_eq!(a.first().map(|v| v[0].1), Some(badge_color(badge).to_opaque()), "{kind:?} {badge:?}");
            assert_ne!(a, b, "{kind:?} {badge:?}: the blob is still");
            for (v, _) in a.iter().chain(&b).flatten() {
                assert!((*v - spot).length() <= size / 2.0, "{kind:?} {badge:?}: {v:?} leaves the backing at {spot:?}");
            }
            assert_eq!(discs(&first, spot), [(size / 2.0, BADGE_RING)], "{kind:?} {badge:?}");
        }
    }
}

#[test]
fn a_done_or_failed_blob_keeps_its_glyph_on_top() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (badge, has_glyph) in [(Badge::Done, true), (Badge::Failed, true), (Badge::Idle, false)] {
        let shapes = paint_at(&bare(agent(1, None), RowKind::Agent, badge), Some(1), &at, &m, 1.0, true);
        let shapes = flat(&shapes);
        let within = |s: &Shape| inside(spot, 14.0).contains_rect(s.visual_bounding_rect());
        let mesh = shapes.iter().rposition(|s| matches!(s, Shape::Mesh(_)) && within(s)).expect("a blob");
        let lines: Vec<usize> =
            (0..shapes.len()).filter(|&i| matches!(shapes[i], Shape::LineSegment { .. } | Shape::Path(_)) && within(shapes[i])).collect();
        assert_eq!(!lines.is_empty(), has_glyph, "{badge:?}: {lines:?}");
        assert!(lines.iter().all(|&i| i > mesh), "{badge:?}: the glyph is under the blob");
    }
}

#[test]
fn a_working_pipelines_badge_is_the_plain_breathing_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Pipeline, 14.0), (RowKind::Sub, 12.0)] {
        let r = bare(pipeline(1, Status::Working), kind, Badge::Working);
        let fill = |time| {
            let shapes = paint_at(&r, None, &at, &m, time, true);
            assert!(blobs(&shapes, spot, size).is_empty(), "{kind:?}");
            let found = discs(&shapes, spot);
            found.iter().find(|c| (c.0 - (size / 2.0 - 2.5)).abs() < 0.01).map(|c| c.1).unwrap_or_else(|| panic!("{kind:?}: {found:?}"))
        };
        assert_ne!(fill(1.0), fill(1.8), "{kind:?}: it doesn't breathe");
    }
}

#[test]
fn a_working_agent_with_no_run_keeps_its_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0)] {
        let shapes = paint_at(&bare(agent(1, None), kind, Badge::Working), None, &at, &m, 1.0, true);
        assert!(blobs(&shapes, spot, size).is_empty(), "{kind:?}");
        let found = discs(&shapes, spot);
        assert!(found.iter().any(|c| (c.0 - (size / 2.0 - 2.5)).abs() < 0.01), "{kind:?}: {found:?}");
    }
}

#[test]
fn with_animations_off_the_blob_is_a_still_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for badge in [Badge::Working, Badge::Done] {
        let r = bare(agent(1, None), RowKind::Agent, badge);
        for time in [1.0, 1.8] {
            let shapes = paint_at(&r, Some(5), &at, &m, time, false);
            assert!(blobs(&shapes, spot, 14.0).is_empty(), "{badge:?} at {time}");
            let found = discs(&shapes, spot);
            assert!(found.contains(&(14.0 / 2.0 - 2.5, badge_color(badge))), "{badge:?} at {time}: {found:?}");
        }
    }
}

/// An idle lead whose run has `active` stages at work.
fn lead_with(active: usize) -> Vec<Agent> {
    let mut agents = vec![agent(1, None), run(2, 1, Status::Working)];
    agents.extend((0..active as u64).map(|i| at_status(3 + i, 2, Status::Working)));
    agents
}

/// The furthest any point of the lead's blob goes in one step, over `counts`: each a count of
/// agents at work and how many steps it lasts. An hour in, from a blob that has run a while.
fn furthest_step(counts: &[(usize, usize)]) -> f32 {
    let mut blobs = Blobs::default();
    let mut last: Option<[Pos2; POINTS]> = None;
    let (mut step, mut furthest) = (3600 * 12, 0.0_f32);
    for &(active, steps) in counts {
        let rows = built(lead_with(active));
        for _ in 0..steps {
            step += 1;
            blobs.update(&rows, f64::from(step) * STEP, true, |_| false);
            let now = outline(Pos2::ZERO, 4.5, &blobs.get(key(1)).expect("a blob"));
            if let Some(was) = last.replace(now) {
                furthest = was.iter().zip(now).map(|(a, b)| (*a - b).length()).fold(furthest, f32::max);
            }
        }
    }
    furthest
}

#[test]
fn a_new_count_changes_the_blob_without_a_jump() {
    for (from, to) in [(1, 2), (2, 1), (3, 4), (4, 3), (7, 8), (8, 7), (1, 8), (8, 1)] {
        let steady = furthest_step(&[(from, 2000)]).max(furthest_step(&[(to, 2000)]));
        // The change at many places in the motion, each held until it has settled or not.
        let mut counts = Vec::new();
        for i in 0..60 {
            counts.extend([(from, 5 + i), (to, 5 + 2 * i)]);
        }
        let changing = furthest_step(&counts);
        assert!(changing <= 1.25 * steady, "{from} to {to}: {changing} in a step, {steady} when steady");
    }
}

#[test]
fn a_blob_settles_at_its_new_count() {
    let mut blobs = Blobs::default();
    let (calm, busy) = (built(lead_with(1)), built(lead_with(8)));
    blobs.update(&calm, 10.0, true, |_| false);
    assert_eq!(blobs.get(key(1)), Some(Liquid::new(1)));
    let mut time = 10.0;
    let mut on = |rows: &Rows, steps: usize| {
        let was = blobs.get(key(1)).unwrap().turned;
        for _ in 0..steps {
            time += STEP;
            blobs.update(rows, time, true, |_| false);
        }
        let l = blobs.get(key(1)).unwrap();
        (l, (l.turned - was) / (steps as f64 * STEP))
    };
    let (_, speed) = on(&calm, 24);
    assert!((speed - 1.0).abs() < 1e-6, "{speed}");
    let (first, _) = on(&busy, 1);
    assert!(first.lively > 0.0 && first.lively < 0.3 && first.ripple < 0.3, "it eases in: {first:?}");
    let (l, _) = on(&busy, 120);
    assert!(l.lively > 0.99 && l.ripple > 0.99, "{l:?}");
    let (_, speed) = on(&busy, 24);
    assert!((speed - 2.0).abs() < 0.01, "{speed}");
}

#[test]
fn a_blob_is_kept_while_its_row_is_drawn_and_no_longer() {
    let mut blobs = Blobs::default();
    let there = built(lead_with(2));
    let gone = built(vec![agent(9, None)]);
    blobs.update(&there, 1.0, true, |_| true);
    assert!(blobs.get(key(1)).is_some() && blobs.get(key(2)).is_none(), "only the agent has one");
    blobs.update(&gone, 1.1, true, |_| true);
    assert!(blobs.get(key(1)).is_some(), "it fades out with its row");
    blobs.update(&gone, 1.2, true, |_| false);
    assert!(blobs.get(key(1)).is_none());
    // Its run is over but the row is there: the plain badge at once.
    blobs.update(&there, 1.3, true, |_| true);
    blobs.update(&built(vec![agent(1, None), run(2, 1, Status::Idle)]), 1.4, true, |_| true);
    assert!(blobs.get(key(1)).is_none());
}

/// Through the whole pane: the blob moves with the pulse, stands still while the window isn't
/// focused, and goes on from there; with animations off it never moves.
#[test]
fn the_panes_blob_stands_still_with_the_pulse() {
    let ctx = reveal_ctx();
    let (agents, mut pane) = (Agents::new(lead_with(2)), AgentsPane::new());
    let mut frame = |time: f64, focused: bool| {
        frame_at(&ctx, &mut pane, &agents, time, focused);
        pane.view.blobs.get(key(1)).expect("a blob")
    };
    let first = frame(3600.0, true);
    let moved = frame(3600.5, true);
    assert!(moved.turned > first.turned);
    assert_eq!(frame(3601.0, false), moved);
    assert_eq!(frame(3700.0, false), moved);
    let back = frame(3700.1, true);
    assert!(back.turned > moved.turned && back.turned - moved.turned < 0.6, "it goes on from where it was: {moved:?} {back:?}");

    let mut blobs = Blobs::default();
    let rows = built(lead_with(2));
    blobs.update(&rows, 1.0, false, |_| false);
    blobs.update(&rows, 1.1, false, |_| false);
    assert_eq!(blobs.get(key(1)), Some(Liquid::new(2)));
}

/// The lines of a done or failed blob's glyph are within what the edge dips in to at its liveliest.
#[test]
fn a_blobs_glyph_never_reaches_its_edge() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Agent, 14.0_f32), (RowKind::Sub, 12.0)] {
        let edge = 0.75 * (size / 2.0 - 2.5);
        for badge in [Badge::Done, Badge::Failed] {
            let shapes = paint_at(&bare(agent(1, None), kind, badge), Some(8), &at, &m, 1.0, true);
            let mut reached = 0.0_f32;
            for s in flat(&shapes) {
                let points = match s {
                    Shape::LineSegment { points, .. } => points.to_vec(),
                    Shape::Path(path) => path.points.clone(),
                    _ => continue,
                };
                if points.iter().all(|p| inside(spot, size).contains(*p)) {
                    reached = points.iter().map(|p| (*p - spot).length()).fold(reached, f32::max);
                }
            }
            assert!(reached > 0.0, "{kind:?} {badge:?}: no glyph");
            assert!(reached <= edge, "{kind:?} {badge:?}: its glyph is {reached} out, the edge can be {edge}");
        }
    }
}
