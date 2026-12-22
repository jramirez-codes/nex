//! Drawing the tabs: each tab of the title-bar or sidebar strip, its clicks and drag, and the
//! new-tab button.

use egui::{FontId, Id, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::animation::tab_close::TabDrawn;
use crate::app::chrome::titlebar::{PLUS_SIZE, sidebar_tile_parts};
use crate::app::input::press::HOLD;
use crate::app::workspace::panes::pane_drag::{DropTarget, SPRING_DELAY};
use crate::pane::PaneId;
use crate::ui::theme::{HOVER, HOVER_STRONG, Theme};
use crate::ui::widgets::{HoverShape, IconButton};
use crate::ui::{icons, surfaces::paint};

use super::attention::{attention_phase, paint_attention};
use super::icon::Tile;
use super::slots::TabSlots;
use super::{TAB_END_PAD, TAB_HOVER, TAB_ROUNDING, TAB_SEPARATOR, TITLE_FADE, TITLE_SIZE};

/// A sidebar tab's icon, as a part of its tile's icon square.
const SIDEBAR_ICON_SCALE: f32 = 0.84;

impl App {
    /// The terminal tabs, drawn into `slots` over the track and pill.
    pub(in crate::app) fn tab_strip(&mut self, ui: &Ui, slots: &TabSlots, theme: &Theme) {
        self.update_tab_attention();
        self.chrome.strip.tab_rects.clear();
        self.chrome.strip.tab_hits.clear();
        for i in 0..slots.shown {
            if self.tab_item(ui, slots, i, theme) {
                break;
            }
        }
        // A pane dragged onto the strip's empty space: a dashed slot for its new tab, just
        // past the last one (or, with no room, around the whole track).
        if self.input.pane_drag.as_ref().is_some_and(|d| d.over == Some(DropTarget::NewTab)) && slots.shown > 0 {
            let next = slots.rect(slots.shown as f32).shrink(1.0);
            let r = match self.chrome.strip.strip_rect {
                Some(strip) if strip.contains_rect(next) => next,
                _ => slots.rect(0.0).union(slots.rect(slots.shown as f32 - 1.0)),
            };
            dashed_slot(ui.painter(), r, theme);
        }
    }

    /// Marks a tab a pane is dragged over: tinted, with a bar filling up until it opens.
    fn paint_tab_drop_hint(&self, ui: &Ui, uid: u64, r: Rect, theme: &Theme) {
        let Some(d) = self.input.pane_drag.as_ref().filter(|d| d.over == Some(DropTarget::Tab(uid))) else { return };
        let painter = ui.painter();
        painter.rect_filled(r.shrink(1.0), TAB_ROUNDING, HOVER_STRONG);
        if let Some((_, since)) = d.hover.filter(|(u, _)| *u == uid) {
            let now = ui.input(|i| i.time);
            let f = (((now - since) / SPRING_DELAY) as f32).clamp(0.0, 1.0);
            let track = Rect::from_min_max(Pos2::new(r.left() + 10.0, r.bottom() - 4.0), Pos2::new(r.right() - 10.0, r.bottom() - 2.0));
            painter.rect_filled(track, 1, TAB_SEPARATOR);
            painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * f, track.bottom())), 1, theme.text_bright);
        }
    }

    /// One tab: icon (or pane deck), title, hover close button (not on phones); click to show,
    /// drag to reorder.
    /// In the vertical (sidebar) strip a tab is just a large icon, its title a tooltip.
    /// Returns `true` if the tabs were reordered (the rest of the strip is drawn next frame).
    fn tab_item(&mut self, ui: &Ui, slots: &TabSlots, i: usize, theme: &Theme) -> bool {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        let r = slots.rect(i as f32);
        let uid = self.tabs[i].uid;
        let resp = ui.interact(r, Id::new(("tab", uid)), Sense::click_and_drag());
        if self.tab_drag(&ctx, &resp, slots, i) {
            return true;
        }
        self.chrome.strip.tab_hits.push((uid, slots.clip.map_or(r, |c| r.intersect(c))));
        let active = self.tabs.shown_tab() == Some(i);
        let hovered = resp.hovered();
        if !active && hovered {
            painter.rect_filled(r.shrink(1.0), TAB_ROUNDING, TAB_HOVER);
        }
        self.paint_tab_drop_hint(ui, uid, r, theme);
        // The icon deck turns toward the focused pane; the tab's label is then read once, and
        // borrowed, for its icon and its title.
        let deck = self.tabs[i].deck_cards(&ctx, |id| id);
        let header = self.tab_header_pane(&self.tabs[i]);
        let (title, process) = self.pane_label(header);
        let (mark, title) = icons::title_mark(process, &title);
        let tile = self.pane_tile(&ctx, header, (process, mark));

        self.tab_separator(painter, slots, i, r);
        let parts = TabParts { r, uid, active, hovered, title, deck: &deck, tile };
        // The title borrows `self`, so the steps only draw and say what the tab was asked to
        // do; it is done once they have let go of the label.
        let click = if slots.vertical {
            self.sidebar_tab(ui, &resp, &parts, theme)
        } else {
            let (drawn, click) = self.title_bar_tab(ui, &resp, &parts, theme);
            self.chrome.strip.tab_rects.insert(uid, drawn);
            click
        };
        match click {
            Some(TabClick::Close) => self.pending.push(Action::CloseTab(i)),
            Some(TabClick::Show) => self.show_tab(i),
            None => {}
        }
        false
    }

    /// Tab `i`'s drag: on phones a swipe scrolls the strip unless the press was held a moment;
    /// otherwise it reorders. Returns `true` if the tabs were reordered; a drag starting shows the tab.
    fn tab_drag(&mut self, ctx: &egui::Context, resp: &Response, slots: &TabSlots, i: usize) -> bool {
        // Scrolling tabs swipe the strip when dragged, unless held a moment first.
        let scroll = slots.clip.is_some();
        if scroll && resp.drag_started_by(PointerButton::Primary) {
            let now = ctx.input(|i| i.time);
            let held = ctx.input(|i| i.pointer.press_start_time()).is_some_and(|t| now - t >= HOLD);
            self.chrome.strip.scroll.reordering = held;
            self.chrome.strip.scroll.swiping = !held;
        }
        let reorders = !scroll || self.chrome.strip.scroll.reordering;
        if reorders
            && resp.dragged_by(PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let target = slots.slot_at(pos);
            if target != i {
                self.tabs.move_tab(i, target);
                ctx.request_repaint();
                return true;
            }
        }
        if reorders && resp.drag_started_by(PointerButton::Primary) {
            self.show_tab(i);
        }
        false
    }

    /// The hairline separator after tab `i` (rect `r`), hidden wherever the pill covers it.
    fn tab_separator(&self, painter: &egui::Painter, slots: &TabSlots, i: usize, r: Rect) {
        // Hairline separators between neighbours, hidden wherever the pill covers them.
        let boundary = (i + 1) as f32;
        let covered = slots.pill_covers(boundary, if slots.vertical { r.bottom() } else { r.right() });
        if i + 1 < slots.shown && !covered {
            let seg = if slots.vertical {
                let sy = r.bottom();
                [Pos2::new(r.center().x - 10.0, sy), Pos2::new(r.center().x + 10.0, sy)]
            } else {
                let sx = r.right();
                [Pos2::new(sx, r.center().y - 8.0), Pos2::new(sx, r.center().y + 8.0)]
            };
            painter.line_segment(seg, Stroke::new(1.0_f32, TAB_SEPARATOR));
        }
    }

    /// A sidebar tab: a large icon (or pane deck) with the title underneath. Returns its click.
    fn sidebar_tab(&self, ui: &Ui, resp: &Response, tab: &TabParts<'_>, theme: &Theme) -> Option<TabClick> {
        let painter = ui.painter();
        // A large icon (or pane deck) with the title underneath.
        let (icon, text) = sidebar_tile_parts(tab.r);
        // A tad smaller than the tile's icon square, leaving room for the deck to fan out.
        let icon = Rect::from_center_size(icon.center(), icon.size() * SIDEBAR_ICON_SCALE);
        self.tab_icon(painter, tab.deck, tab.tile, icon, icons::SIDEBAR_STACK_STEP, true);
        if let Some(generation) = self.tab_attention(tab.uid) {
            let pulse = attention_phase(ui.ctx(), Id::new(("tab-attention", tab.uid)), self.cfg.animations, generation);
            paint_attention(painter, icon.left_top() + Vec2::splat(2.0), self.cfg.attention_color(), theme, pulse);
        }
        let color = if tab.active { theme.text_bright } else { theme.text_dim };
        paint::caption(painter, text, tab.title, FontId::proportional(12.0), color);
        let resp = resp.clone().on_hover_text(tab.title);
        TabClick::of(&resp, false)
    }

    /// A title-bar tab: icon (or pane deck), title, attention dot, hover close button. Returns where it was drawn and its click.
    fn title_bar_tab(&self, ui: &Ui, resp: &Response, tab: &TabParts<'_>, theme: &Theme) -> (TabDrawn, Option<TabClick>) {
        let painter = ui.painter();
        let TabParts { r, uid, active, hovered, title, deck, tile } = *tab;
        let icon = Rect::from_center_size(Pos2::new(r.left() + 19.0, r.center().y), Vec2::splat(20.0));
        let text_left = self.tab_icon(painter, deck, tile, icon, icons::STACK_STEP, false);
        let close_r = Rect::from_center_size(Pos2::new(r.right() - 15.0, r.center().y), Vec2::splat(18.0));
        // Phones have no hover (a tap counts as one), so no ×: tabs close from the pane
        // header's × instead, and the title gets the whole tab.
        let closable = !self.chrome.strip.scroll.on;
        let text_right = if closable && hovered { close_r.left() - 2.0 } else { r.right() - TAB_END_PAD };
        let title_color = if active { theme.text_bright } else { theme.text_dim };
        paint::faded_text(
            painter,
            Pos2::new(text_left, r.center().y),
            title,
            FontId::proportional(TITLE_SIZE),
            title_color,
            text_right - text_left,
            TITLE_FADE,
        );
        let drawn = TabDrawn { rect: r, close: close_r, icon, text_left, active };

        if let Some(generation) = self.tab_attention(uid) {
            let pulse = attention_phase(ui.ctx(), Id::new(("tab-attention", uid)), self.cfg.animations, generation);
            paint_attention(painter, icon.left_top() + Vec2::splat(1.0), self.cfg.attention_color(), theme, pulse);
        }

        // Close button only on hover, like Safari/Finder tabs.
        let close_clicked = closable
            && (hovered || ui.rect_contains_pointer(close_r))
            && IconButton::new(close_r, Id::new(("tab-close", uid)), theme.text_dim, theme.text_bright)
                .icon_rect(close_r.shrink(3.0))
                .hover(HoverShape::Circle(9.0), HOVER_STRONG)
                .show(ui, painter, icons::icon_close);
        (drawn, TabClick::of(resp, close_clicked))
    }

    pub(in crate::app::chrome) fn new_tab_button(&mut self, ui: &Ui, rect: Rect, cy: f32, theme: &Theme) {
        let plus = Rect::from_center_size(Pos2::new(rect.right() - 14.0 - PLUS_SIZE / 2.0, cy), Vec2::splat(PLUS_SIZE));
        if IconButton::new(plus, Id::new("new-tab"), theme.text, theme.text_bright).hover(HoverShape::Rounded(8), HOVER).show(
            ui,
            ui.painter(),
            icons::icon_plus,
        ) {
            self.pending.push(Action::NewTab);
        }
    }
}

