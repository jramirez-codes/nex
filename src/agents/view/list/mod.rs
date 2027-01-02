//! The list's drawing, in the order it paints: the section headers, each team's card with its
//! own glass, the selection's glass gliding over them, the connectors, then the rows with
//! their clicks. What the painters share in a frame is [`List`].
//!
//! Start at [`AgentsPane::paint_list`].
//!
//! - `row_clicks`: what takes clicks inside a row: the chevron, a note's ⋮ menu, the
//!   worktree's hover and an agent's right-click menu; and what deleting a note asks for,
//!   from its menu or the Delete key.
//! - `agent_menu`: which items an agent's right-click menu has.

pub(in crate::agents::view) mod agent_menu;
mod row_clicks;

use std::collections::HashMap;

use egui::{Painter, Pos2, Rect, Response, Vec2};

use crate::agents::AgentsPane;
use crate::agents::model::AgentKey;
use crate::agents::motion::{self, Item};
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::connectors;
use crate::agents::view::paint::{self, CardLook, RowHits, RowLook, connector_marks, section_header};
use crate::agents::view::rows::{NoteItem, NoteRow, Row, RowKind};
use crate::agents::view::state::balls::Scene;
use crate::agents::view::state::motion_state::{Drawn, Motion};
use crate::agents::view::state::reveal::Held;
use crate::agents::view::{Frame, LaidOut};
use crate::ui::motion::glide::Lerp;

/// How long a card's or a row's hover takes to fade in or out (seconds).
const HOVER_TIME: f32 = 0.12;

/// What the list's painters share in a frame.
struct List<'a> {
    f: &'a Frame<'a>,
    /// The frame whose clip is cut below the notices: what reacts to the pointer.
    h: Frame<'a>,
    /// The painter clipped to the body.
    bp: Painter,
    body: Rect,
    /// Where the list's content origin is on screen (scrolled, below the notices).
    origin: Vec2,
    now: f64,
    m: Metrics,
}

/// A team's card: its key, where it is (on screen), how opaque, and its top row's rect
/// once that is known (a card with none isn't drawn).
type Card = (AgentKey, Rect, f32, Option<Rect>);

/// How each row's agent is on screen (see [`AgentsPane::seen`]).
type Marks = HashMap<AgentKey, (f32, f32, bool)>;

/// What the cards' painter hands on: how each row is on screen, and the row the selection's
/// glass is on.
struct Cards {
    marks: Marks,
    glide_key: Option<AgentKey>,
}

impl List<'_> {
    /// How much of a row's own glass shows: none while the gliding glass is on it, coming
    /// back as that glides away and going as it arrives, so the hand-off doesn't pop.
    fn own(&self, glide_key: Option<AgentKey>, key: AgentKey) -> f32 {
        let f = self.f;
        let time = if f.animate { motion::GLASS_GLIDE as f32 } else { 0.0 };
        1.0 - f.ui.ctx().animate_bool_with_time(f.id(("glass-here", key)), glide_key == Some(key), time)
    }

    /// How far the pointer is over the card `r` of `key`, eased.
    fn card_hover(&self, key: AgentKey, r: Rect) -> f32 {
        let (f, h) = (self.f, &self.h);
        let on = f.ui.rect_contains_pointer(r.intersect(h.clip));
        f.ui.ctx().animate_bool_with_time(f.id(("card-hover", key)), on, if f.animate { HOVER_TIME } else { 0.0 })
    }
}

/// The glass under the note open in a note pane: fainter than the focused agent's.
const OPEN_NOTE_GLASS: f32 = paint::GLASS_FULL * 0.7;

/// A row being drawn: its key, what the motion has for it, and where that puts it on screen.
struct Shown<'a> {
    key: AgentKey,
    item: &'a Item<AgentKey, Drawn>,
    row: &'a Row,
    placed: Placed,
    /// How its agent is on screen (see [`AgentsPane::seen`]).
    mark: (f32, f32, bool),
}

/// What the pointer does with a row's own rect this frame (nothing, for one that is going).
#[derive(Default)]
struct Pointer {
    hovered: bool,
    /// How long it has been held, while it is.
    held: Option<f64>,
    hit: Option<Response>,
}

