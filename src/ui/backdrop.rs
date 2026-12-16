//! What is behind nex's panes this frame: the OS wallpaper through a see-through window
//! (`background-style = wallpaper`, where the platform can show it), blurred by the OS or
//! not, or a solid background. The app works it out once a frame ([`Backdrop::set`]) and
//! whatever paints a background reads it ([`Backdrop::get`]).

use egui::{Context, Id};

use crate::config::{BackgroundStyle, Config};
use crate::platform::WindowDefaults;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backdrop {
    /// The wallpaper shows through the window: panes are frosted glass, and the window fill,
    /// the gaps between panes, the title bar and the sidebar are clear.
    pub wallpaper: bool,
    /// The OS blurs the wallpaper behind the window. Without it the wallpaper shows sharp,
    /// and panes take a stronger tint to stay readable.
    pub blurred: bool,
    /// The window's own pixels may be translucent: the wallpaper, or `background-opacity`
    /// on a window with an alpha channel. Otherwise what nex paints is flattened onto black.
    pub translucent: bool,
    /// Panes are full Liquid Glass over the wallpaper (`pane-glass`): refraction, blur and
    /// edge light from the glass shader, rather than the frosted tint. Only with `wallpaper`.
    pub liquid: bool,
}

impl Backdrop {
    /// The backdrop for `cfg` on a window like `window`, the OS blurring behind it or not.
    pub fn new(cfg: &Config, window: &WindowDefaults, os_blurs: bool) -> Self {
        let wallpaper = window.wallpaper && cfg.background_style == BackgroundStyle::Wallpaper;
        Backdrop { wallpaper, blurred: wallpaper && os_blurs, translucent: wallpaper || window.transparent, liquid: wallpaper && cfg.pane_glass }
    }

    fn id() -> Id {
        Id::new("nex::backdrop")
    }

    /// Keeps this frame's backdrop in `ctx`.
    pub fn set(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }

    /// This frame's backdrop; a solid one before the app has set any (tests).
    pub fn get(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: WindowDefaults = WindowDefaults {
        decorations: false,
        controls: true,
        titlebar_inset: 0.0,
        min_size: [0.0, 0.0],
        transparent: true,
        wallpaper: true,
        scroll_tabs: false,
    };
    const PHONE: WindowDefaults = WindowDefaults { transparent: false, ..DESKTOP };
    const NO_WALLPAPER: WindowDefaults = WindowDefaults { transparent: false, wallpaper: false, ..DESKTOP };

    fn style(s: &str) -> Config {
        let background_style = if s == "solid" { BackgroundStyle::Solid } else { BackgroundStyle::Wallpaper };
        Config { background_style, ..Config::default() }
    }

    #[test]
    fn the_wallpaper_shows_where_the_platform_can_show_it() {
        let b = Backdrop::new(&style("wallpaper"), &DESKTOP, true);
        assert_eq!(b, Backdrop { wallpaper: true, blurred: true, translucent: true, liquid: true });
        assert!(!Backdrop::new(&style("wallpaper"), &DESKTOP, false).blurred);
        assert_eq!(Backdrop::new(&style("wallpaper"), &NO_WALLPAPER, true), Backdrop::default());
    }

    #[test]
    fn solid_keeps_the_old_window() {
        // A desktop window keeps its alpha for `background-opacity`; a phone's is flattened.
        assert_eq!(Backdrop::new(&style("solid"), &DESKTOP, true), Backdrop { wallpaper: false, blurred: false, translucent: true, liquid: false });
        assert_eq!(Backdrop::new(&style("solid"), &PHONE, true), Backdrop::default());
    }

    #[test]
    fn pane_glass_only_over_the_wallpaper() {
        let cfg = |s: &str| Config { pane_glass: true, ..style(s) };
        assert!(Backdrop::new(&cfg("wallpaper"), &DESKTOP, true).liquid);
        assert!(Backdrop::new(&cfg("wallpaper"), &PHONE, false).liquid);
        assert!(!Backdrop::new(&cfg("solid"), &DESKTOP, true).liquid);
        assert!(!Backdrop::new(&cfg("wallpaper"), &NO_WALLPAPER, true).liquid);
        let off = Config { pane_glass: false, ..style("wallpaper") };
        assert!(!Backdrop::new(&off, &DESKTOP, true).liquid);
    }

    #[test]
    fn a_context_without_one_is_solid() {
        let ctx = Context::default();
        assert_eq!(Backdrop::get(&ctx), Backdrop::default());
        let b = Backdrop { wallpaper: true, blurred: false, translucent: true, liquid: true };
        b.set(&ctx);
        assert_eq!(Backdrop::get(&ctx), b);
    }
}
