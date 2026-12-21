//! The connectors' pieces tied to their rows (`connectors::team_connectors`), and placed as
//! the rows move (`connectors::place`).

use super::*;

use super::layout::{TOP, WIDE_W, member, one_team, open_all, pipeline_specs, unlinked};
use crate::agents::view::connectors::{Connectors, Mark, Piece, place, team_connectors};
use crate::agents::view::layout::{Layout, layout};
use crate::agents::view::rows::Rows;

const EPS: f32 = 1e-3;

fn laid(specs: Vec<super::layout::Spec>) -> (Rows, Layout, Connectors) {
    let rows = one_team(specs);
    let l = layout(&rows, WIDE_W, &open_all(&rows));
    let c = team_connectors(&rows, &l).into_iter().next().map(|(_, c)| c).unwrap_or_default();
    (rows, l, c)
}

/// Each shown row's key and laid top.
fn tops(rows: &Rows, l: &Layout) -> Vec<(AgentKey, f32)> {
    l.rows.iter().map(|p| (rows.rows[p.row].key(), p.rect.top())).collect()
}

/// `place` with each row drawn at `y(i, laid_top)` and `opacity`.
fn placed(c: &Connectors, tops: &[(AgentKey, f32)], opacity: f32, y: impl Fn(usize, f32) -> f32) -> Vec<Mark> {
    place(c, |key| tops.iter().position(|t| t.0 == key).map(|i| (y(i, tops[i].1), opacity)))
}

fn span(m: &Mark) -> (f32, f32, f32) {
    match *m {
        Mark::Run { x, top, bottom, .. } => (x, top, bottom),
        Mark::Elbow { slot, top, bottom, .. } => (slot.left(), top, bottom),
    }
}

fn sorted(mut v: Vec<(f32, f32, f32)>) -> Vec<(f32, f32, f32)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    v
}

/// Marks at one x are joined: no overlap, no gap (an elbow drawn without a stretch of its
/// own, its line drawn as a run, isn't a piece of the line).
fn assert_joined(marks: &[Mark]) {
    let spans = sorted(marks.iter().map(span).filter(|s| s.2 > s.1).collect());
    for w in spans.windows(2) {
        if (w[0].0 - w[1].0).abs() < 0.01 {
            assert!((w[1].1 - w[0].2).abs() <= EPS, "gap or overlap between {:?} and {:?}", w[0], w[1]);
        }
    }
}

fn members_team() -> Vec<super::layout::Spec> {
    vec![TOP, member(1, 0, false), member(1, 0, false), member(1, 0, true)]
}

/// Rows drawn `f` of the way from the top row's top to their laid top.
fn partway(tops: &[(AgentKey, f32)], f: f32) -> impl Fn(usize, f32) -> f32 + '_ {
    move |_, t| tops[0].1 + f * (t - tops[0].1)
}

fn check_elbows_follow(c: &Connectors, tops: &[(AgentKey, f32)], marks: &[Mark], y: impl Fn(usize, f32) -> f32) {
    for m in marks {
        if let Mark::Elbow { slot, .. } = m {
            let piece = c.chains.iter().flatten().find(|p| {
                p.is_elbow() && (p.slot.left() - slot.left()).abs() < 0.01 && {
                    let i = tops.iter().position(|t| t.0 == p.owner).unwrap();
                    (p.slot.center().y - p.owner_top + y(i, tops[i].1) - slot.center().y).abs() < EPS
                }
            });
            assert!(piece.is_some(), "elbow {slot:?} is not at its owner's drawn centre");
        }
    }
}

#[test]
fn pieces_are_tied_to_the_row_they_are_in() {
    for specs in [pipeline_specs(), vec![TOP, member(1, 0, false), member(1, 0, true)]] {
        let rows = one_team(specs);
        let l = layout(&rows, WIDE_W, &open_all(&rows));
        let teams = team_connectors(&rows, &l);
        let pieces: Vec<&Piece> = teams.iter().flat_map(|t| t.1.chains.iter().flatten()).collect();
        assert_eq!(pieces.len(), l.slots.len());
        for &(slot, last) in &l.slots {
            let n = pieces.iter().filter(|p| p.slot == slot && p.last == last).count();
            assert_eq!(n, 1, "{slot:?}");
        }
        for p in &pieces {
            let row = l.rows.iter().find(|r| rows.rows[r.row].key() == p.owner).unwrap();
            let y = p.slot.center().y;
            assert!(row.rect.top() <= y && y <= row.rect.bottom());
            assert_eq!(row.rect.top(), p.owner_top);
        }
        for chain in teams.iter().flat_map(|t| &t.1.chains) {
            for w in chain.windows(2) {
                assert!((w[0].slot.left() - w[1].slot.left()).abs() < 0.01);
                assert!((w[1].slot.top() - w[0].line_bottom()).abs() <= 0.01);
            }
        }
    }
}