impl AgentsPane {
    /// The groups, headers, connectors and rows where the motion has them now, scrolled, with
    /// the clicks on the rows. Returns whether anything is still moving.
    pub(super) fn paint_list(
        &mut self,
        f: &Frame,
        painter: &Painter,
        body: Rect,
        laid: &LaidOut,
        inset: f32,
        open_note: Option<(&crate::project_notes::Folder, &str)>,
    ) -> bool {
        let ui = f.ui;
        let now = f.time;
        let origin = body.min.to_vec2() + Vec2::new(0.0, inset - self.scroll.pos);
        // The cards draw under the notices, but nothing under one reacts to the pointer.
        let mut h = *f;
        h.base.clip.min.y = f.clip.min.y.max(body.top() + inset);
        let l = List { f, h, bp: painter.with_clip_rect(body.intersect(f.clip)), body, origin, now, m: laid.layout.metrics };
        // A hold under way when this frame began: its release is no tap.
        let holding = self.view.reveal.is_some();
        let (down, pressed) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_pressed()));
        if let Some(r) = &mut self.view.reveal {
            r.drawn = false;
            if r.ended(down, pressed) {
                self.view.reveal = None;
            }
        }
        // A click anywhere in the pane puts the keyboard's highlight away.
        let clicked = ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_click()));
        if clicked.is_some_and(|p| f.clip.contains(p) && ui.ctx().layer_id_at(p).is_none_or(|layer| layer == ui.layer_id())) {
            self.view.unkey();
        }
        let mut motion = std::mem::take(&mut self.view.motion);

        self.paint_headers(&l, &motion);
        let Cards { marks, glide_key } = self.paint_team_cards(&l, &motion);
        self.paint_selection_glass(&l, &motion, glide_key);
        self.paint_connectors(&l, &motion);
        self.paint_balls(&l, &motion, laid);
        self.paint_rows(&l, &motion, &marks, glide_key, holding, open_note);
        // A hold whose row isn't drawn (or a right click's the pointer left) is over.
        if self.view.reveal.is_some_and(|r| !r.drawn) {
            self.view.reveal = None;
        }
        motion.forget_gone(now);
        let gliding = self.view.glass.as_ref().is_some_and(|g| g.t(now) < 1.0);
        let busy = motion.busy(now) || gliding || self.view.reveal.is_some() || self.view.balls.busy();
        self.view.motion = motion;
        busy
    }

    /// The section headers, where the motion has them.
    fn paint_headers(&self, l: &List, motion: &Motion) {
        for (section, item) in motion.headers.iter() {
            let r = item.data;
            let mut p = l.bp.clone();
            p.multiply_opacity(item.opacity(l.now));
            section_header(&p, Rect::from_min_size(Pos2::new(r.left(), item.y(l.now)), r.size()).translate(l.origin), *section, &l.m, l.f.theme);
        }
    }

    /// Each team's card and its top row's own glass; notes how every row is on screen and which row
    /// the selection's glass is on.
    fn paint_team_cards(&mut self, l: &List, motion: &Motion) -> Cards {
        let (f, now, origin) = (l.f, l.now, l.origin);
        // Each team's card, round its rows where the motion has them (so it grows as the team
        // opens and shrinks as it closes), all of them before anything on them: glass after
        // glass shares what it captures behind it.
        let mut cards: Vec<Card> = Vec::new();
        for (key, item) in motion.rows.iter() {
            let (placed, row) = (item.data.placed(), item.data.row());
            let team = item.data.rows.teams[row.team].key;
            let rect = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
            let top = (*key == team).then_some(rect);
            let opacity = if top.is_some() { item.opacity(now) } else { 0.0 };
            match cards.iter_mut().find(|c| c.0 == team) {
                Some(card) => {
                    card.1 = card.1.union(rect);
                    card.2 = card.2.max(opacity);
                    card.3 = card.3.take().or(top);
                }
                None => cards.push((team, rect, opacity, top)),
            }
        }
        // How each row's agent is on screen, and the one in the focused pane: highlighted at
        // rest, so the glass is on it when nothing else is selected.
        let mut marks: Marks = HashMap::new();
        for (key, item) in motion.rows.iter() {
            let row = item.data.row();
            // A notes row isn't an agent on screen, whatever agent it carries.
            if row.note.is_some() {
                continue;
            }
            let parent = row.parent.map(|i| &*item.data.rows.rows[i].agent);
            marks.insert(*key, Self::seen(f, *key, &row.agent, parent));
        }
        let focus = marks
            .iter()
            .filter(|(_, m)| m.0 * m.1 > 0.5)
            .max_by(|a, b| (a.1.0 * a.1.1).total_cmp(&(b.1.0 * b.1.1)).then(b.0.cmp(a.0)))
            .map(|(k, _)| *k);
        self.view.focus = focus;
        self.end_jump(focus, f.focused, f.ui.ctx().cumulative_pass_nr(), motion);
        let glide_key = self.glass_key();
        self.view.drawn_glass.clear();
        for (key, r, opacity, top) in cards {
            let Some(t) = top else { continue };
            if !r.intersects(l.body) || opacity <= 0.0 {
                continue;
            }
            let look = CardLook { hover: l.card_hover(key, r) };
            let mut p = l.bp.clone();
            p.multiply_opacity(opacity);
            paint::card(&p, r, &look);
            // On screen, not where the gliding glass is: glass of its own on the top row (not
            // the whole card), full for the focused pane's agent, fainter for another pane's.
            let (seen, primary, _) = marks.get(&key).copied().unwrap_or_default();
            let strength = seen * f32::lerp(paint::GLASS_FAINT, paint::GLASS_FULL, primary) * l.own(glide_key, key);
            if strength > 0.01 {
                let (at, radius) = paint::row_glass(t, true, false);
                paint::glass(&p, at, radius, strength, f.theme.accent);
                self.view.drawn_glass.push((key, at, strength * opacity));
            }
        }
        Cards { marks, glide_key }
    }

    /// The selection's glass, over the cards and under what's on them, gliding to it.
    fn paint_selection_glass(&mut self, l: &List, motion: &Motion, glide_key: Option<AgentKey>) {
        let (f, now, origin) = (l.f, l.now, l.origin);
        let target = self.glass_target(motion, origin, now);
        // It fades in where it first lands and out where it was last.
        let on = f.ui.ctx().animate_bool_with_time(f.id("glass-on"), target.is_some(), if f.animate { motion::GLASS_FADE as f32 } else { 0.0 });
        let glided = self.glide_glass(target.map(|(k, r, radius)| (k, r.translate(-origin), radius)), now, f.animate);
        if on <= 0.0 {
            self.view.glass = None;
        }
        if let Some(r) = glided.filter(|_| on > 0.0) {
            let strength = on * if self.view.pressed.is_some() { paint::GLASS_PRESSED } else { paint::GLASS_FULL };
            let at = r.0.translate(origin);
            paint::glass(&l.bp, at, r.1, strength, f.theme.accent);
            if let Some(k) = glide_key {
                self.view.drawn_glass.push((k, at, strength));
            }
        }
    }

    /// Each team's connectors, each piece moving and fading with the row it is in. A team's
    /// that are going draw only the lines whose rows go too (see `connectors::place`).
    fn paint_connectors(&self, l: &List, motion: &Motion) {
        for (_, item) in motion.connectors.iter() {
            let marks = connectors::place(&item.data, item.leaving, |key| motion.rows.get(&key).map(|r| (r.y(l.now), r.opacity(l.now), r.leaving)));
            connector_marks(&l.bp, &marks, l.origin);
        }
    }

    /// A ball for each message, on the connectors and under the rows (see `state::balls`).
    fn paint_balls(&mut self, l: &List, motion: &Motion, laid: &LaidOut) {
        let f = l.f;
        let scene = Scene {
            laid,
            motion,
            painter: &l.bp,
            origin: l.origin,
            now: l.now,
            instant: f.now,
            accent: f.theme.accent,
            narrow: l.m.narrow,
            animate: f.animate,
        };
        self.view.balls.paint(&scene, f.traffic);
    }

    /// The rows, members first, with their clicks, holds, chevrons and worktree hovers.
    /// `holding`: a hold was under way when the frame began.
    fn paint_rows(
        &mut self,
        l: &List,
        motion: &Motion,
        marks: &Marks,
        glide_key: Option<AgentKey>,
        holding: bool,
        open_note: Option<(&crate::project_notes::Folder, &str)>,
    ) {
        let mut pressed = None;
        let order = self.draw_order(l, motion);
        for &(_, _, key) in &order {
            let Some(shown) = shown_row(l, motion, marks, key) else { continue };
            let leaving = shown.item.leaving;
            let pointer = if leaving { Pointer::default() } else { self.row_pointer(l, &shown, holding) };
            // Holding an agent's row brings the glass to it; a notes row is no agent.
            if shown.row.note.is_none() && pointer.hit.as_ref().is_some_and(|h| h.is_pointer_button_down_on()) {
                pressed = Some(key);
            }
            let rp = self.paint_row_glass(l, &shown, glide_key, open_note);
            let hits = self.paint_row_look(l, motion, &shown, &rp, glide_key, &pointer);
            if !leaving {
                self.row_clicks(l, &shown, hits, pointer.hit);
            }
        }
        self.view.order = order;
        self.view.pressed = pressed;
    }

    /// The order the rows are drawn in: members first, so a team's top row is over them as
    /// they slide under it. Reuses the room kept in the view state.
    fn draw_order(&mut self, l: &List, motion: &Motion) -> Vec<(bool, f32, AgentKey)> {
        let mut order = std::mem::take(&mut self.view.order);
        order.clear();
        order.extend(motion.rows.iter().map(|(key, item)| (item.data.row().parent.is_none(), item.y(l.now), *key)));
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        order
    }

    /// The press, hold and click on the row itself.
    fn row_pointer(&mut self, l: &List, shown: &Shown, holding: bool) -> Pointer {
        let (h, ui, key, rect) = (&l.h, l.f.ui, shown.key, shown.placed.rect);
        let hit = h.interact(rect, ("row", key));
        let hovered = hit.as_ref().is_some_and(|h| h.hovered()) || ui.rect_contains_pointer(rect.intersect(h.clip));
        let held = self.hold(hit.as_ref(), hovered, Held::Row(key), l.now);
        if !holding && hit.as_ref().is_some_and(|h| h.clicked()) {
            let asked = self.requests.len();
            self.activate(key);
            if self.same_tab_key.held(ui.input(|i| i.modifiers)) {
                self.ask_for_this_tab(asked);
            }
            ui.ctx().request_repaint();
        }
        Pointer { hovered, held, hit }
    }

    /// The row's own glass, under it: a member on screen, and the note that is open. Returns
    /// the painter the row is drawn with, as faded as the row is.
    fn paint_row_glass(
        &mut self,
        l: &List,
        shown: &Shown,
        glide_key: Option<AgentKey>,
        open_note: Option<(&crate::project_notes::Folder, &str)>,
    ) -> Painter {
        let (f, key, row, placed) = (l.f, shown.key, shown.row, &shown.placed);
        let (seen, primary, _) = shown.mark;
        let opacity = shown.item.opacity(l.now);
        let mut rp = l.bp.clone();
        rp.multiply_opacity(opacity);
        // A member on screen: its own glass under it, as a card's.
        let strength = seen * f32::lerp(paint::GLASS_FAINT, paint::GLASS_FULL, primary) * l.own(glide_key, key);
        if row.parent.is_some() && strength > 0.01 {
            let (at, radius) = paint::row_glass(placed.rect, false, placed.last);
            paint::glass(&rp, at, radius, strength, f.theme.accent);
            self.view.drawn_glass.push((key, at, strength * opacity));
        }
        // The note open in a note pane is marked as a member on screen is.
        let is_open = matches!(&row.note, Some(NoteRow { folder, item: NoteItem::Note { file, .. }, .. })
            if open_note.is_some_and(|(d, n)| d == folder && n == file));
        if is_open {
            let (at, radius) = paint::row_glass(placed.rect, false, placed.last);
            paint::glass(&rp, at, radius, OPEN_NOTE_GLASS, f.theme.accent);
            self.view.drawn_glass.push((key, at, OPEN_NOTE_GLASS * opacity));
        }
        rp
    }

    /// The row itself, as it looks this frame. Returns where it takes clicks of its own.
    fn paint_row_look(&mut self, l: &List, motion: &Motion, shown: &Shown, rp: &Painter, glide_key: Option<AgentKey>, pointer: &Pointer) -> RowHits {
        let (f, key, row, data) = (l.f, shown.key, shown.row, &shown.item.data);
        let (seen, primary, pinned) = shown.mark;
        let look = RowLook {
            selected: glide_key == Some(key),
            focused: f.focused,
            hover: f.ui.ctx().animate_bool_with_time(f.id(("hover", key)), pointer.hovered, if f.animate { HOVER_TIME } else { 0.0 }),
            seen,
            primary,
            pinned,
            open: ((row.parent.is_none() && data.rows.teams[row.team].opens()) || matches!(row.kind, RowKind::NotesGroup | RowKind::NoteFolder))
                .then(|| motion.teams.get(l.now, &key)),
            held: pointer.held,
            liquid: self.view.blobs.get(key),
        };
        let hits = paint::row(f, rp, &shown.placed, row, &data.layout.metrics, &look);
        self.shifted(Held::Row(key), hits.shifted);
        hits
    }
}

/// The row of `key` where the motion has it now, unless it's out of sight.
fn shown_row<'a>(l: &List, motion: &'a Motion, marks: &Marks, key: AgentKey) -> Option<Shown<'a>> {
    let item = motion.rows.get(&key)?;
    let (placed, row) = (item.data.placed(), item.data.row());
    let shift = l.origin + Vec2::new(0.0, item.y(l.now) - placed.rect.top());
    let rect = placed.rect.translate(shift);
    if !rect.intersects(l.body) {
        return None;
    }
    let placed = Placed {
        row: placed.row,
        rect,
        level: placed.level,
        avatar: placed.avatar.translate(shift),
        text_x: placed.text_x + shift.x,
        last: placed.last,
    };
    Some(Shown { key, item, row, placed, mark: marks.get(&key).copied().unwrap_or_default() })
}
