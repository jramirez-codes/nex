//! Rows, badges and step bars as painted.

use super::*;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::{
    BADGE_RING, BLUE, CardLook, GREEN, ORANGE, PURPLE, RowHits, RowLook, badge_at, badge_color, card_border, label_rooms, row, run_phase, step_bar,
};
use crate::agents::view::rows::{Badge, Meta, Row, RowKind, StepGroup};
use crate::ui::theme::ACCENT;
use egui::Shape;

/// A row of `kind` for `agent`, with nothing else on it.
pub(super) fn bare(agent: Agent, kind: RowKind, badge: Badge) -> Row {
    Row {
        agent: Arc::new(agent),
        kind,
        team: 0,
        parent: None,
        level: 0,
        linked: false,
        last: false,
        badge,
        blob: None,
        name: "Nova".into(),
        task: None,
        meta: Vec::new(),
        steps: Vec::new(),
        note: None,
    }
}

pub(super) fn placed(m: &Metrics, width: f32, h: f32) -> Placed {
    let rect = Rect::from_min_size(Pos2::new(10.0, 40.0), Vec2::new(width, h));
    let avatar = Rect::from_min_size(rect.min + Vec2::new(m.pad, 10.0), Vec2::splat(m.avatar));
    Placed { row: 0, rect, level: 0, avatar, text_x: avatar.right() + m.gap, last: false }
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
    let (hits, found, _) = paint_row_shapes(r, placed, m, look, viewing);
    (hits, found)
}

/// [`paint_row`], with every shape it drew.
fn paint_row_shapes(r: &Row, placed: &Placed, m: &Metrics, look: &RowLook, viewing: &Viewing) -> (RowHits, Vec<(String, Color32)>, Vec<Shape>) {
    paint_row_at(r, placed, m, look, viewing, 0.0)
}

/// [`paint_row_shapes`], its frames `at` seconds on.
fn paint_row_at(r: &Row, placed: &Placed, m: &Metrics, look: &RowLook, viewing: &Viewing, at: f64) -> (RowHits, Vec<(String, Color32)>, Vec<Shape>) {
    let ctx = reveal_ctx();
    let theme = Theme::from_config(&crate::config::Config::default());
    let mut result = None;
    let mut out = None;
    for time in [at, at + 0.1] {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(time), ..Default::default() };
        out = Some(ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let f = Frame {
                    base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                    viewing,
                    traffic: &Traffic::default(),
                    now: Instant::now(),
                    time,
                    pulse: time,
                    animate: true,
                };
                result = Some(row(&f, ui.painter(), placed, r, m, look));
            });
        }));
    }
    let shapes: Vec<Shape> = out.unwrap().shapes.into_iter().map(|s| s.shape).collect();
    let mut found = Vec::new();
    for s in &shapes {
        texts(s, &mut found);
    }
    (result.unwrap(), found, shapes)
}

fn color_of(found: &[(String, Color32)], text: &str) -> Option<Color32> {
    found.iter().find(|(t, _)| t == text).map(|(_, c)| *c)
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
fn a_note_row_shows_no_age() {
    use crate::agents::view::rows::{NoteItem, NoteRow};
    let m = Metrics::WIDE;
    let two_days = std::time::Duration::from_secs(2 * 24 * 3600);
    let edited_at = (std::time::SystemTime::now() - two_days).duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let mut r = bare(agent(1, None), RowKind::Note, Badge::Idle);
    r.name = "Release checklist".into();
    r.note = Some(NoteRow {
        key: AgentKey::Note(7),
        folder: crate::project_notes::Folder::local("/home/user/project".into()),
        item: NoteItem::Note {
            file: "checklist.md".into(),
            edited_at,
            identity: crate::project_notes::store::Identity { started_at: edited_at, started_by: None },
        },
    });
    let (_, texts) = paint_row(&r, &placed(&m, 400.0, m.sub_h), &m, &RowLook::default(), &Viewing::default());
    let texts: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(texts.contains(&"Release checklist"), "{texts:?}");
    assert!(!texts.contains(&"2d"), "no age: {texts:?}");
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

/// Every circle drawn: centre, radius, fill and stroke color.
pub(super) fn circles(s: &Shape, out: &mut Vec<(Pos2, f32, Color32, Color32)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| circles(s, out)),
        Shape::Circle(c) => out.push((c.center, c.radius, c.fill, c.stroke.color)),
        _ => {}
    }
}

