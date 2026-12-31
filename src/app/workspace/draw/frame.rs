//! One frame of the pane area: lays out the shown tab's panes, follows a header drag and
//! the divider drags, paints them in order (ghosts, the tab's panes, pinned, dragged and
//! visiting ones) and schedules the next blink.

use std::collections::HashMap;
use std::time::Duration;

use egui::{CursorIcon, Id, Painter, Pos2, Rect, Sense, Shape, Ui, Vec2};
use egui_glass::Material;

use crate::app::animation::handoff::FocusedCard;
use crate::app::animation::pane_motion::{DrawnCard, Ghost};
use crate::app::animation::tab_switch::Shown;
use crate::app::animation::transition;
use crate::app::workspace::draw::cut::cut_out;
use crate::app::workspace::draw::header::{TitleStyle, header_label};
use crate::app::workspace::draw::pane::{CARD_BORDER, glass_focus};
use crate::app::workspace::draw::{DrawBuffers, PANE_RADIUS, PaneView};
use crate::app::workspace::layout::Divider;
use crate::app::workspace::panes::pane_drag::DragFrame;
use crate::app::{App, PANE_GAP};
use crate::pane::{Axis, PaneId};
use crate::ui::surfaces::backdrop::Backdrop;
use crate::ui::surfaces::paint;
use crate::ui::theme::Theme;

/// Half the cursor's blink cycle: how long it stays shown, and then hidden.
pub(super) const BLINK_INTERVAL: Duration = Duration::from_millis(600);
/// How far toward one side a dragged divider can push a split.
const MIN_SPLIT_RATIO: f32 = 0.08;
/// How far toward the other side.
const MAX_SPLIT_RATIO: f32 = 0.92;
/// The opacity of a closing pane's title.
const GHOST_TITLE_ALPHA: f32 = 0.85;
/// How far from the card's right edge a closing pane's title has faded out.
const GHOST_TITLE_INSET: f32 = 20.0;
/// The text size of a closing pane's title.
const GHOST_TITLE_FONT: f32 = 13.5;

/// How long until the cursor's next blink, `now` seconds into the app's run.
fn next_blink(now: f64) -> Duration {
    let (ms, interval) = (now * 1000.0, BLINK_INTERVAL.as_millis() as f64);
    Duration::from_millis((interval - ms % interval) as u64 + 1)
}

impl App {
    pub(in crate::app) fn panes_area(&mut self, ui: &mut Ui, area: Rect, theme: &Theme) {
        let mut bufs = std::mem::take(&mut self.frame.draw_bufs);
        self.panes_area_with(ui, area, theme, &mut bufs);
        self.frame.draw_bufs = bufs;
        let panes = &self.panes;
        self.anim.title_rolls.retain(|id| panes.get(id).is_some());
        self.frame.cursors.retain(|id, _| panes.get(*id).is_some());
        self.frame.moved.retain(|id, _| panes.get(*id).is_some());
    }

