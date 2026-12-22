//! The title bar and its window buttons. It lays out the tab strip (`tabs/`) and the
//! workspace (Files / Agents) label (`workspace_label.rs`).

use egui::{Color32, Id, PointerButton, Pos2, Rect, Sense, Stroke, Ui, Vec2, ViewportCommand};

use crate::platform;
use crate::ui::surfaces::paint;
use crate::ui::theme::Theme;
use crate::ui::widgets::{is_fullscreen, is_maximized};

use crate::app::App;
use crate::app::chrome::workspace_label::LABEL_WIDTH;

pub(in crate::app) use crate::app::chrome::tabs::{TRACK_PAD, TabScroll, TabStrip};

pub(super) const PLUS_SIZE: f32 = 28.0;

/// The macOS-style "traffic light" window buttons.
#[derive(Clone, Copy)]
enum Light {
    Close,
    Minimize,
    Maximize,
}

impl Light {
    const ALL: [Light; 3] = [Light::Close, Light::Minimize, Light::Maximize];

    fn color(self) -> Color32 {
        match self {
            Light::Close => Color32::from_rgb(0xff, 0x5f, 0x57),
            Light::Minimize => Color32::from_rgb(0xfe, 0xbc, 0x2e),
            Light::Maximize => Color32::from_rgb(0x28, 0xc8, 0x40),
        }
    }

    /// The glyph shown on every light while the group is hovered: ×, − or +. `scale` is the
    /// light's size relative to the title bar's.
    fn paint_glyph(self, painter: &egui::Painter, center: Pos2, scale: f32) {
        let s = Stroke::new(1.2 * scale, Color32::from_black_alpha(150));
        let line = |a: Vec2, b: Vec2| {
            painter.line_segment([center + a * scale, center + b * scale], s);
        };
        match self {
            Light::Close => {
                line(Vec2::new(-2.5, -2.5), Vec2::new(2.5, 2.5));
                line(Vec2::new(-2.5, 2.5), Vec2::new(2.5, -2.5));
            }
            Light::Minimize => line(Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0)),
            Light::Maximize => {
                line(Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0));
                line(Vec2::new(0.0, -3.0), Vec2::new(0.0, 3.0));
            }
        }
    }

    fn press(self, ctx: &egui::Context) {
        match self {
            Light::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            Light::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Light::Maximize => toggle_maximized(ctx),
        }
    }
}

pub(in crate::app) fn toggle_maximized(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
}

impl App {
    /// Widgets are laid out left to right and registered in that order (later ones win hit
    /// tests), starting with the background drag area.
    pub(in crate::app) fn titlebar(&mut self, ui: &mut Ui, rect: Rect, theme: &Theme) {
        let ctx = ui.ctx().clone();
        self.chrome.strip.strip_rect = Some(rect);
        let drag = ui.interact(rect, Id::new("titlebar"), Sense::click_and_drag());
        if drag.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            toggle_maximized(&ctx);
        }

        let cy = rect.center().y;
        // Leave room for window buttons the OS draws over the title bar (macOS traffic lights),
        // which it hides in full screen.
        let overlaid = self.cfg.window_decorations && !is_fullscreen(&ctx);
        let inset = if overlaid { platform::WINDOW.titlebar_inset } else { 0.0 };
        let left = rect.left() + 18.0 + inset;
        let x = if self.cfg.window_controls { window_controls(ui, left, cy) } else { left };
        let label_right = if self.agents_tab_icon_only() { x + 25.0 } else { x + 30.0 + LABEL_WIDTH };
        let label_r = Rect::from_min_max(Pos2::new(x - 7.0, cy - 15.0), Pos2::new(label_right, cy + 15.0));
        let now = ctx.input(|i| i.time);
        self.advance_tab_ghosts(&ctx, now);
        let mut slots = self.horizontal_tab_slots(ui, label_r.right() + 6.0, rect.right() - PLUS_SIZE - 22.0, cy, now);
        // The active pill is painted once, beneath the label and the tabs, and glides
        // between them. While the active tab closes it folds into that tab's × and grows
        // back out onto the tab now showing.
        let target = slots.pill_rect(label_r);
        let pill = match self.chrome.strip.tab_ghosts.iter().rev().find(|g| g.drawn.active) {
            Some(g) => g.pill(now, target),
            None => target.map(|r| (r, 8.0)),
        };
        slots.pill_shape = pill.map(|(r, _)| r);
        // Scrolling tabs show only inside the track; the pill too, unless it is on (or
        // gliding from) the Agents label.
        let clipped = |clip: Rect| {
            let mut child = ui.new_child(egui::UiBuilder::new());
            child.set_clip_rect(clip.intersect(ui.clip_rect()));
            child
        };
        let tabs_ui = slots.clip.map(clipped);
        let tabs_ui = tabs_ui.as_ref().unwrap_or(ui);
        if let Some((r, radius)) = pill {
            let radius = radius.min(r.width().min(r.height()) / 2.0).max(0.0);
            let painter = match slots.clip {
                Some(clip) if slots.pill.is_some_and(|p| p < 0.0) => ui.painter().with_clip_rect(clip.union(label_r)),
                _ => tabs_ui.painter().clone(),
            };
            paint::glass_pill(&painter, r, radius.round() as u8);
        }
        self.workspace_label(ui, label_r, theme);
        self.tab_strip(tabs_ui, &slots, theme);
        self.paint_tab_ghosts(tabs_ui, now, theme);
        self.new_tab_button(ui, rect, cy, theme);
    }
}

/// Splits a sidebar tile into its icon square and the caption line below it.
pub(in crate::app) fn sidebar_tile_parts(r: Rect) -> (Rect, Rect) {
    let side = (r.height() - 26.0).min(r.width() - 16.0).max(8.0);
    let icon = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 5.0 + side / 2.0), Vec2::splat(side));
    let text = Rect::from_min_max(Pos2::new(r.left() + 5.0, icon.bottom() + 2.0), Pos2::new(r.right() - 5.0, r.bottom() - 2.0));
    (icon, text)
}

/// The close / minimize / maximize buttons, starting at `x`. Returns where the next item goes.
fn window_controls(ui: &Ui, x: f32, cy: f32) -> f32 {
    let group = Rect::from_min_size(Pos2::new(x - 8.0, cy - 10.0), Vec2::new(60.0, 20.0));
    let show_glyphs = ui.rect_contains_pointer(group);
    let centers = (0..3).map(|k| Pos2::new(x + 6.0 + 20.0 * k as f32, cy));
    paint_lights(ui, centers, 1.0, 14.0, show_glyphs);
    x + 78.0
}

/// The traffic lights at `centers`, `scale` times their title-bar size, each clickable within
/// a `hit`-sized square.
pub(in crate::app) fn paint_lights(ui: &Ui, centers: impl Iterator<Item = Pos2>, scale: f32, hit: f32, show_glyphs: bool) {
    let painter = ui.painter();
    for ((k, light), center) in Light::ALL.into_iter().enumerate().zip(centers) {
        let resp = ui.interact(Rect::from_center_size(center, Vec2::splat(hit)), Id::new(("light", k)), Sense::click());
        painter.circle_filled(center, 6.0 * scale, light.color());
        if show_glyphs {
            light.paint_glyph(painter, center, scale);
        }
        if resp.clicked_by(PointerButton::Primary) {
            light.press(ui.ctx());
        }
    }
}
