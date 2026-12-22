//! The leaf painters of the Agents pane, each drawing one thing where `layout` put it: a
//! section header, a team's glass card (its border, and the accent ring and glow while its
//! agent is on screen), a row (a member's highlight and Viewing mark, the avatar with its
//! status badge, its lines, a top row's Viewing pill, a pipeline's step bar, an agent's
//! pipeline links, a team's chevron), the tree connectors, the host notices (laid out
//! first, then painted over the list), the empty state, and the colors behind them. The view's root decides what goes where and in what
//! order; these only paint.

pub(in crate::agents::view) mod connectors;
pub(in crate::agents::view) mod text;
pub(in crate::agents::view) mod titles;

use std::cell::Cell;
use std::collections::HashSet;
use std::time::Instant;

use egui::epaint::Shadow;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::agents::model::Viewing;
use crate::agents::model::{AgentKey, AgentKind, Status, elapsed, tile_phase};
use crate::agents::view::layout::{self, Metrics, Placed};
use crate::agents::view::paint::connectors::Mark;
use crate::agents::view::rows::{Badge, Meta, Row, RowKind, Rows, Section, StepGroup};
use crate::agents::view::state::reveal;
use crate::agents::view::{Frame, SIDE, ui_font};
use crate::render::FONT_REGULAR;
use crate::ui::glide::Lerp;
use crate::ui::notice::{self, Notice};
use crate::ui::theme::{Theme, white_alpha};
use crate::ui::{icons, paint};

/// The Nerd Font's git-branch icon, before a worktree's name (as the Changes pane's branch).
const BRANCH_GLYPH: char = '\u{e725}';

/// The status colors, from the mockup (Apple's dark-mode system colors).
pub(super) const ORANGE: Color32 = Color32::from_rgb(0xff, 0x9f, 0x0a);
pub(super) const GREEN: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);
pub(super) const PURPLE: Color32 = Color32::from_rgb(0xbf, 0x5a, 0xf2);
pub(super) const BLUE: Color32 = Color32::from_rgb(0x64, 0xd2, 0xff);
pub(super) const RED: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);

/// A badge's color: its dot's, its step segment's, its link dot's, its header count's.
pub(super) fn badge_color(b: Badge) -> Color32 {
    match b {
        Badge::Working => GREEN,
        Badge::NeedsYou => ORANGE,
        Badge::InReview => PURPLE,
        Badge::Done => BLUE,
        Badge::Failed => RED,
        Badge::Queued | Badge::Idle => Color32::from_rgba_unmultiplied(235, 235, 245, 102),
    }
}

/// A section's header: its glyph in its color, then its title, bold and grey, as large as a
/// card's name, left-aligned with the cards' content (wide) or the group's inset (narrow).
/// Returns the glyph's rect.
pub(super) fn section_header(p: &Painter, r: Rect, section: Section, m: &Metrics, c: &Theme) -> Rect {
    let x = if m.narrow { r.left() + 16.0 } else { r.left() + m.pad };
    let title = p.layout_no_wrap(section.title().into(), paint::bold(m.font_section), c.text_dim);
    let baseline = r.bottom() - 9.0;
    let size = (m.font_section + 4.0).round();
    let icon = Rect::from_min_size(Pos2::new(x, baseline - title.size().y / 2.0 - size / 2.0), Vec2::splat(size));
    let (glyph, color) = section_glyph(section);
    icons::icon_section(p, icon, color, glyph);
    p.galley(Pos2::new(icon.right() + 6.0, baseline - title.size().y), title, c.text_dim);
    icon
}

/// A section's glyph and its color: its status's (a pipeline tile's for Pipelines).
pub(super) fn section_glyph(section: Section) -> (icons::SectionGlyph, Color32) {
    use icons::SectionGlyph as G;
    match section {
        Section::Pipelines => (G::Pipelines, crate::ui::tile::tile_color(icons::PIPELINE_PROCESS)),
        Section::Status(Status::NeedsYou) => (G::NeedsYou, badge_color(Badge::NeedsYou)),
        Section::Status(Status::Working) => (G::Working, badge_color(Badge::Working)),
        Section::Status(Status::Done) => (G::Done, badge_color(Badge::Done)),
        Section::Status(Status::Idle) => (G::Idle, badge_color(Badge::Idle)),
    }
}

