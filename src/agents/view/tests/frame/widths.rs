//! Every pane width: the lines shown, the heights, and one vertical rhythm.

use super::*;

/// However narrow the pane, a card says its title, its task and its meta line, and a member's
/// row its name, task and meta line: each cut short with an ellipsis, none left out.
#[test]
fn every_line_shows_at_every_width_cut_short_not_dropped() {
    let mut lead = agent(1, None);
    lead.name = "Fix the flaky login test on the staging box".into();
    lead.task = Some("Fix the flaky login test on the staging box".into());
    lead.session = Some("login-fixer-with-a-long-name".into());
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut member = helper(2, "reviewer-of-the-login-fix", Some("reviewer"), 2);
    member.task = Some("Reviewing the login fix against the plan in PLAN.md".into());
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut run = pipeline(3, Status::Working);
    run.name = "feature-pipeline-run".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix"));
    run.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let list = Agents::new(vec![lead, member, run]);
    for width in [240.0, 300.0, 420.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = texts_at(&shapes);
        // Each row's title, task and meta line (its kind) are all drawn.
        for (n, wants) in [
            (1, ["login-fixer-with-a-long-name", "Fix the flaky login test on the staging box", "claude"]),
            (2, ["reviewer-of-the-login-fix", "Reviewing the login fix against the plan in PLAN.md", "claude"]),
            (3, ["feature-pipeline-run", "build-2 is on the login fix", "a-project-with-a-long-folder-name"]),
        ] {
            let r = row_rect(&pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
            let found: Vec<&String> = texts.iter().filter(|(_, tr)| r.contains(tr.center())).map(|(t, _)| t).collect();
            for want in wants {
                assert!(found.iter().any(|t| t.as_str() == want), "a{n} at {width}: {want:?} missing from {found:?}");
            }
            // None runs past the row's right edge.
            for (t, tr) in texts.iter().filter(|(_, tr)| r.contains(tr.center())) {
                assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row: {tr:?} in {r:?}");
            }
        }
    }
}

/// Whether `t` is an age label ([`elapsed`](crate::agents::model::elapsed): `now`, `5s`, `3m`,
/// …), which sits at the tile's centre, apart from a row's lines.
fn is_age(t: &str) -> bool {
    t == "now" || t.strip_suffix(['s', 'm', 'h', 'd']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Where each text line of row `n` is drawn (its centre's y, from the row's top), in order.
fn line_centres(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane, n: u64, width: f32) -> Vec<f32> {
    let r = row_rect(pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
    let mut ys: Vec<f32> = texts_at(shapes)
        .iter()
        // Not the age: it sits at the tile's centre, apart from the lines.
        .filter(|(t, tr)| r.contains(tr.center()) && tr.left() > r.left() + 40.0 && t.chars().count() > 2 && !is_age(t))
        .map(|(_, tr)| tr.center().y - r.top())
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
    ys
}

/// However narrow, a task-less card and a member's row are as tall as their padding and their
/// lines, which sit the same distance apart as on a wide pane, centred on the tile: no gap.
#[test]
fn a_narrow_card_and_member_row_are_as_tall_as_their_lines_with_no_gap() {
    use crate::agents::view::layout::Metrics;
    let mut lead = agent(1, None);
    // Names short enough for one line at 240 pt in any system sans (a longer one runs onto a
    // second line, as it should, and that card is three lines tall).
    lead.name = "Jobs".into();
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut member = helper(2, "part-1", None, 2);
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut idle = agent(3, None);
    idle.name = "Dogs".into();
    let list = Agents::new(vec![lead, member, idle]);
    let mut gaps = Vec::new();
    for width in [240.0, 300.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let m = Metrics::for_width(width);
        let l = laid(&pane);
        let placed = |n: u64| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
        for (n, pad) in [(1, m.agent_pad), (3, m.agent_pad), (2, m.sub_pad)] {
            let p = placed(n);
            let ys = line_centres(&shapes, &pane, n, width);
            assert_eq!(ys.len(), 2, "a{n} at {width}: its title and meta: {ys:?}");
            assert_eq!(p.rect.height(), 2.0 * pad + 2.0 * m.pitch, "a{n} at {width}: padding and two lines");
            // Centred on the tile.
            let mid = (ys[0] + ys[1]) / 2.0;
            assert!((mid - (p.avatar.center().y - p.rect.top())).abs() < 2.5, "a{n} at {width}: lines {ys:?} centred on the tile");
            gaps.push((n, width, ys[1] - ys[0]));
        }
    }
    let wide: Vec<f32> = gaps.iter().filter(|g| g.1 == 700.0).map(|g| g.2).collect();
    for (n, width, gap) in &gaps {
        let at_700 = gaps.iter().find(|g| g.0 == *n && g.1 == 700.0).unwrap().2;
        assert!((gap - at_700).abs() < 2.0, "a{n} at {width}: title to meta {gap}, at 700 {at_700} ({wide:?})");
    }
}

/// A text as laid out: what it says, one of its rows' box, and its clip.
type TextRow = (String, Rect, Rect);

/// A card with a task and a member, a task-less card and a pipeline's card, all in a folder
/// with a long name.
fn rhythm_agents() -> Agents {
    let folder = std::path::PathBuf::from("/home/u/code/a-project-with-a-rather-long-folder-name");
    let mut busy = agent(1, None);
    busy.session = Some("builder".into());
    busy.task = Some("Fix the flaky login test that fails on the staging box at night".into());
    busy.cwd = Some(folder.clone());
    let mut member = helper(2, "part-1", None, 2);
    member.task = Some("Reviewing the login fix against the plan".into());
    member.cwd = Some(folder.clone());
    let mut idle = agent(3, None);
    // Long enough to run on into line 2 at the narrowest widths, whatever its age says.
    idle.name = "Dogsbodyish".into();
    idle.cwd = Some(folder.clone());
    let mut run = pipeline(4, Status::Working);
    run.name = "feature".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix and then the docs"));
    run.cwd = Some(folder);
    Agents::new(vec![busy, member, idle, run])
}

/// Every row of every text drawn in `shapes`.
fn text_rows(shapes: &[egui::epaint::ClippedShape]) -> Vec<TextRow> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<TextRow>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            // Each of its rows' layout box (what a line is centred by), not its glyphs' ink:
            // a title run on into line 2 is one galley of two lines. Each row goes by the
            // whole text, so a row of one character (where the title happened to break)
            // isn't taken for a glyph.
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    out.push((t.galley.text().to_string(), row.rect().translate(t.pos.to_vec2()), clip));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}

/// Every text inside its clip: nothing cut off at the top (or anywhere).
fn assert_none_cut_off(texts: &[TextRow], width: f32) {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0));
    for (t, r, clip) in texts {
        if r.is_positive() && clip.intersects(*r) && screen.contains_rect(*r) {
            assert!(r.top() >= clip.top() - 0.5 && r.bottom() <= clip.bottom() + 0.5, "at {width}: {t:?} cut off by its clip: {r:?} in {clip:?}");
        }
    }
}

/// Cards a card gap apart (in a section), and rows not on each other.
fn assert_spaced(l: &LaidOut, width: f32) {
    use crate::agents::view::layout::CARD_GAP;
    for w in l.layout.cards.windows(2) {
        let gap = w[1].1.top() - w[0].1.bottom();
        assert!(gap >= CARD_GAP - 0.5, "at {width}: cards {gap} apart");
    }
    for w in l.layout.rows.windows(2) {
        assert!(w[1].rect.top() >= w[0].rect.bottom() - 0.5, "at {width}: rows overlap: {:?} {:?}", w[0].rect, w[1].rect);
    }
}

/// The lines of row `n` one pitch apart, starting `pad` from its top and, if `bottom`, ending
/// `pad` from its bottom, each inside the row.
fn assert_one_rhythm(pane: &AgentsPane, texts: &[TextRow], width: f32, n: u64, pad: f32, bottom: bool) {
    let l = laid(pane);
    let m = l.layout.metrics;
    let p = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
    let r = row_rect(pane, n);
    let text_left = p.avatar.right() - p.rect.left() + r.left();
    let mut ys: Vec<f32> = texts
        .iter()
        // Not the age: it sits at the tile's centre, apart from the lines.
        .filter(|(t, tr, _)| r.contains(tr.center()) && tr.left() >= text_left - 0.5 && t.chars().count() > 1 && !is_age(t))
        .map(|(_, tr, _)| tr.center().y - r.top())
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
    assert!(ys.len() >= 2, "a{n} at {width}: its lines: {ys:?}");
    for w in ys.windows(2) {
        assert!((w[1] - w[0] - m.pitch).abs() < 1.0, "a{n} at {width}: lines {ys:?} not one pitch ({}) apart", m.pitch);
    }
    assert!((ys[0] - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: first line at {} not a padding down", ys[0]);
    if bottom {
        let last = r.height() - ys[ys.len() - 1];
        assert!((last - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: an empty slot under its lines ({ys:?} in {})", r.height());
    }
    // Inside its row, across.
    for (t, tr, _) in texts.iter().filter(|(_, tr, _)| r.contains(tr.center())) {
        assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row");
    }
}

/// At every pane width from 200 to 1200 pt, the list keeps one vertical rhythm: a card with
/// a task, a task-less card, a member's row and a pipeline's card each have their lines one
/// pitch apart, starting a padding from the top (and, but for the step bar, ending a padding
/// from the bottom): no empty slots, no lines on each other. Cards are a card gap apart and
/// rows don't overlap. Every text is inside its row and its clip, so nothing is cut off at
/// the list's top; only the room across changes, cut short with an ellipsis.
#[test]
fn every_width_keeps_one_vertical_rhythm() {
    let list = rhythm_agents();
    let mut width = 200.0;
    while width <= 1200.0 {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let l = laid(&pane);
        let m = l.layout.metrics;
        let texts = text_rows(&shapes);
        assert_none_cut_off(&texts, width);
        assert_spaced(&l, width);
        for (n, pad, bottom) in [(1, m.agent_pad, true), (2, m.sub_pad, true), (3, m.agent_pad, true), (4, m.agent_pad, false)] {
            assert_one_rhythm(&pane, &texts, width, n, pad, bottom);
        }
        width += 20.0;
    }
}