    /// [`Self::panes_area`], with the frame's lists in `bufs`.
    fn panes_area_with(&mut self, ui: &mut Ui, area: Rect, theme: &Theme, bufs: &mut DrawBuffers) {
        self.frame.term_rects.clear();
        self.frame.term_views.clear();
        self.frame.card_rects.clear();
        self.frame.focused_card = None;
        let ctx = ui.ctx().clone();
        let headers = self.cfg.pane_headers.then(|| self.header_height());
        let ppp = ctx.pixels_per_point();
        let zoom = self.zoom_scale(area, ppp, bufs);
        self.set_zoom_font(&ctx, zoom);
        let Some(tab_uid) = self.cur_tab().map(|t| t.uid) else { return };
        // A newly shown tab takes over from the last one (`tab-animation`).
        let shown = Shown {
            uid: tab_uid,
            pos: if self.tabs.home_shown() { -1 } else { self.tabs.active() as isize },
            area,
            origin: self.drop_origin(tab_uid, area),
            vertical: self.cfg.sidebar(),
            style: self.cfg.tab_animation,
        };
        let sheets = ui.painter().add(Shape::Noop);
        let sheet = self.anim.switch.begin(ui, &shown);
        bufs.clear();
        let DrawBuffers { rects, dividers, views, lifted } = bufs;
        match self.cur_tab() {
            Some(tab) if tab.zoomed => rects.push((tab.focused, area)),
            Some(tab) => tab.root.layout(area, PANE_GAP, rects, dividers),
            None => return,
        }
        let DragFrame { goals, held, mini, dropped } = self.track_pane_drag(&ctx, area, rects);
        if held.is_some() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        // Carried over from another tab: drawn over this one's panes, not laid out with them.
        let visitor = held.filter(|(id, _)| !rects.iter().any(|(r, _)| r == id));
        // Pinned panes start where the last tab drew them, not where this one last did.
        if self.frame.drawn_tab.replace(tab_uid) != Some(tab_uid)
            && let Some(tab) = self.tabs.current_mut().filter(|t| t.uid == tab_uid)
        {
            for &(id, rect) in rects.iter().filter(|(id, _)| self.sticky.contains(*id)) {
                let from = self.frame.drawn_cards.iter().find(|d| d.id == id).copied();
                tab.motion.arrive(&ctx, id, rect, from, tab.zoomed, transition::length(shown.style));
            }
        }
        let Some(zoomed) = self.collect_views(&ctx, tab_uid, rects, &goals, held, mini, views) else { return };
        self.frame.drawn_cards.clear();
        self.frame.drawn_cards.extend(views.iter().map(|v| DrawnCard { id: v.id, card: v.card, scaled: v.scale_content || zoomed }));
        let mut pinned = split_off_overlays(views, lifted, |id| self.is_sticky(id));
        // One on the move goes over those in their place (it may come from a zoom).
        pinned.sort_by_key(|p| p.arriving);
        self.paint_ghosts(ui, tab_uid, theme, headers);
        self.pending.extend(dropped);
        for (id, t) in self.panes.terminals() {
            t.set_visible(rects.iter().any(|(r, _)| *r == id) || visitor.is_some_and(|(v, _)| v == id));
        }
        self.drag_dividers(ui, tab_uid, dividers);

        let blink_on = blink_phase_on(ui);
        self.frame.focused_card = focused_card(views);
        // Whether anything drawn blinks, and so needs the next frame on time.
        let mut blinks = false;
        for pane in views.iter() {
            blinks |= self.draw_pane(ui, pane, theme, blink_on);
        }
        self.anim.switch.end(ui, sheet);
        // Over the sheet: they don't leave with the old tab, but stay still while it gives way
        // to another, or ease to their length in that one, over the panes sharing their band.
        for pane in pinned.iter().chain(lifted.iter()) {
            if pane.arriving && !pane.lifted {
                cut_out(ui, sheets, pane.card.expand(PANE_GAP));
            }
            blinks |= self.draw_pane(ui, pane, theme, blink_on);
        }
        if let Some((id, card)) = visitor {
            self.visiting_pane(ui, id, card, mini, theme, blink_on);
        }

        // Keep blinking cursors blinking. Nothing blinks in an idle or unfocused window, and
        // it is left asleep rather than woken every interval to draw the same frame.
        if blinks {
            ui.ctx().request_repaint_after(next_blink(ui.input(|i| i.time)));
        }
    }

