//! The leaf painters of the Agents pane, each drawing one thing where `layout` put it: a
//! section header, a team's glass card (its border, and the accent ring and glow while its
//! agent is on screen), a row (a member's highlight and Viewing mark, the avatar with its
//! status badge, its lines, a top row's Viewing pill, a pipeline's step bar, an agent's
//! pipeline links, a team's chevron), the tree connectors, the host notices, the empty
//! state, and the colors behind them. The view's root decides what goes where and in what
//! order; these only paint.

use egui::epaint::Shadow;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui_glass::Material;

use crate::agents::model::{AgentKey, AgentKind, Status, elapsed, tile_phase};
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::reveal;
use crate::agents::view::rows::{Badge, Meta, Row, RowKind, StepGroup};
use crate::agents::view::{Frame, SIDE, ui_font};
use crate::render::FONT_REGULAR;
use crate::ui::glide::Lerp;
use crate::ui::notice::{self, Notice};
use crate::ui::theme::{ACCENT, Theme, white_alpha};
use crate::ui::{icons, paint};

/// The Nerd Font's git-branch icon, before a worktree's name (as the Changes pane's branch).
const BRANCH_GLYPH: char = '\u{e725}';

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
    let x = if m.narrow { r.left() + 16.0 } else { r.left() + m.pad };
    p.text(Pos2::new(x, r.bottom() - 6.0), Align2::LEFT_BOTTOM, title, paint::bold(m.font_section), c.text_dim);
}

/// A card's corners.
pub(super) const CARD_RADIUS: u8 = 14;

/// How a team's card is drawn this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CardLook {
    /// Its top row is the selected one (or held down): the selection's glass is drawn over
    /// it apart (see [`selection_glass`]), and it's the only mark the card has; no accent
    /// border, ring or glow under or round it, even while its agent is on screen.
    pub(super) selected: bool,
    /// Under the pointer, 0 to 1: a deeper shadow, a lighter fill and a brighter border.
    pub(super) hover: f32,
    /// A link was just followed to it, 1 fading to 0: an accent flash.
    pub(super) flash: f32,
    /// Its agent is on screen, 0 to 1 of the way in, and `primary` (0 to 1) of the way from
    /// a neighbour pane's look to the focused pane's: an accent ring, and for the focused
    /// pane's a glow.
    pub(super) seen: f32,
    pub(super) primary: f32,
}

/// A team's card at `r`, as main's cards are: its glow while on screen in the focused pane,
/// a soft shadow, a faint fill, a light edge along its top, its border.
pub(super) fn card(p: &Painter, r: Rect, look: &CardLook) {
    if !look.selected {
        glow(p, r, CARD_RADIUS, look.seen * look.primary);
    }
    let hover = look.hover.min(1.0);
    let shadow = Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha((28.0 + 24.0 * hover) as u8) };
    p.add(shadow.as_shape(r, CARD_RADIUS));
    p.rect_filled(r, CARD_RADIUS, white_alpha((8.0 + 7.0 * hover) as u8));
    let inset = CARD_RADIUS as f32 + 2.0;
    p.line_segment([Pos2::new(r.left() + inset, r.top() + 1.0), Pos2::new(r.right() - inset, r.top() + 1.0)], Stroke::new(1.0_f32, white_alpha(14)));
    if look.flash > 0.0 {
        p.rect_filled(r, CARD_RADIUS, ACCENT.gamma_multiply(0.30 * look.flash.min(1.0)));
    }
    let (color, width) = card_border(look);
    // Inside the card, so no clip at its edge cuts it.
    p.rect_stroke(r, CARD_RADIUS, Stroke::new(width, color), StrokeKind::Inside);
}

/// The border a card has: the viewing ring while its agent is on screen, a hairline
/// otherwise, brighter under the pointer. Selected, only the hairline: the tinted glass over
/// it is the selection's one mark, so no blue edge doubles it.
pub(super) fn card_border(look: &CardLook) -> (Color32, f32) {
    let base = (Color32::lerp(white_alpha(14), white_alpha(30), look.hover.min(1.0)), 1.0);
    if look.selected { base } else { ring_over(base, look.seen, look.primary) }
}

