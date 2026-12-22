//! Live config reload: on Ctrl+Shift+, or when the config file changes on disk. Also what the
//! config sets on the egui context ([`apply_to_ctx`]), which `App::new` shares, and the toast
//! for lines the config file couldn't read.

use egui::ViewportCommand;

use crate::config::{self, Config};
use crate::render::fonts;
use crate::ui::motion::glide;

use crate::app::App;
use crate::app::poll::TRIM_HEAP_DELAY;

/// Set what `cfg` decides on the egui context: the fonts (only when `old`, the config before a
/// reload, had another family; always at launch, `old` being `None`), animations and Liquid
/// Glass. Returns whether the fonts were installed.
pub(super) fn apply_to_ctx(ctx: &egui::Context, cfg: &Config, old: Option<&Config>) -> bool {
    let fonts = old.is_none_or(|old| old.font_family != cfg.font_family);
    if fonts {
        fonts::install(ctx, cfg);
    }
    glide::set_animations(ctx, cfg.animations);
    egui_glass::set_enabled(ctx, cfg.glass);
    fonts
}

impl App {
    /// Re-read the config and apply it to the running window and terminals. Most settings are
    /// read every frame and need nothing here; `command` only affects shells started later.
    pub(super) fn reload_config(&mut self, ctx: &egui::Context) {
        let old = std::mem::replace(&mut self.cfg, Config::load());
        self.timers.config_mtime = config::modified();
        let cfg = &self.cfg;

        if apply_to_ctx(ctx, cfg, Some(&old)) {
            self.timers.trim_heap_at = Some(std::time::Instant::now() + TRIM_HEAP_DELAY);
        }
        // Per-pane zoom is kept unless the default size itself changed.
        if cfg.font_size != old.font_size {
            self.pane_fonts.clear();
        }
        if cfg.window_decorations != old.window_decorations {
            ctx.send_viewport_cmd(ViewportCommand::Decorations(cfg.window_decorations));
        }
        for (_, t) in self.panes.terminals_mut() {
            t.apply_config(cfg);
        }
        self.update_metrics(ctx);
        self.show_config_warnings(ctx);
        ctx.request_repaint();
    }

    /// A toast listing the lines the config file couldn't read, if any (see
    /// [`Config::warnings`]), long enough to read.
    pub(super) fn show_config_warnings(&mut self, ctx: &egui::Context) {
        if !self.cfg.warnings.is_empty() {
            let warnings = self.cfg.warnings.join("\n");
            self.toast_long(ctx, warnings);
        }
    }
}
