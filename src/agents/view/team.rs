//! A team's card: its lead's header, then its helpers as capsules (closed) or an inset list
//! (open).

use std::sync::Arc;

use egui::{Align2, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::agents::AgentsPane;
use crate::agents::group::Member;
use crate::agents::model::{Agent, AgentKey, Status};
use crate::agents::motion::TeamMotion;
use crate::agents::view::card::Card;
use crate::agents::view::layout::{capsule_layout, chevron_hit, indent_cap, list_rect, row_level, row_text_x, shown_members, team_height};
use crate::agents::view::paint::{Look, TileLook, agent_header, branch_lines, card_body, helper_row, member_glyph, needs_you_tint, tile_look};
use crate::agents::view::reveal::Held;
use crate::agents::view::text::member_detail;
use crate::agents::view::{ASLEEP_OPACITY, CAPSULE_H, CARD_H, Frame, MORE_H, MORE_W, ROW_H, ROWS_SHOWN, STRIP_H, status_color, viewing};
use crate::ui;
use crate::ui::theme::{ACCENT, lighten, white_alpha};

impl AgentsPane {
    /// A team: its lead's header (with a disclosure chevron and the team's size), then its
    /// helpers as capsules (closed) or an inset list (open), cross-fading as the card grows.
    /// `inside`: where its rows and capsules are; `slide`: whether they glide to new places.
    /// `holding`: a hold was under way as the frame began (its release opens nothing).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn team_card(
        &mut self,
        f: &Frame,
        p: &Painter,
        r: Rect,
        card: &Card,
        look: Look,
        leaving: bool,
        inside: &mut TeamMotion,
        slide: bool,
        holding: bool,
    ) {
        let g = &*card.group;
        let key = g.key();
        // A helper that has just finished draws its tick in, in its capsule and its row.
        inside.note_statuses(f.time, f.animate, g.members.iter().map(|m| &*m.agent));
        let open = self.expanded.get(&key).copied();
        let closed_h = team_height(g, None);
        let open_h = team_height(g, Some(open.unwrap_or(false)));
        // How open it is, from the card's height as it eases between the two.
        let t = if open_h > closed_h { ((r.height() - closed_h) / (open_h - closed_h)).clamp(0.0, 1.0) } else { 0.0 };
        card_body(p, r, &look);
        let head = Rect::from_min_size(r.min, Vec2::new(r.width(), CARD_H));
        let (pill, shifted) = agent_header(f, p, head, &g.lead, &look, &card.header, Some(t));
        self.shifted(Held::Card(key), shifted);

        // Clicking the chevron opens and closes it (over the header's own click, which
        // jumps to the lead); so do the capsules while it's closed, but a sub-agent's, which
        // jumps to the agent running it.
        if !leaving && let Some(hit) = f.interact(chevron_hit(pill), ("chevron", key)) {
            if hit.clicked() {
                self.selected = Some(key);
                self.toggle_team(key);
            }
            hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let toggle_area = Rect::from_min_max(Pos2::new(r.left(), head.bottom()), Pos2::new(r.right(), head.bottom() + STRIP_H)).intersect(r);
        if !leaving
            && t < 0.01
            && let Some(hit) = f.interact(toggle_area, ("strip", key))
        {
            if hit.clicked() {
                self.selected = Some(key);
                self.toggle_team(key);
            }
            hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        }

        // A hairline under the header, inset like a grouped list's separators.
        let sep_alpha = 1.0 - t;
        if sep_alpha > 0.01 {
            let y = head.bottom();
            p.line_segment(
                [Pos2::new(r.left() + 14.0, y), Pos2::new(r.right() - 14.0, y)],
                Stroke::new(1.0_f32, white_alpha((12.0 * sep_alpha) as u8)),
            );
            let mut sp = p.clone();
            sp.multiply_opacity(sep_alpha);
            let subs =
                capsules(f, &sp, Rect::from_min_size(Pos2::new(r.left() + 14.0, y), Vec2::new(r.width() - 28.0, STRIP_H)), card, inside, slide);
            // Over the strip's click (the later one takes it).
            for (pane, cap) in subs {
                if !leaving
                    && t < 0.01
                    && let Some(hit) = f.interact(cap, ("capsule", pane))
                {
                    if hit.clicked() {
                        self.jump(pane);
                    }
                    hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            }
        } else {
            inside.close_capsules();
        }
        if t > 0.01 {
            let mut lp = p.with_clip_rect(p.clip_rect().intersect(r.shrink(1.0)));
            lp.multiply_opacity(t);
            self.helper_list(f, &lp, r, card, open.unwrap_or(false), t > 0.99 && !leaving, inside, slide, holding);
        } else {
            inside.close_rows();
        }
    }

    /// An open team's helpers: one row each (tile, tag and task, folder, status), hairlines
    /// between, "Show all" when there are more than fit. `live`: settled, so rows take clicks.
    /// Each row is drawn where `inside` has it on the way to its slot (`slide`: gliding
    /// there), the one whose helper just changed state over the others. `holding`: as for
    /// [`team_card`](Self::team_card).
    #[allow(clippy::too_many_arguments)]
    fn helper_list(
        &mut self,
        f: &Frame,
        p: &Painter,
        r: Rect,
        card: &Card,
        all: bool,
        live: bool,
        inside: &mut TeamMotion,
        slide: bool,
        holding: bool,
    ) {
        let g = &*card.group;
        let list = list_rect(r);
        p.rect_filled(list, 10, white_alpha(6));
        let key = g.key();
        let now = f.time;
        let rows = shown_members(g, all);
        let cap = indent_cap(list.width());
        let slots: Vec<(&Member, &str, f32, usize)> = rows
            .iter()
            .zip(&card.members)
            .enumerate()
            .map(|(i, (m, t))| (m, t.tag.as_str(), i as f32 * ROW_H, row_level(&card.branches[i], cap)))
            .collect();
        inside.update_rows(now, slide, &slots);
        // Each row's "Viewing" mark fades in and out with its helper on screen.
        for m in inside.rows.values_mut() {
            let seen = if m.leaving {
                None
            } else {
                match card.member_index(m.member.agent.pane) {
                    Some(i) => viewing::seen_under(f.viewing, &m.member.agent, card.parent(i)),
                    None => viewing::member_seen(f.viewing, g, &m.member),
                }
            };
            m.seen.set(now, seen, f.animate);
        }
        // A pipeline among the helpers: its tile's ring and badge, from its own stages.
        let mut tiles: Vec<(AgentKey, TileLook)> = Vec::new();
        for n in &card.nested {
            let member = &g.members[n.member];
            let Some(row) = inside.rows.get_mut(&member.agent.pane) else { continue };
            let (progress, status, working) = n.state;
            let viewed = |a: &Agent| f.viewing.of(a).is_some();
            let seen = !row.leaving && (viewed(&member.agent) || n.stages.iter().any(|&j| viewed(&g.members[j].agent)));
            row.tile.update(now, progress, status, seen, f.animate);
            tiles.push((member.agent.pane, tile_look(f, &row.tile, working)));
        }

        // The hairlines stay where the slots are, each starting at its slot's text.
        for i in 0..rows.len() {
            if i + 1 < rows.len() || g.members.len() > rows.len() {
                let y = list.top() + (i + 1) as f32 * ROW_H;
                p.line_segment(
                    [Pos2::new(row_text_x(list.left(), row_level(&card.branches[i], cap)), y), Pos2::new(list.right(), y)],
                    Stroke::new(1.0_f32, white_alpha(10)),
                );
            }
        }
        branch_lines(p, list, &card.branches, rows.len());

        // Settled rows first, then the ones making room, then the ones whose helper changed
        // state (the latest on top), each on a backing so it reads as it passes over.
        // Each row's place in that order worked out once, not at every comparison.
        let mut order: Vec<((bool, bool), f64, AgentKey)> = inside
            .rows
            .iter()
            .map(|(id, m)| {
                let sliding = m.sliding(now);
                ((m.status_change && sliding, sliding), m.changed, *id)
            })
            .collect();
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        let backing = lighten(f.theme.card.to_opaque(), 0.07);
        for ((over, _), _, id) in order {
            let m = &inside.rows[&id];
            let row = Rect::from_min_size(Pos2::new(list.left(), list.top() + m.y.get(now)), Vec2::new(list.width(), ROW_H));
            let mut rp = p.clone();
            rp.multiply_opacity(m.opacity.get(now) * if m.member.agent.asleep() { ASLEEP_OPACITY } else { 1.0 });
            let inner = row.shrink2(Vec2::new(4.0, 3.0));
            if over {
                // In as it sets off, out as it lands.
                let arc = (m.y.t(now) * std::f32::consts::PI).sin();
                rp.rect_filled(inner, 8, backing.gamma_multiply((arc * 4.0).min(1.0)));
            }
            let mut hovered = false;
            let hit = if live && !m.leaving { f.interact(row, ("row", id)) } else { None };
            let held = self.hold(hit.as_ref(), Held::Row(id), now);
            if let Some(hit) = hit {
                hovered = hit.hovered();
                if !holding && hit.clicked() {
                    self.jump(id);
                }
                hit.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            let seen = (m.seen.shown(now), m.seen.primary(now));
            let hover = f.ui.ctx().animate_bool_with_time(f.id(("row-hover", id)), hovered, 0.12);
            if hover > 0.0 {
                rp.rect_filled(inner, 8, white_alpha((8.0 * hover) as u8));
            }
            // As on a card, the keyboard's ring is drawn over the viewing one.
            let keyed = self.highlighted() == Some(id) && f.focused && !m.leaving;
            viewing::row_mark(&rp, inner, 8, seen.0, seen.1, !keyed);
            if keyed {
                rp.rect_stroke(inner, 8, Stroke::new(1.5_f32, ACCENT.gamma_multiply(0.85)), StrokeKind::Inside);
            }
            let glyph = (inside.tick(now, id), tiles.iter().find(|(p, _)| *p == id).map(|(_, t)| *t));
            // Its folder as worked out with the card, unless the row still shows an agent the
            // card has moved on from (fading out).
            let own = card.member_index(id).filter(|&i| Arc::ptr_eq(&g.members[i].agent, &m.member.agent));
            let detail = match own {
                Some(i) => std::borrow::Cow::Borrowed(card.members[i].detail.as_str()),
                None => std::borrow::Cow::Owned(member_detail(&m.member.agent)),
            };
            // At the level it was last listed at, so one fading out stays where it was.
            let shifted = helper_row(f, &rp, row, &m.member, m.level, (&m.tag, &detail), seen, glyph, held);
            self.shifted(Held::Row(id), shifted);
        }
        if g.members.len() > ROWS_SHOWN {
            let more = Rect::from_min_size(Pos2::new(list.left(), list.top() + rows.len() as f32 * ROW_H), Vec2::new(list.width(), MORE_H));
            let text = if all { "Show Fewer" } else { card.show_all.as_str() };
            let mut color = ACCENT;
            if live && let Some(hit) = f.interact(more, ("more", key)) {
                if hit.hovered() {
                    color = ACCENT.gamma_multiply(1.2);
                }
                if hit.clicked() {
                    self.expanded.insert(key, !all);
                }
                hit.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            p.text(more.center(), Align2::CENTER_CENTER, text, ui::paint::bold(12.5), color);
        }
    }
}

/// A closed team's helpers in `strip`: a capsule each (status and its tag's word), the lead's own
/// helpers only, with a pipeline among them opened into its stages after its name (see
/// [`capsule_layout`]). A capsule is drawn where `inside` has it on the way to its place
/// (`slide`: gliding there when the order changes); one going into the `+N` fades.
/// Returns where the sub-agents' capsules are, which take clicks of their own.
fn capsules(f: &Frame, p: &Painter, strip: Rect, card: &Card, inside: &mut TeamMotion, slide: bool) -> Vec<(AgentKey, Rect)> {
    let c = f.theme;
    let now = f.time;
    let steps = &card.strip;
    let y = strip.center().y;
    let font = ui::paint::bold(11.5);
    // The labels were worked out with the card; egui keeps their shaped text between frames.
    let galleys: Vec<_> = steps
        .iter()
        .zip(&card.labels)
        .map(|(step, label)| p.layout_no_wrap(label.clone(), font.clone(), if step.agent().is_some() { c.text_bright } else { c.text_dim }))
        .collect();
    let widths: Vec<f32> = steps.iter().zip(&galleys).map(|(s, g)| g.size().x + if s.agent().is_some() { 30.0 } else { 0.0 }).collect();
    let laid = capsule_layout(steps, &widths, strip.width());

    for &(from, to) in &laid.joins {
        p.line_segment([Pos2::new(strip.left() + from, y), Pos2::new(strip.left() + to, y)], Stroke::new(1.0_f32, white_alpha(40)));
    }
    if let Some((x, n)) = laid.more {
        let more = Rect::from_min_size(Pos2::new(strip.left() + x, y - CAPSULE_H / 2.0), Vec2::new(MORE_W, CAPSULE_H));
        p.rect_filled(more, 12, white_alpha(9));
        p.text(more.center(), Align2::CENTER_CENTER, format!("+{n}"), font, c.text_dim);
    }
    let mut placed: Vec<(AgentKey, f32)> = Vec::new();
    for (i, &x) in laid.xs.iter().enumerate() {
        match steps[i].agent() {
            Some(a) => placed.push((a.pane, x)),
            None => p.galley(Pos2::new(strip.left() + x, y - galleys[i].size().y / 2.0), galleys[i].clone(), c.text_dim),
        }
    }
    inside.update_capsules(now, slide, &placed);

    // The capsules on their way are drawn over the ones in place.
    let mut shown: Vec<(usize, &Agent, bool)> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(a) = step.agent()
            && let Some(m) = inside.capsules.get(&a.pane)
        {
            shown.push((i, a, m.x.moving(now)));
        }
    }
    shown.sort_by_key(|&(_, _, moving)| moving);
    let mut subs = Vec::new();
    for (i, a, _) in shown {
        let m = &inside.capsules[&a.pane];
        let mut cp = p.clone();
        let opacity = m.opacity.get(now);
        cp.multiply_opacity(opacity * if a.asleep() { ASLEEP_OPACITY } else { 1.0 });
        let cap = Rect::from_min_size(Pos2::new(strip.left() + m.x.get(now), y - CAPSULE_H / 2.0), Vec2::new(widths[i], CAPSULE_H));
        if a.team.sub && opacity > 0.5 {
            subs.push((a.pane, cap));
        }
        let color = status_color(a.status, c);
        let fill = if a.status == Status::NeedsYou { needs_you_tint(f) } else { white_alpha(9) };
        cp.rect_filled(cap, 12, fill);
        member_glyph(f, &cp, Pos2::new(cap.left() + 12.0, y), a.status, color, inside.tick(now, a.pane));
        cp.galley(Pos2::new(cap.left() + 21.0, y - galleys[i].size().y / 2.0), galleys[i].clone(), c.text_bright);
    }
    subs
}