/// The glass the selection is made of: light glass tinted the accent, a bright rim and
/// what's behind it bent at its edge. It's the selection's only mark.
pub(super) fn selection_material() -> Material {
    Material {
        tint: ACCENT.gamma_multiply(0.30),
        body: 0.05,
        glow: 0.12,
        highlight: 0.22,
        highlight_height: 0.45,
        rim_far: 0.5,
        shadow: 0.10,
        ..Material::CLEAR
    }
}

/// The selection at `r` (`radius` round): a piece of accent-tinted Liquid Glass over its
/// card, the card's content painted on it after; where glass can't draw, a translucent
/// accent fill, with no border.
pub(super) fn selection_glass(p: &Painter, r: Rect, radius: f32) {
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, radius, &selection_material());
    } else {
        p.rect_filled(r, radius, selection_fill());
    }
}

/// The selection's flat fill (where glass can't draw).
pub(super) fn selection_fill() -> Color32 {
    ACCENT.gamma_multiply(0.24)
}

/// The ring a viewed card or row heads for: full for the focused pane's, fainter for a
/// neighbour pane's.
fn ring(primary: f32) -> (Color32, f32) {
    (Color32::lerp(ACCENT.gamma_multiply(0.35), ACCENT.gamma_multiply(0.75), primary), f32::lerp(1.0, 1.5, primary))
}

/// `base`, `seen` of the way to the viewing ring.
fn ring_over(base: (Color32, f32), seen: f32, primary: f32) -> (Color32, f32) {
    let (color, width) = ring(primary);
    (Color32::lerp(base.0, color, seen), f32::lerp(base.1, width, seen))
}

/// The soft accent glow round what's on screen in the focused pane (`r`, `radius` round),
/// `t` (0 to 1) of the way in.
fn glow(p: &Painter, r: Rect, radius: u8, t: f32) {
    if t <= 0.01 {
        return;
    }
    let shadow = Shadow { offset: [0, 0], blur: 18, spread: 1, color: ACCENT.gamma_multiply(0.22 * t) };
    p.add(shadow.as_shape(r, radius));
}

/// The Viewing pill's height, and its icon's size.
const PILL_H: f32 = 20.0;
const PILL_ICON: f32 = 13.0;
/// Less than this left for a top row's name, the pill keeps only its icon.
const NAME_ROOM_MIN: f32 = 90.0;

/// What the Viewing pill says: `Viewing` with an eye, or `Pinned` with a pin when the pane
/// showing it is pinned.
pub(super) fn pill_word(pinned: bool) -> &'static str {
    if pinned { "Pinned" } else { "Viewing" }
}

/// The Viewing pill ending at `right`, centred on `y`, `look.seen` of the way in; only its
/// icon when with its word it would leave the name less than [`NAME_ROOM_MIN`] from
/// `name_x`. Returns where the name must stop.
fn viewing_pill(p: &Painter, right: f32, y: f32, look: &RowLook, name_x: f32) -> f32 {
    let word = pill_word(look.pinned);
    let ink = Color32::lerp(ACCENT.gamma_multiply(0.7), ACCENT, look.primary).gamma_multiply(look.seen);
    let galley = p.layout_no_wrap(word.into(), paint::bold(11.0), ink);
    let full = 8.0 + PILL_ICON + 5.0 + galley.size().x + 9.0;
    let compact = right - full - 8.0 - name_x < NAME_ROOM_MIN;
    let w = if compact { PILL_H + 4.0 } else { full };
    let r = Rect::from_min_size(Pos2::new(right - w, y - PILL_H / 2.0), Vec2::new(w, PILL_H));
    if look.seen <= 0.01 {
        return right;
    }
    p.rect_filled(r, PILL_H / 2.0, Color32::lerp(white_alpha(12), ACCENT.gamma_multiply(0.16), look.primary).gamma_multiply(look.seen));
    let icon_x = if compact { r.center().x } else { r.left() + 8.0 + PILL_ICON / 2.0 };
    let icon = Rect::from_center_size(Pos2::new(icon_x, y), Vec2::splat(PILL_ICON));
    if look.pinned {
        icons::icon_pin(p, icon, ink);
    } else {
        icons::icon_eye(p, icon, ink, look.primary >= 0.5);
    }
    if !compact {
        p.galley(Pos2::new(icon.right() + 5.0, y - galley.size().y / 2.0), galley, ink);
    }
    right - (right - r.left()) * look.seen
}