#[test]
fn at_rest_the_marks_are_the_slots() {
    for specs in [members_team(), pipeline_specs()] {
        let (rows, l, c) = laid(specs);
        let t = tops(&rows, &l);
        let marks = placed(&c, &t, 1.0, |_, y| y);
        let mut want = Vec::new();
        for &(s, last) in &l.slots {
            want.push((s.left(), s.top(), if s.width() > 0.0 && last { s.center().y } else { s.bottom() }));
        }
        let (got, want) = (sorted(marks.iter().map(span).collect()), sorted(want));
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert!((g.0 - w.0).abs() < EPS && (g.1 - w.1).abs() < EPS && (g.2 - w.2).abs() < EPS, "{g:?} vs {w:?}");
        }
        for m in &marks {
            match m {
                Mark::Run { opacity, .. } | Mark::Elbow { opacity, .. } => assert_eq!(*opacity, 1.0),
            }
        }
    }
}

/// The checks shared by the opening and closing frames.
fn assert_line_shape(c: &Connectors, t: &[(AgentKey, f32)], marks: &[Mark], y: impl Fn(usize, f32) -> f32, last_i: usize) {
    check_elbows_follow(c, t, marks, &y);
    let top_y = t[0].1;
    assert!(marks.iter().all(|m| span(m).1 >= top_y - EPS));
    let x = c.chains[0][0].slot.left();
    let at_x = sorted(marks.iter().map(span).filter(|s| (s.0 - x).abs() < 0.01).collect());
    let arm = {
        let p = c.chains.iter().flatten().find(|p| p.owner == t[last_i].0 && p.last).unwrap();
        p.slot.center().y - p.owner_top + y(last_i, t[last_i].1)
    };
    let bottom = at_x.iter().map(|s| s.2).fold(f32::MIN, f32::max);
    assert!((bottom - arm).abs() < EPS, "line ends at {bottom}, arm at {arm}");
    assert_joined(marks);
}

#[test]
fn opening_halfway_the_line_reaches_the_last_child_and_no_further() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    let y = partway(&t, 0.5);
    let marks = placed(&c, &t, 0.6, &y);
    assert!(!marks.is_empty());
    assert_line_shape(&c, &t, &marks, &y, 3);
}

#[test]
fn closing_halfway_shortens_the_line() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    let y = partway(&t, 0.5);
    let marks = placed(&c, &t, 0.4, &y);
    assert_line_shape(&c, &t, &marks, &y, 3);
    let rest = placed(&c, &t, 1.0, |_, y| y);
    let low = |m: &[Mark]| m.iter().map(|m| span(m).2).fold(f32::MIN, f32::max);
    assert!(low(&marks) < low(&rest) - 1.0);
}

#[test]
fn fully_under_the_top_row_nothing_of_the_members_shows() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    let marks = placed(&c, &t, 0.0, |_, _| t[0].1);
    assert!(marks.iter().all(|m| !matches!(m, Mark::Elbow { .. })));
    let bottom = l.rows[0].rect.bottom();
    assert!(marks.iter().all(|m| span(m).2 <= bottom + EPS));
}

#[test]
fn rows_spread_apart_leave_no_gap() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    let y = |i: usize, top: f32| top + 10.0 * i as f32;
    let marks = placed(&c, &t, 1.0, y);
    assert_line_shape(&c, &t, &marks, y, 3);
}

#[test]
fn nested_levels_move_with_their_rows() {
    let (rows, l, c) = laid(pipeline_specs());
    let t = tops(&rows, &l);
    let y = partway(&t, 0.5);
    let marks = placed(&c, &t, 0.6, &y);
    check_elbows_follow(&c, &t, &marks, &y);
    assert!(marks.iter().all(|m| span(m).1 >= t[0].1 - EPS));
    assert_joined(&marks);
}

#[test]
fn a_chain_whose_last_row_is_not_drawn_is_skipped() {
    let (rows, l, c) = laid(pipeline_specs());
    let t = tops(&rows, &l);
    let gone = c.chains.iter().find(|ch| ch.last().unwrap().last).unwrap().last().unwrap().owner;
    let marks = place(&c, |k| if k == gone { None } else { t.iter().find(|x| x.0 == k).map(|x| (x.1, 1.0)) });
    let all = place(&c, |k| t.iter().find(|x| x.0 == k).map(|x| (x.1, 1.0)));
    let skipped: usize = c.chains.iter().filter(|ch| ch.last().unwrap().owner == gone).count();
    assert!(skipped >= 1 && marks.len() < all.len());
    let x = c.chains.iter().find(|ch| ch.last().unwrap().owner == gone).unwrap()[0].slot.left();
    let covered = |m: &[Mark]| m.iter().filter(|m| (span(m).0 - x).abs() < 0.01).count();
    assert!(covered(&marks) < covered(&all));
    assert!(!marks.is_empty());
}

