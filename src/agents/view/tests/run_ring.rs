//! The ring round an agent's badge: how the runs it started stand.

use super::paint::{bare, circles, paint_row_at, placed};
use super::*;
use crate::agents::view::layout::Metrics;
use crate::agents::view::paint::{BADGE_RING, RowLook, badge_at, badge_color};
use crate::agents::view::rows::{Badge, Row, RowKind};
use crate::ui::theme::white_alpha;
use egui::Shape;
use egui::epaint::CircleShape;

fn rows(agents: Vec<Agent>) -> Rows {
    Rows::new(&Agents::new(agents), &Library::new())
}

fn row(rows: &Rows, pane: u64) -> &Row {
    &rows.rows[rows.find(key(pane)).unwrap()]
}

/// The badge and ring of the row of `pane`.
fn look(rows: &Rows, pane: u64) -> (Badge, Option<Badge>) {
    let r = row(rows, pane);
    (r.badge, r.run_ring)
}

fn with(pane: u64, parent: u64, status: Status) -> Agent {
    Agent { status, ..agent(pane, Some(parent)) }
}

/// A run `pane` that `parent` started, saying how it stands (`title`).
fn run_of(pane: u64, parent: u64, status: Status, title: Option<&str>) -> Agent {
    let mut a = pipeline(pane, status);
    a.task = title.map(Into::into);
    a.team.parent = Some(key(parent));
    a
}

const APPROVED: &str = "1 merged \u{2014} \u{2713} finished. merge approved 1: build (PR 27)";
const NOT_APPROVED: &str = "1 failed \u{2014} \u{2717} finished. merge approved 0: nothing; not approved: build";
const STOPPED: &str = "stage 2 of 3: build \u{2014} \u{2717} stopped: build failed";

#[test]
fn an_idle_agent_with_a_working_stage_has_a_working_ring() {
    let r = rows(vec![agent(1, None), run_of(2, 1, Status::Idle, None), with(3, 2, Status::Working)]);
    assert_eq!(look(&r, 1), (Badge::Idle, Some(Badge::Working)));
    assert!(r.breathes);
    // The agent itself isn't working: only the stage is counted.
    assert_eq!(row(&r, 1).agent.status, Status::Idle);
    assert_eq!(r.counts, [(Badge::Working, "1 working".to_string())]);
}

#[test]
fn a_stage_needing_you_turns_the_centre_orange() {
    let run = || run_of(2, 1, Status::Idle, None);
    let r = rows(vec![agent(1, None), run(), with(3, 2, Status::NeedsYou)]);
    assert_eq!(look(&r, 1), (Badge::NeedsYou, None));
    let r = rows(vec![agent(1, None), run(), with(3, 2, Status::NeedsYou), with(4, 2, Status::Working)]);
    assert_eq!(look(&r, 1), (Badge::NeedsYou, Some(Badge::Working)));
}

#[test]
fn the_agents_own_status_and_its_runs_are_shown_together() {
    let lead = |status| Agent { status, ..agent(1, None) };
    let run = || run_of(2, 1, Status::Working, None);
    let r = rows(vec![lead(Status::Working), run(), with(3, 2, Status::NeedsYou)]);
    assert_eq!(look(&r, 1).0, Badge::NeedsYou);
    let r = rows(vec![lead(Status::NeedsYou), run()]);
    assert_eq!(look(&r, 1), (Badge::NeedsYou, Some(Badge::Working)));
    let r = rows(vec![lead(Status::Working), run()]);
    assert_eq!(look(&r, 1), (Badge::Working, Some(Badge::Working)));
}

#[test]
fn a_run_in_review_has_a_purple_ring() {
    let r = rows(vec![agent(1, None), run_of(2, 1, Status::Idle, Some("1 in review")), with(3, 2, Status::Idle)]);
    assert_eq!(look(&r, 1), (Badge::Idle, Some(Badge::InReview)));
}

#[test]
fn a_finished_run_rings_until_it_is_seen() {
    for (title, ring) in [(APPROVED, Badge::Done), (NOT_APPROVED, Badge::Failed), (STOPPED, Badge::Failed)] {
        let r = rows(vec![agent(1, None), run_of(2, 1, Status::Done, Some(title))]);
        assert_eq!(look(&r, 1), (Badge::Idle, Some(ring)), "{title}");
        let r = rows(vec![agent(1, None), run_of(2, 1, Status::Idle, Some(title))]);
        assert_eq!(look(&r, 1), (Badge::Idle, None), "{title}");
    }
}

