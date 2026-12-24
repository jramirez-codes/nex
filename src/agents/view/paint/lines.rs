//! A row's lines of text: its name, task and meta line by its kind ([`text_lines`]), a line
//! of pieces cut short or scrolled while held, a title wrapped over two, and where the
//! worktree takes a hover.

use crate::agents::view::paint::{colors::ORANGE, row::RowLook, step_bar::bars};

use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Vec2};

use crate::agents::view::layout::{self, Metrics, Placed};
use crate::agents::view::rows::{Badge, Meta, Row, RowKind};
use crate::agents::view::state::reveal;
use crate::agents::view::{Frame, ui_font};
use crate::render::FONT_REGULAR;
use crate::ui::surfaces::paint;

/// The Nerd Font's git-branch icon, before a worktree's name (as the Changes pane's branch).
const BRANCH_GLYPH: char = '\u{e725}';

/// A piece of a line: some text, a little apart from the one before.
pub(super) struct Piece {
    text: String,
    font: FontId,
    color: Color32,
    /// Space before it.
    lead: f32,
}

impl Piece {
    pub(super) fn new(text: impl Into<String>, font: FontId, color: Color32, lead: f32) -> Piece {
        Piece { text: text.into(), font, color, lead }
    }
}

/// Adds the row's meta pieces to `out`, joined with ` · `, the first `lead` after what's
/// there. Returns where its worktree is among `out` and its full path.
pub(super) fn push_meta(f: &Frame, row: &Row, out: &mut Vec<Piece>, size: f32, lead: f32) -> Option<(usize, String)> {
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
pub(super) fn line(f: &Frame, p: &Painter, at: Pos2, pieces: &[Piece], room: f32, held: Option<f64>) -> (f32, Vec<Rect>) {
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
pub(super) fn text_lines(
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
    let short = row.kind == RowKind::Agent && layout::line_ys(row.kind, m, placed.rect.height()).len() < 3;
    let mut l = Lines { f, p, placed, row, look, m, ys, right, name_end, shifted: 0.0 };
    let worktree = match row.kind {
        RowKind::Pipeline => l.pipeline(),
        RowKind::Agent if short => {
            // Nothing for line 2: its name, then its meta line.
            l.draw(&[l.name()], 0, l.room_at(0));
            l.meta(1)
        }
        RowKind::Agent => l.agent(),
        RowKind::Sub if !m.narrow => l.wide_member(),
        // Drawn by `note_row`.
        RowKind::NotesGroup | RowKind::NoteFolder | RowKind::Note | RowKind::NewNote => None,
        RowKind::Sub => l.narrow_member(),
    };
    (l.shifted, worktree)
}

/// What [`text_lines`] draws a row's lines with, whatever its kind.
struct Lines<'a> {
    f: &'a Frame<'a>,
    p: &'a Painter,
    placed: &'a Placed,
    row: &'a Row,
    look: &'a RowLook,
    m: &'a Metrics,
    /// Each line's centre from the row's top.
    ys: &'a [f32],
    /// Where the row's content ends.
    right: f32,
    /// Where the name must stop.
    name_end: f32,
    /// How far the line that scrolled the most has.
    shifted: f32,
}

impl Lines<'_> {
    /// Where line `i` starts: its left centre.
    fn at(&self, i: usize) -> Pos2 {
        Pos2::new(self.placed.text_x, self.placed.rect.top() + self.ys[i])
    }

    /// The room up to where the name must stop.
    fn name_room(&self) -> f32 {
        (self.name_end - self.placed.text_x).max(0.0)
    }

    /// The room line `i` has. The age (and the Viewing mark beside it) sits at the avatar's
    /// centre: a line less than a pitch from it shares its height, so stops at `name_end`;
    /// the others run to `right`.
    fn room_at(&self, i: usize) -> f32 {
        let cy = self.placed.avatar.center().y;
        if (self.placed.rect.top() + self.ys[i] - cy).abs() < self.m.pitch - 0.5 {
            self.name_room()
        } else {
            (self.right - self.placed.text_x).max(0.0)
        }
    }

    fn name(&self) -> Piece {
        Piece::new(self.row.name.clone(), paint::bold(self.m.font1), self.f.theme.text_bright, 0.0)
    }

    fn task(&self, lead: f32) -> Option<Piece> {
        let color = if self.row.badge == Badge::NeedsYou { ORANGE } else { self.f.theme.text };
        self.row.task.as_ref().map(|t| Piece::new(t.clone(), ui_font(self.m.font2), color, lead))
    }

    /// `pieces` on line `i`, in `room`. Returns each one's rect.
    fn draw(&mut self, pieces: &[Piece], i: usize, room: f32) -> Vec<Rect> {
        let (off, rects) = line(self.f, self.p, self.at(i), pieces, room, self.look.held);
        self.shifted = self.shifted.max(off);
        rects
    }

    /// A meta line on line `i` of its own.
    fn meta(&mut self, i: usize) -> Option<(Rect, String)> {
        let (off, hit) = meta_line(self.f, self.p, self.row, self.at(i), self.room_at(i), self.m, self.look.held);
        self.shifted = self.shifted.max(off);
        hit
    }

    /// A pipeline's lines: its name with its meta pieces, its task, then its step bar.
    fn pipeline(&mut self) -> Option<(Rect, String)> {
        let (f, p, row) = (self.f, self.p, self.row);
        let mut l1 = vec![self.name()];
        let wt = push_meta(f, row, &mut l1, 12.0, 6.0);
        let width =
            |pieces: &[Piece]| -> f32 { pieces.iter().map(|q| q.lead + p.layout_no_wrap(q.text.clone(), q.font.clone(), q.color).size().x).sum() };
        let rects = if self.look.held.is_none() && l1.len() > 1 && width(&l1) > self.room_at(0) {
            // Too narrow for it all: the name gives up room (to half the line) so what
            // follows it shows too, each cut short.
            let meta = l1.split_off(1);
            let name_room = width(&l1).min(self.room_at(0) * 0.5);
            let (_, mut rects) = line(f, p, self.at(0), &l1, name_room, None);
            let x = self.at(0).x + rects.first().map_or(0.0, |r| r.width());
            let (_, more) = line(f, p, Pos2::new(x, self.at(0).y), &meta, (self.room_at(0) - (x - self.at(0).x)).max(0.0), None);
            rects.extend(more);
            rects
        } else {
            self.draw(&l1, 0, self.room_at(0))
        };
        if let Some(t) = self.task(0.0) {
            self.draw(&[t], 1, self.room_at(1));
        }
        bars(f, p, self.placed, row, self.m, self.right);
        worktree_hit(wt, &rects)
    }

    /// A top agent's three lines: its name, its task, its meta line.
    fn agent(&mut self) -> Option<(Rect, String)> {
        let (p, row, c) = (self.p, self.row, self.f.theme);
        // A title too long for line 1 with nothing for line 2 runs on into line 2, whole.
        let wraps = row.parent.is_none() && row.task.is_none() && self.look.held.is_none();
        let one = p.layout_no_wrap(row.name.clone(), paint::bold(self.m.font1), c.text_bright);
        if wraps && one.size().x > self.name_room() {
            let pitch = self.ys[1] - self.ys[0];
            wrapped_title(p, self.at(0), &row.name, paint::bold(self.m.font1), c.text_bright, self.name_room(), pitch);
        } else {
            self.draw(&[self.name()], 0, self.room_at(0));
            if let Some(t) = self.task(0.0) {
                self.draw(&[t], 1, self.room_at(1));
            }
        }
        self.meta(2)
    }

    /// A member in the wide pane: its name and task on one line, then its meta line.
    fn wide_member(&mut self) -> Option<(Rect, String)> {
        let mut l1 = vec![self.name()];
        l1.extend(self.task(6.0));
        self.draw(&l1, 0, self.room_at(0));
        self.meta(1)
    }

    /// Narrow: its name, its task, its meta line, each cut short, none left out.
    fn narrow_member(&mut self) -> Option<(Rect, String)> {
        self.draw(&[self.name()], 0, self.room_at(0));
        let at_meta = if let Some(t) = self.task(0.0) {
            self.draw(&[t], 1, self.room_at(1));
            2
        } else {
            1
        };
        self.meta(at_meta)
    }
}

/// The worktree piece `wt` (its index and full path) among a line's `rects`, if any of it is
/// in view.
fn worktree_hit(wt: Option<(usize, String)>, rects: &[Rect]) -> Option<(Rect, String)> {
    let (i, path) = wt?;
    rects.get(i).filter(|r| r.width() > 0.0).map(|r| (*r, path))
}
