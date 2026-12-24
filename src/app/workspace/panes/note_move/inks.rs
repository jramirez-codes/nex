//! The dialog's text colors, each chosen by what is under it: the theme may be light or dark,
//! and the accent any color.

use egui::Color32;

use crate::ui::surfaces::glass;
use crate::ui::theme::{READABLE, Theme, contrast, darken, lighten};

/// How much of a color dim text keeps, the dimmest that can be read being taken.
const DIM: [f32; 3] = [0.78, 0.88, 1.0];

/// A text color and its dim one, for one surface.
#[derive(Clone, Copy)]
pub(super) struct Ink {
    pub(super) full: Color32,
    pub(super) dim: Color32,
}

impl Ink {
    /// The first of `wanted` that can be read on `under`.
    fn on(under: Color32, wanted: &[Color32]) -> Self {
        let full = readable(under, wanted);
        Ink { full, dim: readable(under, &DIM.map(|keep| full.gamma_multiply(keep))) }
    }
}

/// The dialog's text colors.
#[derive(Clone, Copy)]
pub(super) struct Inks {
    /// About the color the sheet comes to.
    pub(super) sheet: Color32,
    /// The title.
    pub(super) title: Color32,
    /// Cancel.
    pub(super) button: Color32,
    /// What is in a well.
    pub(super) well: Ink,
    /// What is on the highlight.
    pub(super) pick: Ink,
    /// The name typed that can't be used, on the red highlight.
    pub(super) refused: Ink,
    /// Why it can't, on the sheet.
    pub(super) error: Color32,
}

impl Inks {
    pub(super) fn new(theme: &Theme) -> Self {
        // `window` is the config's background darkened to 0.78: unlike `card`, it is never clear.
        let [r, g, b, _] = theme.window.to_srgba_unmultiplied().map(|v| (f32::from(v) / 0.78).min(255.0) as u8);
        let sheet = lighten(Color32::from_rgb(r, g, b), 0.08);
        let well = sheet.blend(glass::well().tint);
        // The light in the glass counts too.
        let lit = |tint: Color32| lighten(well.blend(glass::pick(tint).tint), 0.08);
        let bright = [theme.text_bright, theme.text];
        let red = theme.red;
        Inks {
            sheet,
            title: readable(sheet, &bright),
            button: readable(lighten(sheet, glass::button().body), &bright),
            well: Ink::on(well, &[theme.text, theme.text_bright]),
            pick: Ink::on(lit(theme.accent), &bright),
            refused: Ink::on(lit(red), &bright),
            error: readable(sheet, &[lighten(red, 0.45), red, darken(red, 0.6), darken(red, 0.4)]),
        }
    }
}

/// The first of `wanted` that can be read on `under`; if none can, the one of them, black and
/// white that stands out most.
fn readable(under: Color32, wanted: &[Color32]) -> Color32 {
    let seen = |c: &Color32| contrast(under.blend(*c), under);
    let most = |a: Color32, b: Color32| if seen(&b) > seen(&a) { b } else { a };
    let first = wanted.iter().copied().find(|c| seen(c) >= READABLE);
    first.unwrap_or_else(|| wanted.iter().copied().chain([Color32::BLACK]).fold(Color32::WHITE, most))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn every_text_reads_on_light_and_dark_themes_with_any_accent() {
        let (dark, light) = (Config::default(), Config::default());
        let light = Config { background: Color32::from_rgb(0xfa, 0xf8, 0xf2), foreground: Color32::from_rgb(0x2a, 0x28, 0x2e), ..light };
        for cfg in [dark, light] {
            for accent in [cfg.accent, Color32::WHITE, Color32::from_rgb(255, 240, 150), Color32::from_rgb(20, 30, 90)] {
                let theme = Theme { accent, ..Theme::from_config(&cfg) };
                let inks = Inks::new(&theme);
                let well = inks.sheet.blend(glass::well().tint);
                let lit = |c: Color32| lighten(well.blend(glass::pick(c).tint), 0.08);
                let on = [
                    (inks.title, inks.sheet),
                    (inks.error, inks.sheet),
                    (inks.well.full, well),
                    (inks.well.dim, well),
                    (inks.pick.full, lit(accent)),
                    (inks.pick.dim, lit(accent)),
                    (inks.refused.full, lit(theme.red)),
                ];
                for (i, (ink, under)) in on.into_iter().enumerate() {
                    assert!(contrast(under.blend(ink), under) >= READABLE, "{i}: {ink:?} on {under:?}, accent {accent:?}");
                }
            }
        }
    }

    #[test]
    fn a_dark_theme_keeps_its_bright_text() {
        let theme = Theme::from_config(&Config::default());
        let inks = Inks::new(&theme);
        assert_eq!([inks.title, inks.pick.full, inks.button], [theme.text_bright; 3]);
        assert_eq!(inks.well.full, theme.text);
    }
}
