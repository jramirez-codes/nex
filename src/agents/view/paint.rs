//! The leaf painters of the Agents pane, each drawing one thing where `layout` put it: a
//! section header, the narrow layout's inset group, a row (its highlight and hairline, the
//! avatar with its status badge, its lines, a pipeline's step bar, an agent's pipeline
//! links, a team's chevron), the tree connectors, the host notices, the empty state, and
//! the colors behind them. The view's root decides what goes where and in what order;
//! these only paint.

use egui::{Align2, Color32, Painter, Pos2, Rect, Vec2};

use crate::agents::model::AgentKey;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::rows::{Badge, Row};
use crate::agents::view::{Frame, SIDE, ui_font};
use crate::ui::notice::{self, Notice};
use crate::ui::theme::{Theme, white_alpha};
use crate::ui::{icons, paint};

/// The status colors, from the mockup (Apple's dark-mode system colors).
pub(super) const ORANGE: Color32 = Color32::from_rgb(0xff, 0x9f, 0x0a);
pub(super) const GREEN: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);
pub(super) const PURPLE: Color32 = Color32::from_rgb(0xbf, 0x5a, 0xf2);
pub(super) const BLUE: Color32 = Color32::from_rgb(0x64, 0xd2, 0xff);

/// A badge's color: its dot's, its step segment's, its link dot's, its header count's.
pub(super) fn badge_color(b: Badge) -> Color32 {
    match b {
        Badge::Working => GREEN,
        Badge::NeedsYou => ORANGE,
        Badge::InReview => PURPLE,
        Badge::Done => BLUE,
        Badge::Queued | Badge::Idle => Color32::from_rgba_unmultiplied(235, 235, 245, 102),
    }
}

/// A section's header: its title, small, semibold and grey, left-aligned with the rows' text
/// of a top-level row (wide) or the group's inset (narrow).
pub(super) fn section_header(p: &Painter, r: Rect, title: &str, m: &Metrics, c: &Theme) {
    let _ = (p, r, title, m, c);
}

/// The narrow layout's inset group behind a section's rows: a rounded, faintly lighter
/// backing (12 pt corners, white at 5.5%).
pub(super) fn group_backing(p: &Painter, r: Rect) {
    let _ = (p, r);
}

/// How a row is drawn this frame, besides what it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct RowLook {
    /// It's the selected row: a rounded highlight (accent-tinted while `focused`).
    pub(super) selected: bool,
    pub(super) focused: bool,
    /// Under the pointer, 0 to 1: a fainter highlight.
    pub(super) hover: f32,
    /// A link was just followed to it, 1 fading to 0: an accent flash.
    pub(super) flash: f32,
    /// Draw its hairline ([`Placed::separator`]); not next to the selected row.
    pub(super) separator: bool,
    /// A team's top row: its chevron, 0 (closed, pointing right) to 1 (open, pointing
    /// down). `None`: no chevron.
    pub(super) open: Option<f32>,
    /// Pressed and held this many seconds: its cut-off lines scroll (see `reveal`).
    pub(super) held: Option<f64>,
    /// The link under it the keyboard is on, drawn selected.
    pub(super) link: Option<AgentKey>,
}

/// Where a drawn row takes clicks and hovers of its own (inside its rect, over its own
/// click).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RowHits {
    /// Its chevron's finger-sized box.
    pub(super) chevron: Option<Rect>,
    /// Each link's capsule, by the pipeline it goes to.
    pub(super) links: Vec<(AgentKey, Rect)>,
    /// Its `⎇ worktree`, and the full path to show on hover.
    pub(super) worktree: Option<(Rect, String)>,
    /// How far along its lines were drawn while held (0 while they fit; see `reveal`).
    pub(super) shifted: f32,
}

/// One row at `placed.rect` (already where the motion has it, scrolled): highlight,
/// hairline, avatar and badge, its lines (by its kind, wide or narrow), a pipeline's step
/// bar, its links, a team's chevron.
pub(super) fn row(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, look: &RowLook) -> RowHits {
    let _ = (f, p, placed, row, m, look);
    RowHits::default()
}

/// [`branch_slots`](crate::agents::view::layout::branch_slots)' connectors, moved by
/// `offset` (content to screen): the connector icon in each slot, a plain line where one
/// only runs on, on the pixel grid so the pieces of one line stack into a single column.
pub(super) fn branch_lines(p: &Painter, slots: &[(Rect, bool)], offset: Vec2) {
    let _ = (p, slots, offset);
}

/// The hosts that can't be watched, a quiet card each above the cards, fading in and out
/// (`notices` holds each with its presence). Returns the height they took, which eases with
/// them so the cards below glide rather than jump.
pub(super) fn host_notes(f: &Frame, p: &Painter, area: Rect, notices: &[(&Notice, f32)]) -> f32 {
    const GAP: f32 = 8.0;
    let width = (area.width() - 2.0 * SIDE).max(0.0);
    let mut y = area.top() + 6.0;
    for &(n, presence) in notices {
        let laid = notice::layout(p, n, width, f.theme);
        let r = Rect::from_min_size(Pos2::new(area.left() + SIDE, y), Vec2::new(width, laid.height));
        notice::paint(p, r, n, &laid, f.theme, presence);
        y += (laid.height + GAP) * presence;
    }
    if notices.iter().any(|&(_, presence)| presence < 1.0) {
        f.ui.ctx().request_repaint();
    }
    y - area.top()
}

/// Nothing to show: no agents running.
pub(super) fn empty_state(f: &Frame, p: &Painter, area: Rect) {
    let c = f.theme;
    let center = area.center() - Vec2::new(0.0, (area.height() * 0.08).min(36.0));
    let g = center - Vec2::new(0.0, 40.0);
    p.circle_filled(g, 28.0, white_alpha(10));
    icons::sparkle(p, g, 15.0, c.text_dim);
    p.text(center + Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, "No Agents Running", paint::bold(15.0), c.text_bright);
    let detail = "Start claude or codex in any pane to see it here.";
    paint::caption(
        p,
        Rect::from_center_size(center + Vec2::new(0.0, 28.0), Vec2::new((area.width() - 40.0).max(0.0), 18.0)),
        detail,
        ui_font(12.5),
        c.text_dim,
    );
}
