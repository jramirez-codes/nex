//! One row of the list: an agent's, a pipeline's or a member's ([`row`]), or a Notes
//! group's, with what's on its right (its age, the Viewing pill or mark) and a team's
//! chevron. Its lines of text are [`lines`](crate::agents::view::paint::lines)'.

use crate::agents::view::paint::{
    badge::avatar, card::highlight, card::member_rect, lines::Piece, lines::line, lines::push_meta, lines::text_lines, step_bar::pipeline_ys,
};

use std::sync::Arc;

use egui::{Color32, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::agents::model::elapsed;
use crate::agents::view::layout::{self, Metrics, Placed};
use crate::agents::view::rows::{Badge, Row, RowKind};
use crate::agents::view::state::blobs::Liquid;
use crate::agents::view::{Frame, ui_font};
use crate::ui::motion::glide::Lerp;
use crate::ui::theme::white_alpha;
use crate::ui::{icons, surfaces::paint};

/// The Viewing pill's height, and its icon's size.
const PILL_H: f32 = 20.0;
const PILL_ICON: f32 = 13.0;

/// Less than this left for a top row's name, the pill keeps only its icon.
const NAME_ROOM_MIN: f32 = 90.0;

/// What a chevron or a note's ⋮ takes from the row's right.
pub(super) const RIGHT_ICON_ROOM: f32 = 22.0;

/// What the Viewing pill says: `Viewing` with an eye, or `Pinned` with a pin when the pane
/// showing it is pinned.
pub(in crate::agents::view) fn pill_word(pinned: bool) -> &'static str {
    if pinned { "Pinned" } else { "Viewing" }
}

/// The Viewing pill's word laid out in `ink`.
pub(super) fn pill_galley(p: &Painter, pinned: bool, ink: Color32) -> Arc<Galley> {
    p.layout_no_wrap(pill_word(pinned).into(), paint::bold(11.0), ink)
}

/// Whether the Viewing pill ending at `right`, its word `word_w` wide, keeps only its icon
/// (with its word it would leave the name less than [`NAME_ROOM_MIN`] from `name_x`), and how
/// wide it is.
pub(super) fn pill_fit(word_w: f32, right: f32, name_x: f32) -> (bool, f32) {
    let full = 8.0 + PILL_ICON + 5.0 + word_w + 9.0;
    let compact = right - full - 8.0 - name_x < NAME_ROOM_MIN;
    (compact, if compact { PILL_H + 4.0 } else { full })
}

/// The Viewing pill ending at `right`, centred on `y`, `look.seen` of the way in; only its
/// icon when the name, from `name_x`, needs the room ([`pill_fit`]). Returns where the name must stop.
fn viewing_pill(p: &Painter, right: f32, y: f32, look: &RowLook, name_x: f32) -> f32 {
    let ink = viewing_ink(look);
    let galley = pill_galley(p, look.pinned, ink);
    let (compact, w) = pill_fit(galley.size().x, right, name_x);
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
pub(in crate::agents::view) struct RowLook {
    /// It's the selected row: a member's rounded highlight (accent-tinted while `focused`);
    /// a top row's is its card's ([`CardLook`](crate::agents::view::paint::card::CardLook)).
    pub(in crate::agents::view) selected: bool,
    pub(in crate::agents::view) focused: bool,
    /// Under the pointer, 0 to 1: a member's fainter highlight.
    pub(in crate::agents::view) hover: f32,
    /// Its agent is on screen, 0 to 1 of the way in, `primary` (0 to 1) of the way to the
    /// focused pane's look, and `pinned` when the pane showing it is pinned: a top row's
    /// Viewing pill (`Pinned` with a pin), a member's ring and eye.
    pub(in crate::agents::view) seen: f32,
    pub(in crate::agents::view) primary: f32,
    pub(in crate::agents::view) pinned: bool,
    /// A team's top row: its chevron, 0 (closed, pointing right) to 1 (open, pointing
    /// down). `None`: no chevron.
    pub(in crate::agents::view) open: Option<f32>,
    /// Pressed and held this many seconds: its cut-off lines scroll (see `reveal`).
    pub(in crate::agents::view) held: Option<f64>,
    /// How its badge's liquid blob moves (see `state::blobs`). `None`: the plain badge.
    pub(in crate::agents::view) liquid: Option<Liquid>,
}

/// Where a drawn row takes clicks and hovers of its own (inside its rect, over its own
/// click).
#[derive(Clone, Debug, PartialEq)]
pub(in crate::agents::view) struct RowHits {
    /// Its chevron's finger-sized box.
    pub(in crate::agents::view) chevron: Option<Rect>,
    /// Its ⋮ (more) button's finger-sized box: a note's row.
    pub(in crate::agents::view) more: Option<Rect>,
    /// Its worktree (branch glyph and short name), and the full path to show on hover.
    pub(in crate::agents::view) worktree: Option<(Rect, String)>,
    /// How far along its lines were drawn while held (0 while they fit; see `reveal`).
    pub(in crate::agents::view) shifted: f32,
    /// Its age label's rect (or `Queued`'s), centred on its avatar's centre like the chevron.
    pub(in crate::agents::view) age: Rect,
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
pub(in crate::agents::view) fn row(f: &Frame, p: &Painter, placed: &Placed, row: &Row, m: &Metrics, look: &RowLook) -> RowHits {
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
    avatar(f, p, placed, row, look.liquid.as_ref());

    let mut hits = RowHits::default();
    let mut right = r.right() - m.pad;
    if let Some(open) = look.open {
        let at = Pos2::new(right - 6.0, placed.avatar.center().y);
        chevron(p, at, open, c.text_dim);
        hits.chevron = Some(Rect::from_center_size(at, Vec2::splat(32.0)));
        right -= RIGHT_ICON_ROOM;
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

/// A Notes group's row (Notes, a folder, a note, `+ New note`): its tile, its name and meta
/// line, and on the right the Notes row's or a folder's chevron or a note's ⋮ (more) button. Highlighted as a member is;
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
            match kind {
                RowKind::NotesGroup => icons::icon_note_stack(p, glyph, ink),
                RowKind::NoteFolder => icons::icon_folder(p, glyph, ink),
                _ => icons::icon_note_page(p, glyph, ink),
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
        right -= RIGHT_ICON_ROOM;
    }
    if row.kind == RowKind::Note {
        let at = Pos2::new(right - 6.0, a.center().y);
        icons::icon_more_vertical(p, Rect::from_center_size(at, Vec2::splat(9.0)), c.text_dim);
        hits.more = Some(Rect::from_center_size(at, Vec2::splat(32.0)));
        right -= RIGHT_ICON_ROOM;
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

/// A disclosure chevron at `at`, 9 points tall, turning from › (`open` 0) to ⌄ (`open` 1).
fn chevron(p: &Painter, at: Pos2, open: f32, color: Color32) {
    let (s, c) = (open.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin_cos();
    let rot = |v: Vec2| at + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c);
    let stroke = Stroke::new(1.6_f32, color);
    let tip = rot(Vec2::new(2.0, 0.0));
    p.line_segment([rot(Vec2::new(-1.8, -4.0)), tip], stroke);
    p.line_segment([tip, rot(Vec2::new(-1.8, 4.0))], stroke);
}