/// A run that stopped part way is Done by its finished stage: its ring and its own row are
/// both red, and the row still says why it stopped.
#[test]
fn a_run_that_stopped_is_red_on_its_agent_and_its_own_row() {
    let r = rows(vec![agent(1, None), run_of(2, 1, Status::Idle, Some(STOPPED)), with(3, 2, Status::Done)]);
    assert_eq!(look(&r, 1), (Badge::Idle, Some(Badge::Failed)));
    assert_eq!(look(&r, 2), (Badge::Failed, None));
    assert_eq!(row(&r, 2).task.as_deref(), Some("\u{2717} stopped: build failed"));
}

#[test]
fn of_several_runs_the_most_pressing_rings() {
    let done = |pane, title| run_of(pane, 1, Status::Done, Some(title));
    let r = rows(vec![agent(1, None), done(2, APPROVED), run_of(3, 1, Status::Working, None)]);
    assert_eq!(look(&r, 1).1, Some(Badge::Working));
    for (a, b) in [(APPROVED, NOT_APPROVED), (NOT_APPROVED, APPROVED)] {
        let r = rows(vec![agent(1, None), done(2, a), done(3, b)]);
        assert_eq!(look(&r, 1).1, Some(Badge::Failed));
    }
}

#[test]
fn an_agent_without_a_run_looks_as_ever() {
    let r = rows(vec![agent(1, None)]);
    assert_eq!(look(&r, 1), (Badge::Idle, None));
    let r = rows(vec![agent(1, None), with(2, 1, Status::Working)]);
    assert_eq!(row(&r, 1).run_ring, None);
    assert_eq!(row(&r, 2).run_ring, None);
    // The team's status, its helper's work, as ever.
    assert_eq!(row(&r, 1).badge, Badge::Working);
}

#[test]
fn a_helpers_run_rings_the_helper_not_its_lead() {
    let r = rows(vec![agent(1, None), helper(3, "h", None, 3), run_of(2, 3, Status::Working, None), with(4, 2, Status::Working)]);
    assert_eq!(look(&r, 3).1, Some(Badge::Working));
    assert_eq!(look(&r, 1).1, None);
}

#[test]
fn pipelines_and_what_is_under_them_are_unchanged() {
    // An agent's run, its stage, a run that stage started and that run's stage.
    let r = rows(vec![
        agent(1, None),
        run_of(2, 1, Status::Idle, None),
        with(3, 2, Status::Idle),
        run_of(4, 3, Status::Working, None),
        with(5, 4, Status::NeedsYou),
    ]);
    for pane in [2, 3, 4, 5] {
        assert_eq!(row(&r, pane).run_ring, None, "{pane}");
    }
    assert_eq!(row(&r, 3).badge, Badge::Idle);
    assert_eq!(row(&r, 5).badge, Badge::NeedsYou);
    // A run from a shell, whose stage started a run.
    let r = rows(vec![pipeline(1, Status::Idle), with(2, 1, Status::Idle), run_of(3, 2, Status::Working, None), with(4, 3, Status::Working)]);
    for pane in [1, 2, 3, 4] {
        assert_eq!(row(&r, pane).run_ring, None, "{pane}");
    }
    assert_eq!(row(&r, 2).badge, Badge::Idle);
}

const SIZES: [(RowKind, f32); 2] = [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0)];

/// The circles on the badge of a row with `badge` and `ring`, painted `at` seconds.
fn painted(kind: RowKind, badge: Badge, ring: Option<Badge>, at: f64) -> (Pos2, Vec<CircleShape>) {
    let m = Metrics::WIDE;
    let place = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(place.avatar);
    let r = Row { run_ring: ring, ..bare(agent(1, None), kind, badge) };
    let (_, _, shapes) = paint_row_at(&r, &place, &m, &RowLook::default(), &Viewing::default(), at);
    fn walk(s: &Shape, spot: Pos2, out: &mut Vec<CircleShape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, spot, out)),
            Shape::Circle(c) if (c.center - spot).length() < 0.5 => out.push(*c),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(s, spot, &mut out));
    (spot, out)
}

/// The run's ring among `circles`, and the disc in it.
fn ring_and_centre(circles: &[CircleShape]) -> (CircleShape, CircleShape) {
    let [back, ring, centre] = circles else { panic!("a back, a ring and a centre: {circles:?}") };
    assert_eq!(back.fill, BADGE_RING);
    (*ring, *centre)
}

/// A working badge's opacity in a frame of `paint_row_at(.., at)`, the last of which is 0.1 on.
fn breath(at: f64) -> f32 {
    0.675 + 0.325 * (std::f64::consts::TAU * (at + 0.1) / 2.4).cos() as f32
}