/// A card's corners.
pub(super) const CARD_RADIUS: u8 = 14;

/// How a team's card is drawn this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CardLook {
    /// Under the pointer, 0 to 1: a deeper shadow, a lighter fill and a brighter border.
    pub(super) hover: f32,
}

/// A team's card at `r`, as main's cards are: a soft shadow, a faint fill, a light edge
/// along its top, its border. Whatever marks it (selected, on screen) is the tinted glass
/// drawn over it apart ([`glass`]): a card itself has no accent in any state.
pub(super) fn card(p: &Painter, r: Rect, look: &CardLook) {
    let hover = look.hover.min(1.0);
    let shadow = Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha((28.0 + 24.0 * hover) as u8) };
    p.add(shadow.as_shape(r, CARD_RADIUS));
    p.rect_filled(r, CARD_RADIUS, white_alpha((8.0 + 7.0 * hover) as u8));
    let inset = CARD_RADIUS as f32 + 2.0;
    p.line_segment([Pos2::new(r.left() + inset, r.top() + 1.0), Pos2::new(r.right() - inset, r.top() + 1.0)], Stroke::new(1.0_f32, white_alpha(14)));
    let (color, width) = card_border(look);
    // Inside the card, so no clip at its edge cuts it.
    p.rect_stroke(r, CARD_RADIUS, Stroke::new(width, color), StrokeKind::Inside);
}

/// A card's border: a white hairline, brighter under the pointer.
pub(super) fn card_border(look: &CardLook) -> (Color32, f32) {
    (Color32::lerp(white_alpha(14), white_alpha(30), look.hover.min(1.0)), 1.0)
}

/// How strong the glass is on what's highlighted at rest (selected, or on screen in the
/// focused pane), on what's held down, and on what's on screen in another pane.
pub(super) const GLASS_FULL: f32 = 1.0;
pub(super) const GLASS_PRESSED: f32 = 1.15;
pub(super) const GLASS_FAINT: f32 = 0.4;

/// The glass at `r` (`radius` round), `strength` strong: a piece of accent-tinted Liquid
/// Glass over its card or row, its content painted on it after; where glass can't draw, a
/// translucent accent fill as strong, with no border.
pub(super) fn glass(p: &Painter, r: Rect, radius: f32, strength: f32, accent: Color32) {
    if strength <= 0.01 {
        return;
    }
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, radius, &crate::ui::glass::agents_highlight(accent, strength));
    } else {
        p.rect_filled(r, radius, glass_fill(accent, strength));
    }
}

/// The glass's flat fill (where glass can't draw), `accent` tinted, `strength` strong.
pub(super) fn glass_fill(accent: Color32, strength: f32) -> Color32 {
    accent.gamma_multiply((0.24 * strength).min(0.36))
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
    let ink = viewing_ink(look);
    let galley = p.layout_no_wrap(word.into(), paint::bold(11.0), ink);
    let full = 8.0 + PILL_ICON + 5.0 + galley.size().x + 9.0;
    let compact = right - full - 8.0 - name_x < NAME_ROOM_MIN;
    let w = if compact { PILL_H + 4.0 } else { full };
    let r = Rect::from_min_size(Pos2::new(right - w, y - PILL_H / 2.0), Vec2::new(w, PILL_H));
    if look.seen <= 0.01 {
        return right;
    }
    p.rect_filled(r, PILL_H / 2.0, white_alpha(16).gamma_multiply(look.seen));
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

/// The Viewing mark's ink (a pill's or a member's eye): white, brighter for the focused
/// pane's; the glass under its card is the only accent.
fn viewing_ink(look: &RowLook) -> Color32 {
    Color32::lerp(white_alpha(150), white_alpha(235), look.primary).gamma_multiply(look.seen)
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
}

/// Where a drawn row takes clicks and hovers of its own (inside its rect, over its own
/// click).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowHits {
    /// Its chevron's finger-sized box.
    pub(super) chevron: Option<Rect>,
    /// Its ⋮ (more) button's finger-sized box: a note's row.
    pub(super) more: Option<Rect>,
    /// Its worktree (branch glyph and short name), and the full path to show on hover.
    pub(super) worktree: Option<(Rect, String)>,
    /// How far along its lines were drawn while held (0 while they fit; see `reveal`).
    pub(super) shifted: f32,
    /// Its age label's rect (or `Queued`'s), centred on its avatar's centre like the chevron.
    pub(super) age: Rect,
}

