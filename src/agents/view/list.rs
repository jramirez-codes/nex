//! The list's drawing, in the order it paints: the section headers, each team's card with its
//! own glass, the selection's glass gliding over them, the connectors, then the rows with
//! their clicks. What the painters share in a frame is [`List`].

use std::collections::HashMap;

use egui::{Painter, Pos2, Rect, Sense, Vec2};

use crate::agents::model::AgentKey;
use crate::agents::motion;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::connectors;
use crate::agents::view::paint::{self, CardLook, RowLook, connector_marks, section_header};
use crate::agents::view::rows::{NoteItem, NoteRow, RowKind};
use crate::agents::view::state::motion_state::Motion;
use crate::agents::view::state::reveal::Held;
use crate::agents::view::{Frame, LaidOut};
use crate::agents::{AgentsPane, Request};
use crate::ui::dropdown::{DropdownItem, dropdown, dropdown_id};
use crate::ui::glide::Lerp;
use crate::ui::icons;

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
        f.ui.ctx().animate_bool_with_time(f.id(("card-hover", key)), on, if f.animate { 0.12 } else { 0.0 })
    }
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
        let mut motion = std::mem::take(&mut self.view.motion);

        self.paint_headers(&l, &motion);
        let Cards { marks, glide_key } = self.paint_team_cards(&l, &motion);
        self.paint_selection_glass(&l, &motion, glide_key);
        self.paint_connectors(&l, &motion);
        self.paint_rows(&l, &motion, &marks, glide_key, holding, open_note);
        // A hold whose row isn't drawn (or a right click's the pointer left) is over.
        if self.view.reveal.is_some_and(|r| !r.drawn) {
            self.view.reveal = None;
        }
        motion.forget_gone(now);
        let gliding = self.view.glass.as_ref().is_some_and(|g| g.t(now) < 1.0);
        let busy = motion.busy(now) || gliding || self.view.reveal.is_some();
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

    /// What `Delete` on row `key` asks for when it is a note's: delete that note, the row's
    /// name being its title. `None` for any other row.
    pub(in crate::agents) fn delete_note_request(&self, key: AgentKey) -> Option<Request> {
        let note = self.view.note_rows.get(&key)?;
        let NoteItem::Note { file, identity, .. } = &note.item else { return None };
        let title = self.view.rows.as_ref()?.rows.iter().find(|r| r.key() == key).map(|r| r.name.clone())?;
        Some(Request::DeleteNote { folder: note.folder.clone(), file: file.clone(), title, identity: identity.clone() })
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
        let (f, h, ui, now, origin, body) = (l.f, &l.h, l.f.ui, l.now, l.origin, l.body);
        // Members first, so a team's top row is over them as they slide under it.
        let mut pressed = None;
        let mut order = std::mem::take(&mut self.view.order);
        order.clear();
        order.extend(motion.rows.iter().map(|(key, item)| (item.data.row().parent.is_none(), item.y(now), *key)));
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        for &(_, _, key) in &order {
            let Some(item) = motion.rows.get(&key) else { continue };
            let (placed, row) = (item.data.placed(), item.data.row());
            let shift = origin + Vec2::new(0.0, item.y(now) - placed.rect.top());
            let rect = placed.rect.translate(shift);
            if !rect.intersects(body) {
                continue;
            }
            let placed = Placed {
                row: placed.row,
                rect,
                level: placed.level,
                avatar: placed.avatar.translate(shift),
                text_x: placed.text_x + shift.x,
                last: placed.last,
            };
            let leaving = item.leaving;
            let mut hovered = false;
            let mut held = None;
            let mut hit = None;
            if !leaving {
                hit = h.interact(rect, ("row", key));
                hovered = hit.as_ref().is_some_and(|h| h.hovered()) || ui.rect_contains_pointer(rect.intersect(h.clip));
                held = self.hold(hit.as_ref(), hovered, Held::Row(key), now);
                if hit.as_ref().is_some_and(|h| h.is_pointer_button_down_on()) {
                    pressed = Some(key);
                }
                if !holding && hit.as_ref().is_some_and(|h| h.clicked()) {
                    self.activate(key);
                    ui.ctx().request_repaint();
                }
            }
            let (seen, primary, pinned) = marks.get(&key).copied().unwrap_or_default();
            let mut rp = l.bp.clone();
            rp.multiply_opacity(item.opacity(now));
            // A member on screen: its own glass under it, as a card's.
            let strength = seen * f32::lerp(paint::GLASS_FAINT, paint::GLASS_FULL, primary) * l.own(glide_key, key);
            if row.parent.is_some() && strength > 0.01 {
                let (at, radius) = paint::row_glass(rect, false, placed.last);
                paint::glass(&rp, at, radius, strength, f.theme.accent);
                self.view.drawn_glass.push((key, at, strength * item.opacity(now)));
            }
            // The note open in a note pane is marked as a member on screen is.
            let is_open = matches!(&row.note, Some(NoteRow { folder, item: NoteItem::Note { file, .. }, .. })
                if open_note.is_some_and(|(d, n)| d == folder && n == file));
            if is_open {
                let (at, radius) = paint::row_glass(rect, false, placed.last);
                paint::glass(&rp, at, radius, paint::GLASS_FULL * 0.7, f.theme.accent);
                self.view.drawn_glass.push((key, at, paint::GLASS_FULL * 0.7 * item.opacity(now)));
            }
            let look = RowLook {
                selected: glide_key == Some(key),
                focused: f.focused,
                hover: ui.ctx().animate_bool_with_time(f.id(("hover", key)), hovered, if f.animate { 0.12 } else { 0.0 }),
                seen,
                primary,
                pinned,
                open: ((row.parent.is_none() && item.data.rows.teams[row.team].opens()) || row.kind == RowKind::NotesGroup)
                    .then(|| motion.teams.get(now, &key)),
                held,
            };
            let hits = paint::row(f, &rp, &placed, row, &item.data.layout.metrics, &look);
            self.shifted(Held::Row(key), hits.shifted);
            if leaving {
                continue;
            }
            // Over the row's own click (the later one takes it).
            if let Some(c) = hits.chevron
                && let Some(resp) = h.interact(c, ("chevron", key))
            {
                if resp.clicked() {
                    if row.note.is_some() {
                        self.note_click(key);
                    } else {
                        self.selected = Some(key);
                        self.toggle_team(key);
                    }
                    ui.ctx().request_repaint();
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            // A note's ⋮: its glass menu deletes the note. A mouse right-click on the row opens
            // it too; a finger's long press (which egui also calls a right click) opens nothing.
            if let Some(more) = hits.more
                && let Some(button) = h.interact(more, ("more", key))
            {
                let finger = self.view.reveal.is_some_and(|r| r.touch);
                let right_clicked =
                    [hit.as_ref(), Some(&button)].into_iter().flatten().any(|r| r.secondary_clicked() && !r.long_touched()) && !finger;
                if right_clicked {
                    egui::Popup::open_id(ui.ctx(), dropdown_id(&button));
                }
                if button.clicked() || right_clicked {
                    self.selected = Some(key);
                    self.view.jumped = false;
                    self.view.jumping = None;
                    ui.ctx().request_repaint();
                }
                let delete = DropdownItem { label: "Delete", icon: icons::icon_trash, danger: true };
                if dropdown(&button, &[delete]).is_some() {
                    self.requests.extend(self.delete_note_request(key));
                }
                button.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if let Some((r, path)) = hits.worktree {
                let r = r.intersect(h.clip);
                if r.is_positive() {
                    ui.interact(r, f.id(("worktree", key)), Sense::hover()).on_hover_text(path);
                }
            }
            if let Some(resp) = hit {
                // Right-click on an agent's card: make a note in its folder. Only where the card
                // has its Notes group, so never for a host that can't keep notes (an older
                // nex-host) or hasn't been listed yet. Not a finger's long press, which is the
                // hold that scrolls cut-off lines (and egui would take it for a right click too).
                let finger = self.view.reveal.is_some_and(|r| r.touch);
                if let Some(folder) = item.data.rows.new_note_folder(placed.row).filter(|_| !finger) {
                    let card = item.data.rows.teams[row.team].key;
                    resp.context_menu(|ui| {
                        if ui.button("New note").clicked() {
                            self.requests.push(Request::NewNote { folder: folder.clone() });
                            // Open the card and its group, so the new note shows.
                            self.expanded.insert(card);
                            self.notes_open.insert(folder.clone(), true);
                            ui.close();
                        }
                    });
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        }
        self.view.order = order;
        self.view.pressed = pressed;
    }
}
