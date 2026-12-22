//! The rules, checked of an editor after something was done to it.

use egui::Vec2;
use egui::text::CCursor;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, LineKind, Pos, fold};
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Hit;

/// What a line in the note is told by: its text, when no other line has the same.
fn only(lines: &[String], text: &str) -> Option<usize> {
    let mut at = lines.iter().enumerate().filter(|(_, l)| *l == text).map(|(i, _)| i);
    at.next().filter(|_| at.next().is_none() && !text.trim().is_empty())
}

/// The note as a frame showed it.
pub(super) struct State {
    pub(super) lines: Vec<String>,
    pub(super) ids: Vec<u64>,
    pub(super) kinds: Vec<LineKind>,
    pub(super) hidden: Vec<bool>,
    pub(super) fold: Vec<Option<bool>>,
    /// What was selected is in more than one line.
    pub(super) lines_selected: bool,
}

impl State {
    pub(super) fn of(e: &Editor) -> State {
        let lay = e.layout().expect("laid out");
        State {
            lines: e.lines.clone(),
            ids: e.ids.clone(),
            kinds: model::classify(&e.lines),
            hidden: lay.lines.iter().map(|v| v.hidden).collect(),
            fold: lay.lines.iter().map(|v| v.fold).collect(),
            lines_selected: e.selection().is_some_and(|(a, b)| a.line < b.line),
        }
    }
}

/// Which folds an action may change.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Allowed {
    /// None: it moves the caret, selects or scrolls.
    None,
    /// The one of the line clicked, and it must.
    Toggle(usize),
    /// Those the caret or changed text is in.
    Edit,
    /// More than one key without a frame between: only rule 1 is checked.
    Many,
}

pub(super) fn check(e: &Editor, was: &State, allowed: Allowed) {
    let now = State::of(e);
    let selection = e.selection();
    if selection.is_none() {
        assert!(!now.hidden[e.caret.line], "the caret is out of sight");
    }
    for (i, text) in was.lines.iter().enumerate() {
        let (Some(_), Some(n)) = (only(&was.lines, text), only(&now.lines, text)) else { continue };
        // A fold whose own line was code until a fence above it was closed is back.
        let back = |f: usize| {
            let was_code = was.ids.iter().position(|id| *id == now.ids[f]).is_some_and(|o| was.kinds[o] == LineKind::Code);
            was_code && now.fold[f] == Some(true) && fold::fold_range(&now.lines, &now.kinds, f).is_some_and(|r| r.contains(&n))
        };
        // Rule 1.
        if !was.hidden[i] && !matches!(allowed, Allowed::Toggle(_)) {
            assert!(!now.hidden[n] || (0..n).any(back), "{text:?} went out of sight");
        }
        // Rule 2.
        let (Some(before), Some(after)) = (was.fold[i], now.fold[n]) else { continue };
        match allowed {
            Allowed::Toggle(l) => assert_eq!(after != before, l == i, "the fold of {text:?}"),
            Allowed::None => assert_eq!(after, before, "the fold of {text:?}"),
            Allowed::Many => {}
            Allowed::Edit if after == before => {}
            // Two lines made one, which only reads like the one that was folded.
            Allowed::Edit if was.lines_selected && n == e.caret.line => assert!(!after, "{text:?} was folded by an edit"),
            Allowed::Edit => {
                assert!(!after, "{text:?} was folded by an edit");
                let inside = fold::fold_range(&now.lines, &now.kinds, n).expect("it folds");
                let caret = inside.contains(&e.caret.line) || e.anchor.is_some_and(|a| inside.contains(&a.line));
                // The lines in it aren't those from before: one was put in, changed or taken out, or was
                // in sight then.
                let mut old: Vec<&String> = fold::fold_range(&was.lines, &was.kinds, i).map_or(Vec::new(), |r| was.lines[r].iter().collect());
                let new = now.lines[inside].iter().any(|l| old.iter().position(|o| *o == l).map(|k| old.swap_remove(k)).is_none());
                assert!(caret || new || !old.is_empty(), "{text:?} was opened for nothing in {:#?}", now.lines);
            }
        }
    }
    let lay = e.layout().expect("laid out");
    for (l, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden) {
        assert!(lay.width - v.x >= 0.25 * lay.width, "line {l} has no room: its text is from {} of {}", v.x, lay.width);
    }
    for (l, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden && v.fold.is_some()) {
        let hit = lay.hit(Vec2::new(v.x + 1.0, v.top + v.pitch / 2.0));
        assert!(!matches!(hit, Some(Hit::Fold(_))), "the arrow of line {l} is over its text");
    }
}

/// Rule 3, for `typed` just put in before the caret: it is painted there.
pub(super) fn check_drawn(rig: &Rig, e: &Editor, typed: char) {
    let Pos { line, col } = e.caret;
    let lay = e.layout().expect("laid out");
    let v = &lay.lines[line];
    // Drawn as a checkbox or a quote's bar.
    if v.marker >= col && matches!(v.kind, LineKind::Task { .. } | LineKind::Quote) && v.lead.is_none() {
        return;
    }
    let caret = lay.caret_rect(line, col).translate(Vec2::new(lay.left, -e.scroll.pos));
    // At a row's start, what was typed ends the one before.
    let wrapped = caret.left() <= lay.left + v.x + 0.5 && col > v.marker;
    let drawn = rig.painted.iter().any(|(at, g)| {
        g.job.text.chars().enumerate().any(|(i, c)| {
            let left = *at + g.pos_from_cursor(CCursor { index: i, prefer_next_row: true }).min.to_vec2();
            let right = *at + g.pos_from_cursor(CCursor { index: i + 1, prefer_next_row: false }).min.to_vec2();
            let here = wrapped || (right.x - caret.left()).abs() < 1.5 && right.y < caret.bottom() && right.y > caret.top() - caret.height();
            c == typed && here && left.x >= -0.5 && right.x <= rig.width + 0.5
        })
    });
    assert!(drawn, "{typed:?} is not drawn at {caret:?}");
}

/// Every heading that is only its marker shows it, on screen.
pub(super) fn check_markers(rig: &Rig, e: &Editor) {
    let lay = e.layout().expect("laid out");
    for (l, v) in lay.lines.iter().enumerate() {
        let on_screen = v.top - e.scroll.pos > 0.0 && v.top + v.height - e.scroll.pos < 600.0;
        if !v.hidden && on_screen && matches!(v.kind, LineKind::Heading(_)) && v.marker == v.len {
            assert!(rig.painted.iter().any(|(_, g)| g.job.text == e.lines[l]), "{:?} is not drawn", e.lines[l]);
        }
    }
}