/// How a row is drawn this frame, besides what it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct RowLook {
    /// It's the selected row: a member's rounded highlight (accent-tinted while `focused`);
    /// a top row's is its card's ([`CardLook`]).
    pub(super) selected: bool,
    pub(super) focused: bool,
    /// Under the pointer, 0 to 1: a member's fainter highlight.
    pub(super) hover: f32,
    /// A link was just followed to it, 1 fading to 0: a member's accent flash.
    pub(super) flash: f32,
    /// Its agent is on screen, 0 to 1 of the way in, `primary` (0 to 1) of the way to the
    /// focused pane's look, and `pinned` when the pane showing it is pinned: a top row's
    /// Viewing pill (`Pinned` with a pin), a member's ring and eye.
    pub(super) seen: f32,
    pub(super) primary: f32,
    pub(super) pinned: bool,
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
    /// Its worktree (branch glyph and short name), and the full path to show on hover.
    pub(super) worktree: Option<(Rect, String)>,
    /// How far along its lines were drawn while held (0 while they fit; see `reveal`).
    pub(super) shifted: f32,
}

/// One row at `placed.rect` (already where the motion has it, scrolled), on its team's card:
/// a member's highlight and Viewing mark, avatar and badge, a top row's Viewing pill, its lines (by its kind, wide or narrow), a pipeline's step
/// bar, its links, a team's chevron.
pub(super) fn row(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, look: &RowLook) -> RowHits {
    let c = f.theme;
    let r = placed.rect;
    let member = row.parent.is_some();
    if member {
        highlight(p, member_rect(r), look);
    }
    // A sleeping agent's row is half as bright.
    let mut quiet = p.clone();
    if row.agent.asleep() {
        quiet.multiply_opacity(0.5);
    }
    let p = &quiet;
    avatar(f, p, placed, row);

    let mut hits = RowHits::default();
    let mut right = r.right() - m.pad;
    if let Some(open) = look.open {
        let at = Pos2::new(right - 6.0, placed.avatar.center().y);
        chevron(p, at, open, c.text_dim);
        hits.chevron = Some(Rect::from_center_size(at, Vec2::splat(32.0)));
        right -= 22.0;
    }
    let ys = line_ys(row.kind, m.narrow);
    let at = |i: usize| Pos2::new(placed.text_x, r.top() + ys[i]);
    let age = if row.badge == Badge::Queued { "Queued".to_owned() } else { elapsed(f.now.saturating_duration_since(row.agent.since)) };
    let age = p.layout_no_wrap(age, ui_font(m.font3), c.text_dim);
    let age_x = right - age.size().x;
    p.galley(Pos2::new(age_x, r.top() + ys[0] - age.size().y / 2.0), age, c.text_dim);
    let mut name_end = age_x - 8.0;
    if look.seen > 0.01 {
        if member {
            // A member's eye (or pin), left of its age.
            let at = Pos2::new(name_end - 6.0, r.top() + ys[0]);
            let ink = Color32::lerp(ACCENT.gamma_multiply(0.65), ACCENT, look.primary).gamma_multiply(look.seen);
            let icon = Rect::from_center_size(at, Vec2::splat(12.0));
            if look.pinned {
                icons::icon_pin(p, icon, ink)
            } else {
                icons::icon_eye(p, icon, ink, look.primary >= 0.5)
            }
            name_end -= 18.0 * look.seen;
        } else {
            name_end = viewing_pill(p, name_end, r.top() + ys[0], look, placed.text_x) - 8.0 * look.seen;
        }
    }
    let room1 = (name_end - placed.text_x).max(0.0);
    let room = (right - placed.text_x).max(0.0);

    let task_color = if row.badge == Badge::NeedsYou { ORANGE } else { c.text };
    let name = || Piece::new(row.name.clone(), paint::bold(m.font1), c.text_bright, 0.0);
    let task = |lead: f32| row.task.as_ref().map(|t| Piece::new(t.clone(), ui_font(m.font2), task_color, lead));
    let mut shifted = 0.0_f32;
    let mut draw = |pieces: &[Piece], i: usize, room: f32| {
        let (off, rects) = line(f, p, at(i), pieces, room, look.held);
        shifted = shifted.max(off);
        rects
    };
    match row.kind {
        RowKind::Pipeline => {
            let mut l1 = vec![name()];
            let wt = push_meta(f, row, &mut l1, 12.0, 6.0);
            let rects = draw(&l1, 0, room1);
            if let Some(t) = task(0.0) {
                draw(&[t], 1, room);
            }
            hits.worktree = worktree_hit(wt, &rects);
            bars(f, p, placed, row, m, right);
        }
        RowKind::Agent => {
            // A top row with no task (asleep, or idle at a bare prompt) says its name on line
            // 2 as well; a title too long for line 1 runs on into line 2 instead, whole.
            let wraps = row.parent.is_none() && row.agent.task.is_none() && look.held.is_none();
            let one = p.layout_no_wrap(row.name.clone(), paint::bold(m.font1), c.text_bright);
            if wraps && one.size().x > room1 {
                wrapped_title(p, at(0), &row.name, paint::bold(m.font1), c.text_bright, room1, ys[1] - ys[0]);
            } else {
                draw(&[name()], 0, room1);
                if let Some(t) = task(0.0) {
                    draw(&[t], 1, room);
                }
            }
            let mut l3 = Vec::new();
            let wt = push_meta(f, row, &mut l3, m.font3, 0.0);
            let rects = draw(&l3, 2, room);
            hits.worktree = worktree_hit(wt, &rects);
        }
        RowKind::Sub if !m.narrow => {
            let mut l1 = vec![name()];
            l1.extend(task(6.0));
            draw(&l1, 0, room1);
            let mut l2 = Vec::new();
            let wt = push_meta(f, row, &mut l2, m.font3, 0.0);
            let rects = draw(&l2, 1, room);
            hits.worktree = worktree_hit(wt, &rects);
        }
        RowKind::Sub => {
            draw(&[name()], 0, room1);
            if let Some(t) = task(0.0) {
                draw(&[t], 1, room);
            }
        }
    }
    hits.shifted = shifted;
    if !row.links.is_empty() {
        // In the band at the row's foot the layout keeps for them, whatever its lines.
        let top = r.bottom() - m.links_h + (m.links_h - LINK_H) / 2.0 - 2.0;
        hits.links = links(f, p, row, look, placed.text_x, top, r.right() - m.pad, placed.links);
    }
    hits
}