/// Where a pane dropped on the tab strip's empty space would open: a faint, dashed slot.
fn dashed_slot(painter: &egui::Painter, r: Rect, theme: &Theme) {
    // Rounded like the tabs (and their hover tint).
    painter.rect_filled(r, TAB_ROUNDING, TAB_HOVER);
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut outline, r.shrink(0.5), egui::epaint::CornerRadiusF32::same(f32::from(TAB_ROUNDING)));
    if let Some(&first) = outline.first() {
        outline.push(first);
    }
    let stroke = Stroke::new(1.0_f32, theme.text_dim);
    painter.extend(Shape::dashed_line(&outline, stroke, 4.0, 3.0));
}

/// What a click on a tab asks for.
enum TabClick {
    Close,
    Show,
}

impl TabClick {
    /// A middle click (or `close`, the × clicked) closes the tab; a primary click shows it.
    fn of(resp: &Response, close: bool) -> Option<Self> {
        if close || resp.clicked_by(PointerButton::Middle) {
            Some(TabClick::Close)
        } else if resp.clicked_by(PointerButton::Primary) {
            Some(TabClick::Show)
        } else {
            None
        }
    }
}

/// What one tab draws this frame, for the step that paints it: its rect, uid, whether it is
/// the shown tab or hovered, its title, icon deck and tile.
#[derive(Clone, Copy)]
struct TabParts<'a> {
    r: Rect,
    uid: u64,
    active: bool,
    hovered: bool,
    title: &'a str,
    deck: &'a [(PaneId, f32)],
    tile: Tile<'a>,
}