impl Default for RowHits {
    fn default() -> Self {
        RowHits { chevron: None, more: None, worktree: None, shifted: 0.0, age: Rect::NOTHING }
    }
}

/// One row at `placed.rect` (already where the motion has it, scrolled), on its team's card:
/// a member's highlight and Viewing mark, avatar and badge, a top row's Viewing pill, its
/// lines (by its kind, wide or narrow), a pipeline's step bar, a team's chevron. Its age sits
/// at its avatar's centre, level with the chevron.
pub(super) fn row(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, look: &RowLook) -> RowHits {
    let c = f.theme;
    let r = placed.rect;
    let member = row.parent.is_some();
    if member {
        highlight(p, member_rect(r, placed.last), look);
    }
    if row.kind.is_note() {
        return note_row(f, p, placed, row, m, look);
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
    // A top agent row with nothing for line 2 is shorter ([`layout::row_height`]): its
    // name, then its meta line.
    let ys: Vec<f32> = if row.kind == RowKind::Pipeline {
        pipeline_ys(m).to_vec()
    } else {
        let mut ys = layout::line_ys(row.kind, m, r.height());
        ys.resize(3, *ys.last().unwrap_or(&0.0));
        ys
    };
    let name_end = title_end(f, p, placed, row, look, m, right, placed.avatar.center().y, &mut hits);
    let (shifted, worktree) = text_lines(f, p, placed, row, look, m, &ys, right, name_end);
    hits.worktree = worktree;
    hits.shifted = shifted;
    hits
}

/// A Notes group's row (Notes, a note, `+ New note`): its tile, its name and meta line, and on
/// the right the Notes row's chevron or a note's ⋮ (more) button. Highlighted as a member is;
/// no badge.
fn note_row(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, look: &RowLook) -> RowHits {
    let c = f.theme;
    let r = placed.rect;
    let a = placed.avatar;
    let mut hits = RowHits::default();
    let mut right = r.right() - m.pad;
    match row.kind {
        RowKind::NewNote => {
            icons::icon_note_new(p, a, c.text_dim);
            let galley = p.layout_no_wrap(row.name.clone(), ui_font(m.font2), c.text_dim);
            let at = Pos2::new(placed.text_x, a.center().y - galley.size().y / 2.0);
            p.galley(at, galley, c.text_dim);
            return hits;
        }
        kind => {
            p.rect_filled(a, 6.0, Color32::from_gray(58));
            let ink = c.text.gamma_multiply(0.85);
            let glyph = a.shrink(6.0);
            if kind == RowKind::NotesGroup {
                icons::icon_note_stack(p, glyph, ink);
            } else {
                icons::icon_note_page(p, glyph, ink);
            }
        }
    }
    // Centred on the tile: a card's last notes row can end short of its rect's middle.
    let ys = layout::line_ys(row.kind, m, 2.0 * (a.center().y - r.top()));
    let y1 = r.top() + ys[0];
    let y2 = r.top() + ys.get(1).copied().unwrap_or(ys[0]);
    if let Some(open) = look.open {
        let at = Pos2::new(right - 6.0, a.center().y);
        chevron(p, at, open, c.text_dim);
        hits.chevron = Some(Rect::from_center_size(at, Vec2::splat(32.0)));
        right -= 22.0;
    }
    if row.kind == RowKind::Note {
        let at = Pos2::new(right - 6.0, a.center().y);
        icons::icon_more_vertical(p, Rect::from_center_size(at, Vec2::splat(9.0)), c.text_dim);
        hits.more = Some(Rect::from_center_size(at, Vec2::splat(32.0)));
        right -= 22.0;
    }
    // No age: the name runs to the chevron's or ⋮'s room, or the row's right edge.
    let name_end = right;
    let name = Piece::new(row.name.clone(), paint::bold(m.font1), c.text_bright, 0.0);
    let (off, _) = line(f, p, Pos2::new(placed.text_x, y1), &[name], (name_end - placed.text_x).max(0.0), look.held);
    let mut meta = Vec::new();
    push_meta(f, row, &mut meta, m.font3, 0.0);
    let (off2, _) = line(f, p, Pos2::new(placed.text_x, y2), &meta, (right - placed.text_x).max(0.0), look.held);
    hits.shifted = off.max(off2);
    hits
}

/// The right side of a row, at its avatar's centre `y` rather than on its title line: the age
/// (or `Queued`) right-aligned at `right` (its rect goes to `hits.age`), then a member's eye or
/// pin, or a top row's Viewing pill, left of it, all centred on `y`. Returns where the lines
/// beside it must stop.
#[allow(clippy::too_many_arguments)]
fn title_end(f: &Frame, p: &Painter, placed: &Placed, row: &Row, look: &RowLook, m: &Metrics, right: f32, y: f32, hits: &mut RowHits) -> f32 {
    let c = f.theme;
    let member = row.parent.is_some();
    let age = if row.badge == Badge::Queued { "Queued".to_owned() } else { elapsed(f.now.saturating_duration_since(row.agent.since)) };
    let age = p.layout_no_wrap(age, ui_font(m.font3), c.text_dim);
    let age_x = right - age.size().x;
    hits.age = Rect::from_min_size(Pos2::new(age_x, y - age.size().y / 2.0), age.size());
    p.galley(hits.age.min, age, c.text_dim);
    let mut name_end = age_x - 8.0;
    if look.seen > 0.01 {
        if member {
            // A member's eye (or pin), left of its age.
            let at = Pos2::new(name_end - 6.0, y);
            let ink = viewing_ink(look);
            let icon = Rect::from_center_size(at, Vec2::splat(12.0));
            if look.pinned {
                icons::icon_pin(p, icon, ink)
            } else {
                icons::icon_eye(p, icon, ink, look.primary >= 0.5)
            }
            name_end -= 18.0 * look.seen;
        } else {
            name_end = viewing_pill(p, name_end, y, look, placed.text_x) - 8.0 * look.seen;
        }
    }
    name_end
}

/// A row's meta line (its pieces from [`push_meta`]) drawn at `at` in `room`, scrolled if
/// `held`. Returns how far it scrolled and the worktree's hit box, if one is in view.
fn meta_line(f: &Frame, p: &Painter, row: &Row, at: Pos2, room: f32, m: &Metrics, held: Option<f64>) -> (f32, Option<(Rect, String)>) {
    let mut pieces = Vec::new();
    let wt = push_meta(f, row, &mut pieces, m.font3, 0.0);
    let (off, rects) = line(f, p, at, &pieces, room, held);
    (off, worktree_hit(wt, &rects))
}

/// A row's name and task lines, then its meta line and bars, by kind, at the line heights
/// `ys`. `right` is where its content ends and `name_end` where the name must stop. Returns
/// how far a line scrolled and the worktree's hit box.
#[allow(clippy::too_many_arguments)]
fn text_lines(
    f: &Frame,
    p: &Painter,
    placed: &Placed,
    row: &Row,
    look: &RowLook,
    m: &Metrics,
    ys: &[f32],
    right: f32,
    name_end: f32,
) -> (f32, Option<(Rect, String)>) {
    let c = f.theme;
    let r = placed.rect;
    let short = row.kind == RowKind::Agent && layout::line_ys(row.kind, m, r.height()).len() < 3;
    let at = |i: usize| Pos2::new(placed.text_x, r.top() + ys[i]);
    let room1 = (name_end - placed.text_x).max(0.0);
    let room = (right - placed.text_x).max(0.0);
    let cy = placed.avatar.center().y;
    // The age (and the Viewing mark beside it) sits at the avatar's centre: a line less than
    // a pitch from it shares its height, so stops at `name_end`; the others run to `right`.
    let room_at = |i: usize| if (r.top() + ys[i] - cy).abs() < m.pitch - 0.5 { room1 } else { room };

    let task_color = if row.badge == Badge::NeedsYou { ORANGE } else { c.text };
    let name = || Piece::new(row.name.clone(), paint::bold(m.font1), c.text_bright, 0.0);
    let task = |lead: f32| row.task.as_ref().map(|t| Piece::new(t.clone(), ui_font(m.font2), task_color, lead));
    let shifted = Cell::new(0.0_f32);
    let draw = |pieces: &[Piece], i: usize, room: f32| {
        let (off, rects) = line(f, p, at(i), pieces, room, look.held);
        shifted.set(shifted.get().max(off));
        rects
    };
    // A meta line on line `i` of its own.
    let meta = |i: usize| {
        let (off, hit) = meta_line(f, p, row, at(i), room_at(i), m, look.held);
        shifted.set(shifted.get().max(off));
        hit
    };
    let worktree = match row.kind {
        RowKind::Pipeline => {
            let mut l1 = vec![name()];
            let wt = push_meta(f, row, &mut l1, 12.0, 6.0);
            let width = |pieces: &[Piece]| -> f32 {
                pieces.iter().map(|q| q.lead + p.layout_no_wrap(q.text.clone(), q.font.clone(), q.color).size().x).sum()
            };
            let rects = if look.held.is_none() && l1.len() > 1 && width(&l1) > room_at(0) {
                // Too narrow for it all: the name gives up room (to half the line) so what
                // follows it shows too, each cut short.
                let meta = l1.split_off(1);
                let name_room = width(&l1).min(room_at(0) * 0.5);
                let (_, mut rects) = line(f, p, at(0), &l1, name_room, None);
                let x = at(0).x + rects.first().map_or(0.0, |r| r.width());
                let (_, more) = line(f, p, Pos2::new(x, at(0).y), &meta, (room_at(0) - (x - at(0).x)).max(0.0), None);
                rects.extend(more);
                rects
            } else {
                draw(&l1, 0, room_at(0))
            };
            if let Some(t) = task(0.0) {
                draw(&[t], 1, room_at(1));
            }
            bars(f, p, placed, row, m, right);
            worktree_hit(wt, &rects)
        }
        RowKind::Agent if short => {
            // Nothing for line 2: its name, then its meta line.
            draw(&[name()], 0, room_at(0));
            meta(1)
        }
        RowKind::Agent => {
            // A title too long for line 1 with nothing for line 2 runs on into line 2, whole.
            let wraps = row.parent.is_none() && row.task.is_none() && look.held.is_none();
            let one = p.layout_no_wrap(row.name.clone(), paint::bold(m.font1), c.text_bright);
            if wraps && one.size().x > room1 {
                wrapped_title(p, at(0), &row.name, paint::bold(m.font1), c.text_bright, room1, ys[1] - ys[0]);
            } else {
                draw(&[name()], 0, room_at(0));
                if let Some(t) = task(0.0) {
                    draw(&[t], 1, room_at(1));
                }
            }
            meta(2)
        }
        RowKind::Sub if !m.narrow => {
            let mut l1 = vec![name()];
            l1.extend(task(6.0));
            draw(&l1, 0, room_at(0));
            meta(1)
        }
        // Drawn by `note_row`.
        RowKind::NotesGroup | RowKind::Note | RowKind::NewNote => None,
        RowKind::Sub => {
            // Narrow: its name, its task, its meta line, each cut short, none left out.
            draw(&[name()], 0, room_at(0));
            let at_meta = if let Some(t) = task(0.0) {
                draw(&[t], 1, room_at(1));
                2
            } else {
                1
            };
            meta(at_meta)
        }
    };
    (shifted.get(), worktree)
}

/// The worktree piece `wt` (its index and full path) among a line's `rects`, if any of it is
/// in view.
fn worktree_hit(wt: Option<(usize, String)>, rects: &[Rect]) -> Option<(Rect, String)> {
    let (i, path) = wt?;
    rects.get(i).filter(|r| r.width() > 0.0).map(|r| (*r, path))
}

/// Whether `row`'s title may run on into line 2: a top agent row with no task. Its age label
/// is what [`long_titles`] measures, so what caches it needs the same rows.
pub(super) fn may_run_on(r: &Row) -> bool {
    r.kind == RowKind::Agent && r.task.is_none()
}

/// The top agent rows of `rows` with nothing for line 2 whose title is too long for line 1
/// at `width` (so it runs on into line 2 and the row is that much taller): its line 1 as
/// [`row`] lays it out, beside its age, its chevron if it's a team's and its Viewing pill if
/// it's on screen.
pub(super) fn long_titles(p: &Painter, rows: &Rows, width: f32, viewing: &Viewing, now: Instant) -> HashSet<AgentKey> {
    let m = Metrics::for_width(width);
    let text_x = m.side + m.pad + m.avatar + m.gap;
    rows.rows
        .iter()
        .filter(|r| may_run_on(r))
        .filter(|r| {
            let mut right = width - m.side - m.pad;
            if rows.teams[r.team].opens() {
                right -= 22.0;
            }
            let age = p.layout_no_wrap(elapsed(now.saturating_duration_since(r.agent.since)), ui_font(m.font3), Color32::WHITE);
            let mut name_end = right - age.size().x - 8.0;
            if viewing.of(&r.agent).is_some() {
                let word = p.layout_no_wrap(pill_word(viewing.pinned(&r.agent)).into(), paint::bold(11.0), Color32::WHITE);
                let full = 8.0 + PILL_ICON + 5.0 + word.size().x + 9.0;
                let w = if name_end - full - 8.0 - text_x < NAME_ROOM_MIN { PILL_H + 4.0 } else { full };
                name_end -= w + 8.0;
            }
            p.layout_no_wrap(r.name.clone(), paint::bold(m.font1), Color32::WHITE).size().x > name_end - text_x
        })
        .map(Row::key)
        .collect()
}

/// Where a pipeline card's two lines' centres are from its top (its step bar under them).
fn pipeline_ys(m: &Metrics) -> [f32; 2] {
    let first = m.agent_pad + m.pitch / 2.0;
    [first, first + m.pitch]
}

/// How round a member's highlight (and the selection's glass on it) is.
pub(super) const MEMBER_RADIUS: u8 = 10;

/// Where a member's highlight and Viewing ring go: its row, inset inside its team's card.
pub(super) fn member_rect(r: Rect, last: bool) -> Rect {
    let mut m = r.shrink2(Vec2::new(MEMBER_INSET.x, MEMBER_INSET.y));
    // A card's last row ends at the card's edge: kept off it as off the sides.
    if last {
        m.max.y = r.max.y - MEMBER_INSET.x;
    }
    m
}

/// A member's highlight in from its row's rect: across, and down (from the row next to it).
const MEMBER_INSET: Vec2 = Vec2::new(4.0, 1.5);

/// The glass on a row whose rect (on screen) is `r`, and how round: a team's top row's
/// is its own row, as round as its card's corners (a lone agent's card is its one row, so
/// its glass is its card's); a member's is inset in its card ([`member_rect`]).
pub(super) fn row_glass(r: Rect, top: bool, last: bool) -> (Rect, f32) {
    if top { (r, CARD_RADIUS as f32) } else { (member_rect(r, last), MEMBER_RADIUS as f32) }
}

/// A member's hover highlight (selected or on screen, its glass is drawn under it apart).
fn highlight(p: &Painter, r: Rect, look: &RowLook) {
    let radius = MEMBER_RADIUS;
    // Selected or on screen, it's marked by the glass drawn under it (see [`glass`]).
    if !look.selected && look.hover > 0.0 {
        p.rect_filled(r, radius, white_alpha((15.0 * look.hover.min(1.0)) as u8));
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
    // A pipeline's tile, top-level or nested under the agent that started it, moves while
    // its run works.
    if row.agent.kind == AgentKind::Pipeline {
        icons::app_tile(p, a, icons::PIPELINE_PROCESS, row.agent.mark.as_deref(), run_phase(row, f.animate, f.pulse));
    } else {
        icons::app_tile(p, a, row.agent.kind.process(), row.agent.mark.as_deref(), None);
    }
    let size = if row.kind == RowKind::Sub { 12.0 } else { 14.0 };
    let breath = if f.animate && row.badge == Badge::Working { 0.675 + 0.325 * (std::f64::consts::TAU * f.pulse / 2.4).cos() as f32 } else { 1.0 };
    badge(p, badge_at(a), size, row.badge, breath);
}

/// The ring round every badge, in the card's color, so it stands off the tile's corner.
pub(super) const BADGE_RING: Color32 = Color32::from_rgb(0x26, 0x24, 0x2c);
/// How wide that ring is (points).
const BADGE_RING_W: f32 = 2.5;
/// The ink of a glyph on a badge's disc.
pub(super) const BADGE_INK: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);

/// A status badge `size` across centred on `at`, every kind alike: a ring in the card's
/// color, a disc of its status color inside it (`breath` fades a working one's), and on it
/// the kind's glyph (a check for done, an × for failed); queued is the ring round a hollow.
pub(super) fn badge(p: &Painter, at: Pos2, size: f32, kind: Badge, breath: f32) {
    p.circle_filled(at, size / 2.0, BADGE_RING);
    let r = size / 2.0 - BADGE_RING_W;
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
pub(super) fn badge_at(a: Rect) -> Pos2 {
    let r = (a.width() * 0.2).max(5.5);
    Pos2::new(a.left() + r * 0.25, a.top() + r * 0.25)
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
                let color = if f.viewing.of(&row.agent).is_some() { c.accent } else { c.text_dim };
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

/// Draws a team's connector `marks` (see `connectors::place`), shifted by `offset` (content
/// to screen), each as opaque as its row, in [`BRANCH_INK`].
pub(super) fn connector_marks(p: &Painter, marks: &[Mark], offset: Vec2) {
    for m in marks {
        match *m {
            Mark::Run { x, top, bottom, opacity } if opacity > 0.0 && bottom > top => {
                icons::icon_branch_run(p, x + offset.x, top + offset.y, bottom + offset.y, BRANCH_INK.gamma_multiply(opacity));
            }
            Mark::Elbow { slot, last, top, bottom, opacity } if opacity > 0.0 => {
                let ink = BRANCH_INK.gamma_multiply(opacity);
                icons::icon_branch_part(p, slot.translate(offset), ink, last, top + offset.y, bottom + offset.y);
            }
            _ => {}
        }
    }
}

/// The connectors' color: plain on a card's glass as on its surface, at every level.
pub(super) const BRANCH_INK: Color32 = Color32::from_rgba_premultiplied(120, 120, 120, 120);

/// The host notices laid out for a frame: each with its rect (before any swipe) and
/// presence, and how far down they push the list's content.
pub(super) struct NotesLaid {
    pub items: Vec<(Notice, notice::Laid, Rect, f32)>,
    /// How far below the body's top the list's content starts: the notices' eased total
    /// height (0 with none).
    pub inset: f32,
    pub style: notice::Style,
}

/// Lay out the hosts that can't be watched, a quiet card each at the top of `area`, fading in
/// and out (`notices` holds each with its presence). They float over the list; `inset` is
/// how far the list's content starts below `area.top()`, which eases with them so the cards
/// glide rather than jump.
pub(super) fn notes_layout(f: &Frame, p: &Painter, area: Rect, notices: &[(&Notice, f32)]) -> NotesLaid {
    const GAP: f32 = 8.0;
    let m = Metrics::for_width(area.width());
    let style = notice::Style { radius: CARD_RADIUS as f32, pad: Vec2::new(m.pad, 10.0), title: m.font2, detail: m.font3 };
    let width = (area.width() - 2.0 * SIDE).max(0.0);
    let mut y = area.top() + 6.0;
    let mut items = Vec::with_capacity(notices.len());
    for &(n, presence) in notices {
        let laid = notice::layout(p, n, width, f.theme, &style);
        let r = Rect::from_min_size(Pos2::new(area.left() + SIDE, y), Vec2::new(width, laid.height));
        y += (laid.height + GAP) * presence;
        items.push((n.clone(), laid, r, presence));
    }
    // Not the gap after the last one: the first section header's own room above its title
    // is the gap down to the list.
    let inset = if items.is_empty() { 0.0 } else { (y - area.top() - GAP).max(0.0) };
    NotesLaid { items, inset, style }
}

/// Paint the notices `laid` out, each as its `looks` entry says (in order). Returns each
/// one's close hit target as drawn.
pub(super) fn paint_notes(f: &Frame, p: &Painter, laid: &NotesLaid, looks: &[notice::Look]) -> Vec<Rect> {
    if laid.items.iter().any(|(.., presence)| *presence < 1.0) {
        f.ui.ctx().request_repaint();
    }
    laid.items.iter().zip(looks).map(|((n, l, r, _), look)| notice::paint(p, *r, n, l, f.theme, &laid.style, look)).collect()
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