#[test]
fn animate_false_is_at_rest() {
    let (rows, l, c) = laid(pipeline_specs());
    let t = tops(&rows, &l);
    let marks = placed(&c, &t, 1.0, |_, y| y);
    let spans = sorted(marks.iter().map(span).collect());
    let want =
        sorted(l.slots.iter().map(|&(s, last)| (s.left(), s.top(), if s.width() > 0.0 && last { s.center().y } else { s.bottom() })).collect());
    assert_eq!(spans.len(), want.len());
    for (g, w) in spans.iter().zip(&want) {
        assert!((g.0 - w.0).abs() < EPS && (g.1 - w.1).abs() < EPS && (g.2 - w.2).abs() < EPS);
    }
}

/// The elbows drawn: each one's centre, and whether it is an L.
fn elbows(marks: &[Mark]) -> Vec<(f32, bool)> {
    marks
        .iter()
        .filter_map(|m| match *m {
            Mark::Elbow { slot, last, .. } => Some((slot.center().y, last)),
            Mark::Run { .. } => None,
        })
        .collect()
}

/// The line's lowest point at the top row's column.
fn line_bottom(c: &Connectors, marks: &[Mark]) -> f32 {
    let x = c.chains[0][0].slot.left();
    marks.iter().map(span).filter(|s| (s.0 - x).abs() < 0.01).map(|s| s.2).fold(f32::MIN, f32::max)
}

/// A member joining an open team starts under its top row: the others' elbows and the
/// line down to the lowest of them stay, joined, and the newcomer shows none yet.
#[test]
fn a_member_joining_an_open_team_leaves_the_tree_in_place() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    let joining = t[3].0;
    let marks = place(&c, |k| {
        let i = t.iter().position(|x| x.0 == k)?;
        Some(if k == joining { (t[0].1, 0.0) } else { (t[i].1, 1.0) })
    });
    let drawn = elbows(&marks);
    assert_eq!(drawn.len(), 2, "the two members already there keep their elbows: {marks:?}");
    let arm = l.rows[2].avatar.center().y;
    assert!((line_bottom(&c, &marks) - arm).abs() < EPS, "the line ends at the lowest arm drawn, {arm}");
    assert!(drawn.iter().any(|&(y, last)| (y - arm).abs() < EPS && last), "and is an L there: {drawn:?}");
    assert_joined(&marks);
    assert!(marks.iter().all(|m| match *m {
        Mark::Run { opacity, .. } => opacity == 1.0,
        Mark::Elbow { .. } => true,
    }));
}

/// Members trading places as the team re-sorts: each elbow on its row as drawn, the line
/// joined down to the lowest arm drawn, whichever row's that is.
#[test]
fn members_trading_places_keep_their_elbows_on_the_line() {
    let (rows, l, c) = laid(members_team());
    let t = tops(&rows, &l);
    // The first and last members half way to each other's place.
    let (a, b) = (t[1].1, t[3].1);
    let y = move |i: usize, top: f32| match i {
        1 => a + 0.75 * (b - a),
        3 => b + 0.75 * (a - b),
        _ => top,
    };
    let marks = placed(&c, &t, 1.0, y);
    check_elbows_follow(&c, &t, &marks, y);
    assert_eq!(elbows(&marks).len(), 3, "every member's elbow: {marks:?}");
    let lowest = (1..4).map(|i| y(i, t[i].1) + (l.rows[i].avatar.center().y - l.rows[i].rect.top())).fold(f32::MIN, f32::max);
    assert!((line_bottom(&c, &marks) - lowest).abs() < EPS);
    assert_joined(&marks);
}

/// A line split round an avatar sitting on it goes on as a second chain; opening, that
/// chain doesn't start above where the line leaves the parent.
#[test]
fn a_line_split_round_an_avatar_never_starts_above_its_parent() {
    let (rows, l, c) = laid(vec![TOP, unlinked(0, 0), member(1, 0, true)]);
    let x = l.rows[0].avatar.center().x;
    assert!(c.chains.iter().filter(|ch| (ch[0].slot.left() - x).abs() < 0.01).count() >= 2, "split: {c:?}");
    let t = tops(&rows, &l);
    for f in [0.0, 0.2, 0.5, 0.8] {
        let marks = placed(&c, &t, 1.0, partway(&t, f));
        let start = l.rows[0].avatar.bottom() + 3.0;
        assert!(marks.iter().all(|m| span(m).1 >= start - EPS), "{f}: above the line's start {start}: {marks:?}");
    }
}