/// The worktree piece `wt` (its index and full path) among a line's `rects`, if any of it is
/// in view.
fn worktree_hit(wt: Option<(usize, String)>, rects: &[Rect]) -> Option<(Rect, String)> {
    let (i, path) = wt?;
    rects.get(i).filter(|r| r.width() > 0.0).map(|r| (*r, path))
}

/// Where each line's centre is from its row's top (see [`row`]): line 1, 2 and 3.
fn line_ys(kind: RowKind, narrow: bool) -> [f32; 3] {
    match (kind, narrow) {
        (RowKind::Pipeline, false) => [19.0, 37.5, 0.0],
        (RowKind::Pipeline, true) => [21.0, 41.0, 0.0],
        (RowKind::Agent, false) => [19.0, 37.0, 55.0],
        (RowKind::Agent, true) => [21.0, 41.0, 61.0],
        (RowKind::Sub, false) => [15.0, 32.5, 0.0],
        (RowKind::Sub, true) => [18.0, 37.0, 0.0],
    }
}

/// Where a member's highlight and Viewing ring go: its row, inset inside its team's card.
/// How round a member's highlight (and the selection's glass on it) is.
pub(super) const MEMBER_RADIUS: u8 = 10;

pub(super) fn member_rect(r: Rect) -> Rect {
    r.shrink2(Vec2::new(4.0, 1.5))
}

