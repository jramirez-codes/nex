//! A row's avatar and the status badge on its corner.

use crate::agents::view::paint::colors::badge_color;

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

use crate::agents::model::{AgentKind, Status, tile_phase};
use crate::agents::view::Frame;
use crate::agents::view::layout::Placed;
use crate::agents::view::rows::{Badge, Row, RowKind};
use crate::ui::icons;
use crate::ui::theme::white_alpha;

/// Where a pipeline row's tile is in its motion: it moves while the run works, as its badge
/// says ([`Group::run_status`](crate::agents::group::Group::run_status)), not by its team's
/// status, which a stage that finished unseen turns Done while the others work.
pub(in crate::agents::view) fn run_phase(row: &Row, animate: bool, time: f64) -> Option<f32> {
    let status = if row.badge == Badge::Working { Status::Working } else { Status::Idle };
    tile_phase(AgentKind::Pipeline, status, animate, time)
}

/// The row's avatar, with its status badge on the corner, ringed with how the runs its
/// agent started stand ([`Row::run_ring`]). A working badge or ring breathes.
pub(super) fn avatar(f: &Frame, p: &Painter, placed: &Placed, row: &Row) {
    let a = placed.avatar;
    // A pipeline's tile, top-level or nested under the agent that started it, moves while
    // its run works.
    if row.agent.kind == AgentKind::Pipeline {
        icons::app_tile(p, a, icons::PIPELINE_PROCESS, row.agent.mark.as_deref(), run_phase(row, f.animate, f.pulse));
    } else {
        icons::app_tile(p, a, row.agent.kind.process(), row.agent.mark.as_deref(), None);
    }
    let size = if row.kind == RowKind::Sub { 12.0 } else { 14.0 };
    let working = row.badge == Badge::Working || row.run_ring == Some(Badge::Working);
    let breath = if f.animate && working { 0.675 + 0.325 * (std::f64::consts::TAU * f.pulse / 2.4).cos() as f32 } else { 1.0 };
    badge(p, badge_at(a), size, row.badge, row.run_ring, breath);
}

/// The ring round every badge, in the card's color, so it stands off the tile's corner.
pub(in crate::agents::view) const BADGE_RING: Color32 = Color32::from_rgb(0x26, 0x24, 0x2c);
/// How wide that ring is (points).
const BADGE_RING_W: f32 = 2.5;
/// How wide the ring of an agent's runs is (points), its outer edge the badge's.
const RUN_RING_W: f32 = 1.75;
/// The dark gap between that ring and the disc (points), so a green centre stays apart from a
/// green ring.
const RUN_GAP: f32 = 1.0;
/// The ink of a glyph on a badge's disc.
pub(in crate::agents::view) const BADGE_INK: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);

/// A status badge `size` across centred on `at`, every kind alike: a ring in the card's
/// color, a disc of its status color inside it (`breath` fades a working one's), and on it
/// the kind's glyph (a check for done, an × for failed); queued is the ring round a hollow.
///
/// With `run`, a ring of its status color goes round that disc, inside the card-colored one
/// (`breath` fades it while it works), and the disc and glyph are smaller to leave a gap.
pub(in crate::agents::view) fn badge(p: &Painter, at: Pos2, size: f32, kind: Badge, run: Option<Badge>, breath: f32) {
    p.circle_filled(at, size / 2.0, BADGE_RING);
    let r = match run {
        Some(run) => {
            let color = badge_color(run);
            let color = if run == Badge::Working { color.gamma_multiply(breath) } else { color };
            p.circle_stroke(at, size / 2.0 - RUN_RING_W / 2.0, Stroke::new(RUN_RING_W, color));
            size / 2.0 - RUN_RING_W - RUN_GAP
        }
        None => size / 2.0 - BADGE_RING_W,
    };
    let color = badge_color(kind);
    match kind {
        Badge::Working => {
            p.circle_filled(at, r, color.gamma_multiply(breath));
        }
        Badge::NeedsYou | Badge::InReview => {
            p.circle_filled(at, r, color);
        }
        Badge::Idle => {
            p.circle_filled(at, r, white_alpha(102));
        }
        Badge::Queued => {
            p.circle_stroke(at, r - 0.7, Stroke::new(1.4_f32, white_alpha(128)));
        }
        Badge::Done => {
            p.circle_filled(at, r, color);
            icons::check(p, at + Vec2::new(0.0, -0.2), r / 5.0, Stroke::new((r * 0.3).max(1.1), BADGE_INK), 1.0);
        }
        Badge::Failed => {
            p.circle_filled(at, r, color);
            let d = r * 0.45;
            let stroke = Stroke::new((r * 0.3).max(1.1), BADGE_INK);
            p.line_segment([at + Vec2::new(-d, -d), at + Vec2::new(d, d)], stroke);
            p.line_segment([at + Vec2::new(-d, d), at + Vec2::new(d, -d)], stroke);
        }
    }
}

/// Where an avatar `a`'s status badge is centred: on its top-left corner, where main's tiles
/// had their badges, a little in from the corner's curve.
pub(in crate::agents::view) fn badge_at(a: Rect) -> Pos2 {
    let r = (a.width() * 0.2).max(5.5);
    Pos2::new(a.left() + r * 0.25, a.top() + r * 0.25)
}