    /// Fills `views` with the panes of tab `uid`, laid out at `rects`, where its motion puts
    /// them this frame, in paint order. Returns whether it is zoomed; `None` if it is gone. It
    /// may not be the shown tab any more: a pane drag shows another one mid-frame.
    #[allow(clippy::too_many_arguments)]
    fn collect_views(
        &mut self,
        ctx: &egui::Context,
        uid: u64,
        rects: &[(PaneId, Rect)],
        goals: &HashMap<PaneId, Rect>,
        held: Option<(PaneId, Rect)>,
        mini: bool,
        views: &mut Vec<PaneView>,
    ) -> Option<bool> {
        let dragging = held.map(|(id, _)| id);
        let tab = self.tabs.all_mut().find(|t| t.uid == uid)?;
        let focused = tab.focused;
        let multi = rects.len() > 1;
        for p in tab.motion.frame(ctx, rects, goals, held) {
            views.push(PaneView {
                id: p.id,
                card: p.card,
                target: p.target,
                focused: p.id == focused,
                focus: tab.motion.focus_amount(ctx, p.id, p.id == focused),
                multi,
                lifted: Some(p.id) == dragging,
                alpha: p.alpha,
                on_top: p.on_top,
                arriving: p.arriving,
                scale_content: p.scale_content || (mini && Some(p.id) == dragging),
            });
        }
        // The dragged card goes over the others (and a pane shrinking out of a zoom over
        // the panes fading back in).
        views.sort_by_key(|v| (v.lifted, v.on_top));
        Some(tab.zoomed)
    }

    /// Closed panes of tab `uid` fade out underneath the panes growing into their space.
    fn paint_ghosts(&self, ui: &Ui, uid: u64, theme: &Theme, headers: Option<f32>) {
        // Closing panes are unfocused glass over the wallpaper.
        let backdrop = Backdrop::get(ui.ctx());
        let ghost_glass = backdrop.wallpaper.then(|| paint::pane_material(self.cfg.background, self.cfg.background_opacity, backdrop.blurred, 0.0));
        let now = ui.input(|i| i.time);
        let Some(tab) = self.tabs.all().find(|t| t.uid == uid) else { return };
        for g in tab.motion.ghosts() {
            paint_ghost(ui.painter(), g, now, theme, headers, ghost_glass);
        }
    }

    /// A pane dragged here from another tab, held at `card`. Its terminal keeps the size of
    /// its slot back home, and it takes no part in this tab's hit-testing.
    fn visiting_pane(&mut self, ui: &mut Ui, id: PaneId, card: Rect, mini: bool, theme: &Theme, blink_on: bool) {
        let Some(slot) = self.input.pane_drag.as_ref().map(|d| d.slot) else { return };
        let pane = PaneView {
            id,
            card,
            target: slot,
            focused: false,
            focus: 1.0,
            multi: true,
            lifted: true,
            alpha: 1.0,
            on_top: true,
            arriving: false,
            scale_content: mini,
        };
        let Some(kind) = self.pane_kind(id) else { return };
        self.draw_content(ui, kind, &pane, theme, blink_on);
        // It takes no part in this tab's mouse hit-testing.
        self.frame.term_rects.retain(|(p, _)| *p != id);
    }

    /// Where tab `uid` is in the strip (its tab, or the Files label), brought onto the
    /// nearest edge of the pane area: where the ink drops when it is shown.
    fn drop_origin(&self, uid: u64, area: Rect) -> Pos2 {
        let at = if self.tabs.home_shown() { self.chrome.strip.files_rect } else { self.chrome.strip.tab_rects.get(&uid).map(|d| d.rect) };
        at.map_or(area.center_top(), |r| area.clamp(r.center()))
    }

    /// While the shown tab is zoomed: its zoomed pane and how much bigger its terminal area
    /// is than in its slot, so its text scales up to keep the same grid.
    fn zoom_scale(&self, area: Rect, ppp: f32, bufs: &mut DrawBuffers) -> Option<(PaneId, f32)> {
        let tab = self.cur_tab().filter(|t| t.zoomed)?;
        bufs.clear();
        tab.root.layout(area, PANE_GAP, &mut bufs.rects, &mut bufs.dividers);
        let slot = bufs.rects.iter().find(|(id, _)| *id == tab.focused)?.1;
        let (full, slot) = (self.term_rect_for(area, ppp), self.term_rect_for(slot, ppp));
        if !slot.is_positive() {
            return None;
        }
        Some((tab.focused, (full.width() / slot.width()).min(full.height() / slot.height()).max(1.0)))
    }