/// A member's highlight (selected, hovered), the flash of a followed link over it, and its
/// Viewing glow and ring while it's on screen.
fn highlight(p: &Painter, r: Rect, look: &RowLook) {
    let radius = MEMBER_RADIUS;
    // Selected, the tinted glass is its only mark: no ring or glow as well.
    if look.seen > 0.01 && !look.selected {
        glow(p, r, radius, look.seen * look.primary);
        let (color, width) = ring_over((Color32::TRANSPARENT, 0.0), look.seen, look.primary);
        p.rect_stroke(r, radius, Stroke::new(width, color), StrokeKind::Inside);
    }
    // The selection itself is the glass drawn under the row (see `selection_glass`).
    if !look.selected && look.hover > 0.0 {
        p.rect_filled(r, radius, white_alpha((15.0 * look.hover.min(1.0)) as u8));
    }
    if look.flash > 0.0 {
        p.rect_filled(r, radius, ACCENT.gamma_multiply(0.32 * look.flash.min(1.0)));
    }
}

/// Where a pipeline row's tile is in its motion: it moves while the run works, as its badge
/// says ([`Group::run_status`](crate::agents::group::Group::run_status)), not by its team's
/// status, which a stage that finished unseen turns Done while the others work.
pub(super) fn run_phase(row: &Row, animate: bool, time: f64) -> Option<f32> {
    let status = if row.badge == Badge::Working { Status::Working } else { Status::Idle };
    tile_phase(AgentKind::Pipeline, status, animate, time)
}

/// The row's avatar, with its status badge on the corner.
fn avatar(f: &Frame, p: &Painter, placed: &Placed, row: &Row) {
    let a = placed.avatar;
    match row.kind {
        RowKind::Pipeline => icons::app_tile(p, a, icons::PIPELINE_PROCESS, row.agent.mark.as_deref(), run_phase(row, f.animate, f.time)),
        _ => icons::app_avatar(p, a, row.agent.kind.process(), row.agent.mark.as_deref()),
    }
    let size = if row.kind == RowKind::Sub { 12.0 } else { 14.0 };
    let at = Pos2::new(a.right() + 3.0 - size / 2.0, a.bottom() + 3.0 - size / 2.0);
    p.circle_filled(at, size / 2.0, Color32::from_rgb(0x26, 0x24, 0x2c));
    let color = badge_color(row.badge);
    match row.badge {
        Badge::Working => {
            let breath = if f.animate { 0.675 + 0.325 * (std::f64::consts::TAU * f.time / 2.4).cos() as f32 } else { 1.0 };
            p.circle_filled(at, 4.0, color.gamma_multiply(breath));
        }
        Badge::NeedsYou | Badge::InReview => {
            p.circle_filled(at, 4.0, color);
        }
        Badge::Idle => {
            p.circle_filled(at, 4.0, white_alpha(102));
        }
        Badge::Queued => {
            p.circle_stroke(at, 2.8, Stroke::new(1.4_f32, white_alpha(128)));
        }
        Badge::Done => icons::check(p, at, 1.2, Stroke::new(1.5_f32, color), 1.0),
    }
}

/// A piece of a line: some text, a little apart from the one before.
struct Piece {
    text: String,
    font: FontId,
    color: Color32,
    /// Space before it.
    lead: f32,
}

impl Piece {
    fn new(text: impl Into<String>, font: FontId, color: Color32, lead: f32) -> Piece {
        Piece { text: text.into(), font, color, lead }
    }
}