/// Every kind of badge, on a card, a member's row and a pipeline's tile, with glass on the
/// row and without: the same ring in the card's color, as big and at the same corner, with
/// the kind's disc (or a queued one's hollow) inside it.
#[test]
fn every_badge_kind_draws_the_ring() {
    let kinds = [Badge::Working, Badge::NeedsYou, Badge::InReview, Badge::Done, Badge::Failed, Badge::Queued, Badge::Idle];
    for (row_kind, size) in [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0), (RowKind::Pipeline, 14.0)] {
        let m = Metrics::WIDE;
        let at = placed(&m, 400.0, m.agent_h);
        let spot = badge_at(at.avatar);
        for look in [RowLook::default(), RowLook { selected: true, seen: 1.0, primary: 1.0, focused: true, ..Default::default() }] {
            for kind in kinds {
                let agent = if row_kind == RowKind::Pipeline { pipeline(1, Status::Working) } else { agent(1, None) };
                let r = bare(agent, row_kind, kind);
                let (_, _, shapes) = paint_row_shapes(&r, &at, &m, &look, &Viewing::default());
                let mut found = Vec::new();
                shapes.iter().for_each(|s| circles(s, &mut found));
                let here: Vec<_> = found.iter().filter(|c| (c.0 - spot).length() < 0.5).collect();
                assert!(
                    here.iter().any(|c| c.2 == BADGE_RING && (c.1 - size / 2.0).abs() < 0.01),
                    "{row_kind:?} {kind:?}: no ring {size} across at {spot:?}: {here:?}"
                );
                let inner = here.iter().any(|c| c.1 < size / 2.0 - 1.0 && (c.2 != Color32::TRANSPARENT || c.3 != Color32::TRANSPARENT));
                // A working pipeline has no inner circle: its blob is tested in `blob`.
                if !(row_kind == RowKind::Pipeline && kind == Badge::Working) {
                    assert!(inner, "{row_kind:?} {kind:?}: nothing inside the ring: {here:?}");
                }
            }
        }
    }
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

/// A card's border is a white hairline, brighter under the pointer, never the accent. The
/// glass that marks a card is the accent, tinted as strongly as it's asked to be, and its
/// fallback a translucent accent fill as strong.
#[test]
fn a_cards_border_is_never_the_accent_and_the_glass_is_tinted_by_strength() {
    use crate::agents::view::paint::{GLASS_FAINT, GLASS_FULL, GLASS_PRESSED, glass_fill};
    use crate::ui::surfaces::glass::agents_highlight;
    let plain = card_border(&CardLook::default());
    let hovered = card_border(&CardLook { hover: 1.0 });
    assert!(hovered.0.a() > plain.0.a());
    for (c, _) in [plain, hovered] {
        assert!(c.r() == c.g() && c.g() == c.b(), "white, not the accent: {c:?}");
    }
    let tint = |s: f32| agents_highlight(ACCENT, s).tint;
    assert!(tint(GLASS_FULL).a() > 0 && tint(GLASS_FULL).b() > tint(GLASS_FULL).r());
    assert!(tint(GLASS_FAINT).a() < tint(GLASS_FULL).a() && tint(GLASS_FULL).a() < tint(GLASS_PRESSED).a());
    let fill = glass_fill(ACCENT, GLASS_FULL);
    assert!(fill.a() > 0 && fill.a() < 255 && fill.b() > fill.r(), "{fill:?}");
    assert!(glass_fill(ACCENT, GLASS_FAINT).a() < fill.a());
}

/// Every agent's avatar is a rounded square, as on main (a pipeline's as ever), corners a
/// quarter of its side, not a circle; its status badge on its top-left corner.
#[test]
fn avatars_are_rounded_square_tiles_with_the_badge_on_a_corner() {
    for (kind, size) in [(RowKind::Agent, Metrics::WIDE.avatar), (RowKind::Sub, Metrics::WIDE.sub_avatar), (RowKind::Pipeline, Metrics::WIDE.avatar)]
    {
        let m = Metrics::WIDE;
        let r = bare(agent(1, None), kind, Badge::Working);
        let mut at = placed(&m, 500.0, m.agent_h);
        at.avatar = Rect::from_min_size(at.avatar.min, Vec2::splat(size));
        let (_, _, shapes) = paint_row_shapes(&r, &at, &m, &RowLook::default(), &Viewing::default());
        fn rects(s: &Shape, out: &mut Vec<(Rect, u8)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| rects(s, out)),
                Shape::Rect(r) => out.push((r.rect, r.corner_radius.nw)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        shapes.iter().for_each(|s| rects(s, &mut found));
        let tile = found.iter().find(|(r, _)| *r == at.avatar).unwrap_or_else(|| panic!("{kind:?}: no tile at {:?}", at.avatar));
        assert_eq!(tile.1, crate::ui::icons::tile::tile_radius(at.avatar), "{kind:?}: a rounded square's corners");
        assert!((tile.1 as f32) < size / 2.0 - 1.0, "{kind:?}: not a circle");
        let badge = crate::agents::view::paint::badge_at(at.avatar);
        assert!(badge.x < at.avatar.left() + 6.0 && badge.y < at.avatar.top() + 6.0, "{kind:?}: on its top-left corner: {badge:?}");
    }
}

/// The shapes drawn inside a row's avatar (its tile and what's on it), as text.
fn tile_shapes(r: &Row, at: &Placed, m: &Metrics, time: f64) -> Vec<String> {
    let (_, _, shapes) = paint_row_at(r, at, m, &RowLook::default(), &Viewing::default(), time);
    fn walk(s: &Shape, inside: Rect, out: &mut Vec<String>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, inside, out)),
            Shape::Circle(c) if inside.contains(c.center) => out.push(format!("{c:?}")),
            Shape::LineSegment { points, stroke } if inside.contains(points[0]) => out.push(format!("{points:?} {stroke:?}")),
            // The pipeline glyph's blocks (the tile's own rects reach past `inside`).
            Shape::Rect(r) if inside.contains_rect(r.rect) => out.push(format!("{r:?}")),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(s, at.avatar.shrink(2.0), &mut out));
    out
}

