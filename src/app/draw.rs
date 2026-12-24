//! Drawing the window: its backdrop, the connect screen, the bars and panes, toasts and the
//! window title.

use egui::{Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::file_explorer;
use crate::ui::overlays::toast;
use crate::ui::surfaces::backdrop::Backdrop;
use crate::ui::theme::Theme;
use crate::ui::widgets::is_maximized;

use crate::app::workspace::draw::header::HeaderMetrics;
use crate::app::{App, PANE_GAP, TITLEBAR_HEIGHT, WINDOW_BORDER, WINDOW_RADIUS};
use crate::app::{animation, chrome};

/// Whether the window's clear color changes from `old` to `new` (see `clear_color`).
pub(in crate::app) fn clear_color_changed(old: Backdrop, new: Backdrop) -> bool {
    old.translucent != new.translucent
}

impl App {
    /// Asks the OS to blur behind the window when the wallpaper starts or stops showing
    /// (first frame, `background-style` reloaded), and keeps this frame's [`Backdrop`] for
    /// whatever paints a background. Whether the OS blurs can change while nex runs (Android's
    /// battery saver), so it is read every frame, and a change repaints.
    pub(in crate::app) fn update_backdrop(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let want = Backdrop::new(&self.cfg, &crate::platform::WINDOW, false).wallpaper;
        if self.backdrop_asked != Some(want) {
            crate::platform::set_backdrop(ctx, frame, want);
            self.backdrop_asked = Some(want);
        }
        let backdrop = Backdrop::new(&self.cfg, &crate::platform::WINDOW, crate::platform::backdrop_blurred(ctx));
        let old = Backdrop::get(ctx);
        if old != backdrop {
            ctx.request_repaint();
        }
        if clear_color_changed(old, backdrop) {
            // The clear color is behind every glass and egui's shapes don't show it, so
            // glass's cached backdrop would be stale.
            egui_glass::invalidate(ctx);
        }
        backdrop.set(ctx);
    }

    /// Draw the connect screen; once connected, open a tab for each shell this device left on
    /// the host, or one new shell.
    pub(in crate::app) fn connect_screen(&mut self, ctx: &egui::Context) {
        if let Some(shells) = self.connect.poll() {
            let tabs = shells.len().max(1);
            self.launch.adopt = shells;
            // Oldest first, as they were opened.
            self.launch.adopt.reverse();
            for _ in 0..tabs {
                self.new_tab(ctx, None, None);
            }
            if crate::ui::motion::glide::animations(ctx)
                && let Some(drawn) = self.connect.last_card()
            {
                let start = ctx.input(|i| i.time);
                let drawn = drawn.clone();
                self.anim.handoff = Some(animation::handoff::Handoff { start, drawn, sidebar: self.cfg.sidebar(), painted: 0 });
            }
            if !self.tabs.is_empty() {
                self.show_tab(0);
                ctx.request_repaint();
                return;
            }
        }
        let theme = Theme::from_config(&self.cfg);
        self.connect.show(ctx, &theme, &self.cfg);
        // The workspace isn't drawn yet, so its toasts (the config's warnings at launch) show here.
        self.paint_toast(ctx, ctx.content_rect(), &theme);
        crate::platform::mirror_copies(ctx);
        crate::platform::sync_soft_keyboard(ctx);
    }

    /// Keep the on-screen keyboard up while a terminal (or an Agents pane, once the keyboard
    /// button brought it up there) has focus: egui shows it for as long as a frame says where
    /// text goes (here, the pane's last line).
    pub(in crate::app) fn ask_for_keyboard(&self, ctx: &egui::Context) {
        let Some(target) = self.keyboard_target(ctx) else { return };
        // Put away with the keyboard button: it stays down until the button brings it back.
        if self.chrome.keyboard_button.down(target) {
            return;
        }
        let Some(id) = self.focused_pane() else { return };
        // A note pane isn't a terminal (the mouse reads `term_rects` as terminals): its card is
        // where its text goes.
        let note = self.pane_kind(id) == Some(crate::pane::PaneKind::Note);
        let rects = match target {
            chrome::keyboard_button::Target::Terminal if note => &self.frame.card_rects,
            chrome::keyboard_button::Target::Terminal => &self.frame.term_rects,
            chrome::keyboard_button::Target::Agents => &self.frame.card_rects,
            chrome::keyboard_button::Target::Reading => return,
        };
        let Some(&(_, rect)) = rects.iter().find(|(p, _)| *p == id) else { return };
        let cursor_rect = Rect::from_min_size(rect.left_bottom() - Vec2::new(0.0, 2.0), Vec2::new(1.0, 2.0));
        ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect, cursor_rect }));
    }

    /// The area below the title bar (or right of the sidebar) where panes go.
    pub(in crate::app) fn update_content_area(&mut self, ctx: &egui::Context) {
        let full = ctx.content_rect();
        let min = if self.cfg.sidebar() {
            Pos2::new(full.left() + chrome::sidebar::SIDEBAR_WIDTH, full.top() + PANE_GAP)
        } else {
            Pos2::new(full.left() + PANE_GAP, full.top() + TITLEBAR_HEIGHT)
        };
        self.frame.content_area = Rect::from_min_max(min, Pos2::new(full.right() - PANE_GAP, full.bottom() - PANE_GAP));
    }

    /// Height of a pane's header (taller with the sidebar tab bar).
    pub(in crate::app) fn header_height(&self) -> f32 {
        HeaderMetrics::for_config(&self.cfg).height
    }

    /// Window background, title bar, panes, and anything dragged over them.
    pub(in crate::app) fn draw_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let theme = Theme::from_config(&self.cfg);
        let full = ui.max_rect();
        // A phone's window is the screen: no rounded edge or border, which would draw a line
        // where nex's area meets the status and navigation bars.
        let edgeless = is_maximized(&ctx) || self.cfg.window_decorations || crate::platform::WINDOW.fills_screen();
        let radius = if edgeless { 0 } else { WINDOW_RADIUS };
        // Over the wallpaper, a fill that is invisible but keeps the window's clicks (see
        // `WALLPAPER_FILL`).
        ui.painter().rect_filled(full, radius, theme.window_fill(Backdrop::get(&ctx)));
        if radius > 0 {
            ui.painter().rect_stroke(full, radius, Stroke::new(1.0_f32, WINDOW_BORDER), StrokeKind::Inside);
        }

        if self.cfg.sidebar() {
            let sidebar = Rect::from_min_size(full.min, Vec2::new(chrome::sidebar::SIDEBAR_WIDTH, full.height()));
            self.sidebar(ui, sidebar, &theme);
        } else {
            let titlebar = Rect::from_min_size(full.min, Vec2::new(full.width(), TITLEBAR_HEIGHT));
            self.titlebar(ui, titlebar, &theme);
        }
        let area = self.frame.content_area;
        self.panes_area(ui, area, &theme);
        self.file_drops(&ctx, &theme);
        file_explorer::paint_drag_ghost(&ctx, &theme);
        self.window_resize_edges(&ctx, full);
        self.sharing_dialog(&ctx, &theme);
        self.agent_dialog(&ctx, &theme);
        self.note_move_dialog(&ctx, &theme);
        self.paint_toast(&ctx, area, &theme);
    }

    /// The toast, if one is up, near the bottom of `area`; dropped once it has expired.
    fn paint_toast(&mut self, ctx: &egui::Context, area: Rect, theme: &Theme) {
        if self.chrome.toast.as_ref().is_some_and(|t| !t.paint(ctx, area, theme)) {
            self.chrome.toast = None;
        }
    }

    /// Confirm a terminal copy or paste with a toast (unless turned off in the config).
    pub(in crate::app) fn clipboard_toast(&mut self, ctx: &egui::Context, verb: &str, text: &str) {
        if self.cfg.clipboard_toasts && !text.is_empty() {
            self.toast(ctx, toast::describe(verb, text));
        }
    }

    /// The window title follows the focused pane.
    /// `buttons_height` is where the OS's own window buttons sit, when it draws them over
    /// nex's title bar (see `platform::set_window_title`).
    pub(in crate::app) fn sync_window_title(&mut self, ctx: &egui::Context, frame: &eframe::Frame, buttons_height: Option<f32>) {
        let Some(title) = self.focused_pane().map(|id| self.pane_label(id).0).filter(|t| !t.is_empty()) else { return };
        if title != self.chrome.window_title {
            crate::platform::set_window_title(ctx, frame, &format!("{title} — nex"), buttons_height);
            self.chrome.window_title = title.into_owned();
        }
    }
}

/// Height of a pane's header (taller with the sidebar tab bar), shared with the connect
/// screen's card.
pub(in crate::app) fn header_height(sidebar: bool) -> f32 {
    HeaderMetrics::new(sidebar).height
}