/// Adds the row's meta pieces to `out`, joined with ` · `, the first `lead` after what's
/// there. Returns where its worktree is among `out` and its full path.
fn push_meta(f: &Frame, row: &Row, out: &mut Vec<Piece>, size: f32, lead: f32) -> Option<(usize, String)> {
    let c = f.theme;
    let font = ui_font(size);
    let mut worktree = None;
    for (i, meta) in row.meta.iter().enumerate() {
        let lead = if i == 0 { lead } else { 0.0 };
        if i > 0 {
            out.push(Piece::new(" · ", font.clone(), c.text_dim, 0.0));
        }
        match meta {
            Meta::Text(t) => out.push(Piece::new(t.clone(), font.clone(), c.text_dim, lead)),
            Meta::From(n) => {
                out.push(Piece::new("from ", font.clone(), c.text_dim, lead));
                out.push(Piece::new(n.clone(), font.clone(), c.text, 0.0));
            }
            Meta::Shell => out.push(Piece::new("from a shell", font.clone(), c.text_dim, lead)),
            Meta::Worktree { short, path } => {
                worktree = Some((out.len(), path.clone()));
                // The grid's font: monospace, and its Nerd Font fallback has the branch glyph.
                let mono = FontId::new(size - 0.5, FontFamily::Name(FONT_REGULAR.into()));
                out.push(Piece::new(format!("{BRANCH_GLYPH} {short}"), mono, c.text_dim, lead));
            }
            Meta::Tab(t) => {
                let color = if f.viewing.of(&row.agent).is_some() { ACCENT } else { c.text_dim };
                out.push(Piece::new(format!("Tab {}", t + 1), font.clone(), color, lead));
            }
        }
    }
    worktree
}

/// A line of `pieces` centred on `at.y` from `at.x`, in `room` points: cut short with an
/// ellipsis only where it's too long for its room, or, while it's held (`held` seconds), drawn whole and scrolled as far as
/// [`reveal::offset`] says. Returns how far it scrolled, and each piece's rect (cut to the
/// room).
fn line(f: &Frame, p: &Painter, at: Pos2, pieces: &[Piece], room: f32, held: Option<f64>) -> (f32, Vec<Rect>) {
    let galleys: Vec<_> = pieces.iter().map(|q| p.layout_no_wrap(q.text.clone(), q.font.clone(), q.color)).collect();
    let total: f32 = pieces.iter().zip(&galleys).map(|(q, g)| q.lead + g.size().x).sum();
    let bounds = Rect::from_x_y_ranges(at.x..=at.x + room, p.clip_rect().y_range());
    let rect_of = |x: f32, size: Vec2| Rect::from_min_size(Pos2::new(x, at.y - size.y / 2.0), size).intersect(bounds);
    let mut rects = Vec::with_capacity(pieces.len());
    if let Some(held) = held.filter(|_| total > room) {
        let off = reveal::offset(held, total - room, f.animate);
        let cp = p.with_clip_rect(p.clip_rect().intersect(bounds));
        let mut x = at.x - off;
        for (q, g) in pieces.iter().zip(galleys) {
            x += q.lead;
            let size = g.size();
            cp.galley(Pos2::new(x, at.y - size.y / 2.0), g, q.color);
            rects.push(rect_of(x, size));
            x += size.x;
        }
        return (off, rects);
    }
    let mut x = at.x;
    for (q, g) in pieces.iter().zip(galleys) {
        x += q.lead;
        let left = at.x + room - x;
        if left > 0.0 {
            let g = if g.size().x <= left { g.clone() } else { elided(p, q, left) };
            p.galley(Pos2::new(x, at.y - g.size().y / 2.0), g, q.color);
        }
        rects.push(rect_of(x, g.size()));
        x += g.size().x;
    }
    (0.0, rects)
}

/// `text` over two lines `pitch` apart from `first` (line 1's left centre), broken at a
/// word to fit `width`: an ellipsis only if it's too long even for two.
fn wrapped_title(p: &Painter, first: Pos2, text: &str, font: FontId, color: Color32, width: f32, pitch: f32) {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: 2, break_anywhere: false, overflow_character: Some('\u{2026}') };
    job.sections[0].format.line_height = Some(pitch);
    let g = p.layout_job(job);
    p.galley(Pos2::new(first.x, first.y - pitch / 2.0), g, color);
}

/// `q` laid out to fit `width`, its end cut off with an ellipsis.
fn elided(p: &Painter, q: &Piece, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(q.text.clone(), q.font.clone(), q.color);
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    p.layout_job(job)
}

/// A disclosure chevron at `at`, 9 points tall, turning from › (`open` 0) to ⌄ (`open` 1).
fn chevron(p: &Painter, at: Pos2, open: f32, color: Color32) {
    let (s, c) = (open.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin_cos();
    let rot = |v: Vec2| at + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c);
    let stroke = Stroke::new(1.6_f32, color);
    let tip = rot(Vec2::new(2.0, 0.0));
    p.line_segment([rot(Vec2::new(-1.8, -4.0)), tip], stroke);
    p.line_segment([tip, rot(Vec2::new(-1.8, 4.0))], stroke);
}

