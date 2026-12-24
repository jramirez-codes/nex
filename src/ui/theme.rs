//! Colors: the window theme derived from the config, plus the fixed UI accents shared by
//! every part of the chrome.

use egui::Color32;

use crate::config::Config;
use crate::ui::surfaces::backdrop::Backdrop;

/// `Color32::from_white_alpha`, usable in constants.
pub const fn white_alpha(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// Highlights, selections and primary buttons.
/// The default highlight color; the config's `accent` replaces it ([`Theme::accent`]).
pub const ACCENT: Color32 = Color32::from_rgb(0x6c, 0xa8, 0xff);
/// Error text (failed operations, searches with no match).
pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x77, 0x7a);
/// Background of a hovered button or label.
pub const HOVER: Color32 = white_alpha(16);
/// Background of a hovered round close button (stronger, it's a smaller target).
pub const HOVER_STRONG: Color32 = white_alpha(28);
/// Thin separator lines.
pub const HAIRLINE: Color32 = white_alpha(14);
/// A segmented control's recessed track, and its selected segment's pill.
pub const SEGMENT_TRACK: Color32 = Color32::from_black_alpha(55);
pub const SEGMENT_ON: Color32 = white_alpha(34);

/// The window's fill over the wallpaper: invisible, but not alpha 0. macOS passes clicks on
/// fully transparent pixels of a see-through window to the window behind it, so the title
/// bar, the margins and the gaps between panes would stop being nex's.
pub const WALLPAPER_FILL: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 1);

/// Colors derived from the user's config.
#[derive(Clone)]
pub struct Theme {
    pub window: Color32,
    pub card: Color32,
    pub text: Color32,
    pub text_bright: Color32,
    pub text_dim: Color32,
    /// The terminal palette's green, red, yellow and blue, softened a little for the chrome
    /// (the Changes pane's additions, removals, modifications and renames).
    pub green: Color32,
    pub red: Color32,
    pub yellow: Color32,
    pub blue: Color32,
    /// The palette's magenta and cyan, softened the same way (the diff's syntax colors).
    pub magenta: Color32,
    pub cyan: Color32,
    /// The highlight color (`accent` in the config; [`ACCENT`] by default).
    pub accent: Color32,
    /// A text selection's background, as the terminal draws one (`selection-background`).
    pub selection: Color32,
    /// Selected text's colour (`selection-foreground`); unset keeps the text's own.
    pub selection_text: Option<Color32>,
}

impl Theme {
    pub fn from_config(cfg: &Config) -> Self {
        let bg = cfg.background;
        let alpha = cfg.background_opacity;
        Theme {
            window: darken(bg, 0.78).gamma_multiply(alpha.max(0.6)),
            card: lighten(bg, 0.03).gamma_multiply(alpha),
            text: cfg.foreground,
            text_bright: Color32::from_rgb(0xf5, 0xf2, 0xf6),
            text_dim: cfg.foreground.gamma_multiply(0.6),
            green: soften(cfg.palette[2]),
            red: soften(cfg.palette[1]),
            yellow: soften(cfg.palette[3]),
            blue: soften(cfg.palette[4]),
            magenta: soften(cfg.palette[5]),
            cyan: soften(cfg.palette[6]),
            accent: cfg.accent,
            selection: cfg.selection_background,
            selection_text: cfg.selection_foreground,
        }
    }

    /// What full-window backgrounds are filled with: next to nothing where the wallpaper shows
    /// ([`WALLPAPER_FILL`]).
    pub fn window_fill(&self, backdrop: Backdrop) -> Color32 {
        if backdrop.wallpaper { WALLPAPER_FILL } else { self.window }
    }
}

pub fn lighten(c: Color32, f: f32) -> Color32 {
    let l = |v: u8| (v as f32 + (255.0 - v as f32) * f) as u8;
    Color32::from_rgba_unmultiplied(l(c.r()), l(c.g()), l(c.b()), c.a())
}

pub fn darken(c: Color32, f: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8, c.a())
}

/// The contrast text needs to be read with ease.
pub const READABLE: f32 = 4.5;

/// The contrast between two opaque colors, from 1 to 21, as WCAG measures it.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let c = egui::Rgba::from(c);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// A palette color nudged toward white, so it reads as a calm UI tint rather than a
/// saturated terminal color.
fn soften(c: Color32) -> Color32 {
    lighten(c, 0.12)
}