/// A pipeline's tile, a top-level run's or one nested under the agent that started it, is
/// drawn moving while its run works (its glyph differs from moment to moment), and still
/// otherwise.
#[test]
fn a_running_pipelines_tile_is_drawn_moving_top_level_or_nested() {
    let m = Metrics::WIDE;
    for (kind, size) in [(RowKind::Pipeline, m.avatar), (RowKind::Sub, m.sub_avatar)] {
        let mut r = bare(pipeline(1, Status::Working), kind, Badge::Working);
        let mut at = placed(&m, 500.0, m.agent_h);
        at.avatar = Rect::from_min_size(at.avatar.min, Vec2::splat(size));
        let (a, b) = (tile_shapes(&r, &at, &m, 0.3), tile_shapes(&r, &at, &m, 1.1));
        assert!(!a.is_empty());
        assert_ne!(a, b, "{kind:?}: a working run's tile moves");
        r.badge = Badge::Done;
        assert_eq!(tile_shapes(&r, &at, &m, 0.3), tile_shapes(&r, &at, &m, 1.1), "{kind:?}: a finished run's is still");
    }
}

/// An asleep Claude agent's tile (its title gone, so no mark from it) keeps Claude's ✳, dimmed
/// with its row, not a letter C.
#[test]
fn an_asleep_agents_tile_keeps_its_clis_glyph_dimmed() {
    let m = Metrics::WIDE;
    let at = placed(&m, 500.0, m.agent_h);
    let glyph = |asleep: bool| {
        let mut a = agent(1, None);
        a.mark = None;
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep,
        };
        let r = bare(a, RowKind::Agent, Badge::Idle);
        let (_, _, shapes) = paint_row_shapes(&r, &at, &m, &RowLook::default(), &Viewing::default());
        fn walk(s: &Shape, inside: Rect, out: &mut Vec<(String, f32)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, inside, out)),
                Shape::Text(t) if inside.contains(t.visual_bounding_rect().center()) => {
                    // A painter's opacity goes into the glyphs' vertex colors.
                    let alpha = t.galley.rows.iter().flat_map(|r| r.visuals.mesh.vertices.iter()).map(|v| v.color.a()).max().unwrap_or(0) as f32;
                    out.push((t.galley.text().to_string(), alpha * t.opacity_factor))
                }
                _ => {}
            }
        }
        let mut on_tile = Vec::new();
        shapes.iter().for_each(|s| walk(s, at.avatar, &mut on_tile));
        assert!(on_tile.iter().all(|(t, _)| t != "C"), "asleep {asleep}: no letter C: {on_tile:?}");
        on_tile
            .iter()
            .find(|(t, _)| t == nex_host::clis::claude::IDLE_MARK)
            .unwrap_or_else(|| panic!("asleep {asleep}: Claude's mark: {on_tile:?}"))
            .1
    };
    let (awake, asleep) = (glyph(false), glyph(true));
    assert!(asleep < awake * 0.75, "dimmed: {asleep} against {awake}");
}

/// A run that finished with work not approved gets a red cross; one that merged it all, a check.
#[test]
fn a_finished_runs_badge_is_a_red_cross_when_work_was_not_approved() {
    let m = Metrics::WIDE;
    let at = placed(&m, 500.0, m.pipeline_h);
    let red = crate::agents::view::paint::RED;
    let ink = crate::agents::view::paint::BADGE_INK;
    // Red discs, and strokes in the badge's ink.
    let marks = |badge: Badge| {
        let r = bare(pipeline(1, Status::Idle), RowKind::Pipeline, badge);
        let (_, _, shapes) = paint_row_shapes(&r, &at, &m, &RowLook::default(), &Viewing::default());
        fn walk(s: &Shape, red: Color32, ink: Color32, n: &mut (usize, usize)) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, red, ink, n)),
                Shape::Circle(c) if c.fill == red => n.0 += 1,
                Shape::LineSegment { stroke, .. } if stroke.color == ink => n.1 += 1,
                _ => {}
            }
        }
        let mut n = (0, 0);
        shapes.iter().for_each(|s| walk(s, red, ink, &mut n));
        n
    };
    assert_eq!(marks(Badge::Failed), (1, 2), "a cross on a red disc");
    assert_eq!(marks(Badge::Done).0, 0);
}