/// A pipeline row's step bar and its labels, from the text's left to `right` less its margin.
fn bars(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, right: f32) {
    let c = f.theme;
    let top = placed.rect.top() + if m.narrow { 57.0 } else { 53.0 };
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
pub(super) fn label_rooms(groups: &[Rect], right: f32) -> Vec<f32> {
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
pub(super) fn step_bar(r: Rect, stages: &[usize]) -> Vec<(Rect, Vec<Rect>)> {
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

/// A link capsule's height.
const LINK_H: f32 = 22.0;
/// The room between two link capsules.
const LINK_GAP: f32 = 6.0;

/// A link capsule's width around a name `name_w` wide: its tile, the name and its dot.
fn link_w(name_w: f32) -> f32 {
    4.0 + 15.0 + 6.0 + name_w + 6.0 + 6.0 + 9.0
}

fn link_font() -> FontId {
    ui_font(11.5)
}

/// How many of `row`'s links fit in a row of capsules from `x` to `right`: the ones drawn,
/// and the only ones the keys stop on.
pub(super) fn links_fit(p: &Painter, row: &Row, x: f32, right: f32) -> usize {
    let mut x = x;
    let mut n = 0;
    for link in &row.links {
        let w = link_w(p.layout_no_wrap(link.name.clone(), link_font(), Color32::WHITE).size().x);
        if x + w > right {
            break;
        }
        x += w + LINK_GAP;
        n += 1;
    }
    n
}

/// An agent's links to the pipelines it started: capsules in a row from `x` at `top`, the
/// first `shown` of them (see [`links_fit`]), and no more than fit before `right`. Each drawn
/// one's rect, by its pipeline.
#[allow(clippy::too_many_arguments)]
fn links(f: &Frame, p: &Painter, row: &Row, look: &RowLook, x: f32, top: f32, right: f32, shown: usize) -> Vec<(AgentKey, Rect)> {
    let c = f.theme;
    let mut hits = Vec::new();
    let mut x = x;
    for link in row.links.iter().take(shown) {
        let name = p.layout_no_wrap(link.name.clone(), link_font(), c.text);
        let w = link_w(name.size().x);
        if x + w > right {
            break;
        }
        let cap = Rect::from_min_size(Pos2::new(x, top), Vec2::new(w, LINK_H));
        p.rect_filled(cap, 11, white_alpha(15));
        p.rect_stroke(cap, 11, Stroke::new(1.0_f32, white_alpha(15)), StrokeKind::Inside);
        if look.link == Some(link.pipeline) {
            p.rect_stroke(cap, 11, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
        }
        let tile = Rect::from_center_size(Pos2::new(cap.left() + 4.0 + 7.5, cap.center().y), Vec2::splat(15.0));
        icons::app_tile(p, tile, icons::PIPELINE_PROCESS, None, None);
        let nx = tile.right() + 6.0;
        p.galley(Pos2::new(nx, cap.center().y - name.size().y / 2.0), name.clone(), c.text);
        p.circle_filled(Pos2::new(nx + name.size().x + 6.0 + 3.0, cap.center().y), 3.0, badge_color(link.badge));
        hits.push((link.pipeline, cap));
        x += w + LINK_GAP;
    }
    hits
}

/// [`branch_slots`](crate::agents::view::layout::branch_slots)' connectors, moved by
/// `offset` (content to screen): the connector icon in each slot, a plain line where one
/// only runs on, on the pixel grid so the pieces of one line stack into a single column.
pub(super) fn branch_lines(p: &Painter, slots: &[(Rect, bool)], offset: Vec2) {
    let color = white_alpha(46);
    for &(r, last) in slots {
        let r = r.translate(offset);
        if r.width() <= 0.0 {
            icons::icon_branch_run(p, r.left(), r.top(), r.bottom(), color);
        } else {
            icons::icon_branch(p, r, color, last);
        }
    }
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