#[test]
fn a_working_ring_breathes_round_a_still_centre() {
    for (kind, size) in SIZES {
        let at = |time| ring_and_centre(&painted(kind, Badge::Idle, Some(Badge::Working), time).1);
        let ((ring, centre), (later, later_centre)) = (at(0.0), at(1.2));
        assert_eq!(ring.stroke.color, badge_color(Badge::Working).gamma_multiply(breath(0.0)));
        assert_eq!(later.stroke.color, badge_color(Badge::Working).gamma_multiply(breath(1.2)));
        assert_ne!(ring.stroke.color, later.stroke.color);
        assert_eq!((centre.fill, later_centre.fill), (white_alpha(102), white_alpha(102)));
        assert!((ring.radius + ring.stroke.width / 2.0 - size / 2.0).abs() < 0.01, "{ring:?}");
    }
}

#[test]
fn a_green_centre_stays_apart_from_a_green_ring() {
    for (kind, _) in SIZES {
        let (ring, centre) = ring_and_centre(&painted(kind, Badge::Working, Some(Badge::Working), 0.0).1);
        let green = badge_color(Badge::Working).gamma_multiply(breath(0.0));
        assert_eq!((ring.stroke.color, centre.fill), (green, green));
        assert!(ring.radius - ring.stroke.width / 2.0 - centre.radius >= 0.9, "{ring:?} {centre:?}");
    }
}

#[test]
fn other_rings_are_still() {
    for (kind, _) in SIZES {
        for status in [Badge::Done, Badge::Failed, Badge::InReview] {
            for time in [0.0, 1.2] {
                let (ring, _) = ring_and_centre(&painted(kind, Badge::Idle, Some(status), time).1);
                assert_eq!(ring.stroke.color, badge_color(status), "{kind:?} {status:?}");
            }
        }
    }
}

#[test]
fn without_a_run_the_badge_is_drawn_as_before() {
    let clear = Color32::TRANSPARENT;
    for (kind, size) in SIZES {
        for badge in [Badge::Working, Badge::NeedsYou, Badge::InReview, Badge::Done, Badge::Failed, Badge::Queued, Badge::Idle] {
            let (spot, found) = painted(kind, badge, None, 0.0);
            let inner = size / 2.0 - 2.5;
            let centre = match badge {
                Badge::Working => (inner, badge_color(badge).gamma_multiply(breath(0.0)), clear),
                Badge::Idle => (inner, white_alpha(102), clear),
                Badge::Queued => (inner - 0.7, clear, white_alpha(128)),
                _ => (inner, badge_color(badge), clear),
            };
            let mut all = Vec::new();
            found.iter().for_each(|c| circles(&Shape::Circle(*c), &mut all));
            assert_eq!(all, [(spot, size / 2.0, BADGE_RING, clear), (spot, centre.0, centre.1, centre.2)], "{kind:?} {badge:?}");
        }
    }
}

/// A frame of `pane` as [`frame`] paints it, returning every circle drawn.
fn circles_of(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) -> Vec<(Pos2, f32, Color32, Color32)> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
    let input = egui::RawInput { screen_rect, time: Some(*time), ..Default::default() };
    let library = Library::new();
    let out = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            let viewing = &Viewing::default();
            let args = PaintArgs {
                pane: 1,
                focused: true,
                c: &theme,
                agents,
                notes: &[],
                viewing,
                project_notes: &library,
                open_note: None,
                traffic: &Traffic::default(),
            };
            pane.paint(ui, ui.painter(), rect, args);
        });
    });
    let mut found = Vec::new();
    out.shapes.iter().for_each(|s| circles(&s.shape, &mut found));
    found
}

/// The circles of the top badge (the lead's), relative to its centre.
fn lead_badge(found: &[(Pos2, f32, Color32, Color32)]) -> Vec<(f32, Color32, Color32)> {
    let top = found.iter().filter(|c| c.2 == BADGE_RING).min_by(|a, b| a.0.y.total_cmp(&b.0.y)).expect("a badge").0;
    found.iter().filter(|c| (c.0 - top).length() < 0.5).map(|c| (c.1, c.2, c.3)).collect()
}

#[test]
fn the_badge_is_the_same_open_and_collapsed() {
    let ctx = reveal_ctx();
    let list = Agents::new(vec![agent(1, None), run_of(2, 1, Status::Idle, None), with(3, 2, Status::Working)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let mut capture = |pane: &mut AgentsPane, at: f64| {
        for _ in 0..24 {
            circles_of(&ctx, pane, &list, &mut time);
        }
        time = at - 0.05;
        lead_badge(&circles_of(&ctx, pane, &list, &mut time))
    };
    // Twelve seconds apart, whole breaths and whole steps of the pulse: the same pulse.
    let collapsed = capture(&mut pane, 5.04);
    pane.toggle_team(key(1));
    let open = capture(&mut pane, 17.04);
    assert_eq!(collapsed.len(), 3, "{collapsed:?}");
    assert_eq!(collapsed, open);
}