/// A team card's age sits at its avatar's centre, level with its chevron and left of it.
#[test]
fn a_team_cards_age_is_level_with_its_chevron() {
    let m = Metrics::WIDE;
    let mut r = bare(agent(1, None), RowKind::Agent, Badge::Working);
    r.task = Some("Fix the build".into());
    let at = placed(&m, 400.0, m.agent_h);
    for open in [0.0, 1.0] {
        let (hits, _) = paint_row(&r, &at, &m, &RowLook { open: Some(open), ..Default::default() }, &Viewing::default());
        let chevron = hits.chevron.expect("a chevron");
        assert!(hits.age.width() > 0.0, "an age is drawn");
        assert!((hits.age.center().y - chevron.center().y).abs() < 0.01);
        assert!((hits.age.center().y - at.avatar.center().y).abs() < 0.01);
        assert!(hits.age.right() < chevron.center().x - 6.0, "left of the chevron");
    }
}

/// A card with no chevron has its age (or `Queued`) right-aligned at its avatar's centre.
#[test]
fn a_lone_cards_age_is_at_its_avatars_centre() {
    for m in [Metrics::WIDE, Metrics::NARROW] {
        for badge in [Badge::Working, Badge::Queued] {
            let mut r = bare(agent(1, None), RowKind::Agent, badge);
            r.task = Some("Fix the build".into());
            let at = placed(&m, 400.0, m.agent_h);
            let (hits, _) = paint_row(&r, &at, &m, &RowLook::default(), &Viewing::default());
            assert!(hits.age.width() > 0.0);
            assert!((hits.age.center().y - at.avatar.center().y).abs() < 0.01);
            assert!((hits.age.right() - (at.rect.right() - m.pad)).abs() < 0.01);
        }
    }
}

/// A member's age is at its avatar's centre, with or without its eye beside it.
#[test]
fn a_members_age_is_at_its_avatars_centre() {
    let m = Metrics::WIDE;
    let mut r = bare(agent(2, None), RowKind::Sub, Badge::Working);
    r.parent = Some(0);
    r.level = 1;
    let rect = Rect::from_min_size(Pos2::new(10.0, 40.0), Vec2::new(400.0, m.sub_h));
    let x = rect.left() + m.pad + m.step;
    let avatar = Rect::from_center_size(Pos2::new(x + m.sub_avatar / 2.0, rect.center().y), Vec2::splat(m.sub_avatar));
    let at = Placed { row: 0, rect, level: 1, avatar, text_x: avatar.right() + m.gap, last: false };
    for look in [RowLook::default(), RowLook { seen: 1.0, primary: 1.0, ..Default::default() }] {
        let (hits, _) = paint_row(&r, &at, &m, &look, &Viewing::default());
        assert!(hits.age.width() > 0.0);
        assert!((hits.age.center().y - at.avatar.center().y).abs() < 0.01);
    }
}

/// On a 3-line top row, the line level with the age stops before it; the title line, a pitch
/// above, does not. Measured on the drawn (elided) galleys: each text shape's right edge.
#[test]
fn a_long_task_stops_before_the_age_and_the_title_line_does_not() {
    fn walk(s: &Shape, out: &mut Vec<(Pos2, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            Shape::Text(t) => out.push((t.pos, t.galley.rect)),
            _ => {}
        }
    }
    let m = Metrics::WIDE;
    let mut r = bare(agent(1, None), RowKind::Agent, Badge::Working);
    r.name = "Nova ".repeat(60);
    r.task = Some("word ".repeat(60));
    let at = placed(&m, 400.0, m.agent_h);
    let (hits, _, shapes) = paint_row_shapes(&r, &at, &m, &RowLook::default(), &Viewing::default());
    let mut found = Vec::new();
    shapes.iter().for_each(|s| walk(s, &mut found));
    let level: Vec<_> = found
        .iter()
        .filter(|(pos, g)| (pos.y + g.center().y - hits.age.center().y).abs() < m.pitch / 2.0 && (pos.x - hits.age.left()).abs() > 0.01)
        .collect();
    assert!(!level.is_empty(), "the task line is level with the age");
    for (pos, g) in &level {
        assert!(pos.x + g.right() <= hits.age.left() + 0.01, "ends at {} past the age at {}", pos.x + g.right(), hits.age.left());
    }
}
