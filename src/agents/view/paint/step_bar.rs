//! A pipeline card's step bar, a group of segments per step, and the labels under it.

use crate::agents::view::paint::{colors::badge_color, lines::Piece, lines::line};

use egui::{Painter, Pos2, Rect, Vec2};

use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::rows::{Badge, Row, StepGroup};
use crate::agents::view::{Frame, ui_font};
use crate::ui::surfaces::paint;
use crate::ui::theme::white_alpha;

/// Where a pipeline card's two lines' centres are from its top (its step bar under them).
pub(super) fn pipeline_ys(m: &Metrics) -> [f32; 2] {
    let first = m.agent_pad + m.pitch / 2.0;
    [first, first + m.pitch]
}

/// A pipeline row's step bar and its labels, from the text's left to `right` less its margin.
pub(super) fn bars(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, right: f32) {
    let c = f.theme;
    let top = placed.rect.top() + 53.0;
    let end = placed.rect.right() - m.pad - 24.0;
    let width = if m.narrow { end - placed.text_x } else { (end - placed.text_x).min(320.0) };
    if width <= 0.0 || row.steps.is_empty() {
        return;
    }
    let bar = Rect::from_min_size(Pos2::new(placed.text_x, top), Vec2::new(width, 4.0));
    let stages: Vec<usize> = row.steps.iter().map(|g| g.stages.len()).collect();
    let font = ui_font(11.0);
    let groups = step_bar(bar, &stages);
    let rooms = label_rooms(&groups.iter().map(|(g, _)| *g).collect::<Vec<_>>(), right);
    for ((g, (grp, segs)), room) in row.steps.iter().zip(groups).zip(rooms) {
        for (badge, seg) in g.stages.iter().zip(segs) {
            let color = match badge {
                Badge::Done | Badge::Idle => white_alpha(153),
                Badge::Queued => white_alpha(31),
                b => badge_color(*b),
            };
            p.rect_filled(seg, 2, color);
        }
        let (name, rest) = step_label(g);
        let mut pieces =
            vec![if g.current { Piece::new(name, paint::bold(11.0), c.text_bright, 0.0) } else { Piece::new(name, font.clone(), c.text_dim, 0.0) }];
        pieces.extend(rest.map(|t| Piece::new(t, font.clone(), c.text, 0.0)));
        line(f, p, Pos2::new(grp.left(), grp.bottom() + 4.0 + 6.5), &pieces, room, None);
    }
}

/// The room each step's label has under its group of the bar (`groups`, left to right): up
/// to the next group less a gap, so a step with a small share of the bar (one plan stage
/// beside six builders, on a phone) fades out before the next label rather than over it;
/// the last one up to `right`.
pub(in crate::agents::view) fn label_rooms(groups: &[Rect], right: f32) -> Vec<f32> {
    const LABEL_GAP: f32 = 6.0;
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let end = groups.get(i + 1).map_or(right, |next| next.left() - LABEL_GAP);
            (end - g.left()).max(0.0)
        })
        .collect()
}

/// A step's label: its name (with a check once done), and, for the current step with more
/// than one stage, how many are in.
fn step_label(g: &StepGroup) -> (String, Option<String>) {
    if g.current {
        let rest = (g.stages.len() > 1).then(|| format!(" {} of {} in", g.finished, g.stages.len()));
        (g.name.clone(), rest)
    } else if g.done {
        (format!("{} ✓", g.name), None)
    } else {
        (g.name.clone(), None)
    }
}

/// A step bar `r` split into one group per step, each as wide as its share of the `stages`
/// (each step's count), 8 points apart, and each group into its segments, 2 points apart.
/// Each group's rect with its segments'.
pub(in crate::agents::view) fn step_bar(r: Rect, stages: &[usize]) -> Vec<(Rect, Vec<Rect>)> {
    const GROUP_GAP: f32 = 8.0;
    const SEG_GAP: f32 = 2.0;
    let total = stages.iter().sum::<usize>().max(1) as f32;
    let room = (r.width() - GROUP_GAP * stages.len().saturating_sub(1) as f32).max(0.0);
    let mut x = r.left();
    stages
        .iter()
        .map(|&n| {
            let w = room * n as f32 / total;
            let group = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(w, r.height()));
            x += w + GROUP_GAP;
            let seg_w = if n == 0 { 0.0 } else { (w - SEG_GAP * (n - 1) as f32) / n as f32 };
            let segs = (0..n)
                .map(|i| Rect::from_min_size(Pos2::new(group.left() + i as f32 * (seg_w + SEG_GAP), r.top()), Vec2::new(seg_w, r.height())))
                .collect();
            (group, segs)
        })
        .collect()
}