    /// Dragging the gaps between split panes resizes them.
    fn drag_dividers(&mut self, ui: &Ui, tab_uid: u64, dividers: &[Divider]) {
        for div in dividers {
            let resp = ui.interact(div.rect, Id::new(("divider", tab_uid, &div.path)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(match div.axis {
                    Axis::Horizontal => CursorIcon::ResizeHorizontal,
                    Axis::Vertical => CursorIcon::ResizeVertical,
                });
            }
            if !resp.dragged() {
                continue;
            }
            if let Some(pos) = resp.interact_pointer_pos() {
                let ratio = match div.axis {
                    Axis::Horizontal => (pos.x - div.parent.left()) / div.parent.width(),
                    Axis::Vertical => (pos.y - div.parent.top()) / div.parent.height(),
                };
                self.set_split_ratio(&div.path, ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO));
            }
        }
    }
}

/// Takes out of `views` what is drawn after the tab's sheet, so a tab switch doesn't carry
/// it off with the old tab: returns the pinned panes and moves the dragged card into `lifted`.
fn split_off_overlays(views: &mut Vec<PaneView>, lifted: &mut Vec<PaneView>, sticky: impl Fn(PaneId) -> bool) -> Vec<PaneView> {
    let pinned: Vec<PaneView> = views.extract_if(.., |v| sticky(v.id)).collect();
    if let Some(i) = views.iter().position(|v| v.lifted) {
        lifted.extend(views.drain(i..));
    }
    pinned
}

/// Whether this frame is in the half of the blink cycle that shows the cursor.
fn blink_phase_on(ui: &Ui) -> bool {
    let ms = ui.input(|i| i.time * 1000.0) as u128;
    (ms / BLINK_INTERVAL.as_millis()).is_multiple_of(2)
}

/// Where the connect screen's card lands (`animation/handoff.rs`): the layout's rect,
/// not where the card is drawn mid-animation.
fn focused_card(views: &[PaneView]) -> Option<FocusedCard> {
    views.iter().find(|v| v.focused).map(|v| FocusedCard {
        rect: v.target,
        ring: if v.multi { v.focus } else { 0.0 },
        focus: glass_focus(v),
        label: None,
    })
}

/// A closed pane on its way out: its last frame, collapsing toward its outer edge and fading.
/// `header` is the pane-header height, if headers are shown.
fn paint_ghost(painter: &Painter, g: &Ghost, now: f64, theme: &Theme, header: Option<f32>, glass: Option<Material>) {
    let (card, shift, alpha) = g.at(now);
    let mut p = painter.clone();
    p.multiply_opacity(alpha);
    if let Some(mat) = glass {
        paint::pane_glass(&p, card, PANE_RADIUS, &mat, None);
    } else {
        paint::card(&p, card, PANE_RADIUS, theme.card, 0.0, None);
    }
    let clip = p.with_clip_rect(card.shrink(CARD_BORDER));
    if let Some(h) = header {
        let header = Rect::from_min_size(card.min, Vec2::new(card.width(), h));
        header_label(
            &clip,
            header,
            &g.process,
            &g.title,
            TitleStyle { color: theme.text.gamma_multiply(GHOST_TITLE_ALPHA), right: header.right() - GHOST_TITLE_INSET, font: GHOST_TITLE_FONT },
        );
    }
    clip.extend(g.shapes.iter().cloned().map(|mut s| {
        s.translate(shift);
        s
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_blink_is_at_the_next_multiple_of_the_interval() {
        assert_eq!(next_blink(0.0), Duration::from_millis(601));
        assert_eq!(next_blink(0.5), Duration::from_millis(101));
        assert_eq!(next_blink(1.25), Duration::from_millis(551));
    }
}
