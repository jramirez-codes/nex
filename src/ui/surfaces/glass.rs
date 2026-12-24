//! The glass materials the UI kit draws with, by role, so every surface of one kind is the
//! same glass: [`pill`] (tabs, toasts, menus, notices), [`pill_fallback`] (the flat pill where
//! Liquid Glass can't draw), [`pane`] (a pane over the wallpaper), [`notice`] and [`sheet`]
//! (dialogs), [`well`], [`pick`] and [`button`] (what is in a dialog), and
//! [`agents_highlight`] (what's selected in the Agents, Files and Changes panes). Painting
//! stays in `paint`, `notice` and `sheet`, and the Agents pane's own `paint`.

use egui::Color32;
use egui_glass::Material;

use crate::ui::surfaces::backdrop::Backdrop;

/// The tint [`pill`] gets over a sharp wallpaper.
pub const SHARP_PILL_TINT: Color32 = Color32::from_black_alpha(200);

/// The glass of a pill (`paint::glass_pill`). Over a sharp wallpaper (no OS blur) the glass can't blur what
/// shows through it from behind the window, so it is darker, to keep the tab's or toast's
/// text readable over a busy wallpaper.
pub fn pill(backdrop: Backdrop) -> Material {
    if backdrop.wallpaper && !backdrop.blurred { Material::CONTROL.tinted(SHARP_PILL_TINT) } else { Material::CONTROL }
}

/// The clear glass of `glass_pill`'s flat fallback (a tint would become its fill).
pub fn pill_fallback() -> Material {
    Material::REGULAR
}

/// The glass of a pane over the wallpaper. `bg` is the config's `background` color,
/// `opacity` its `background-opacity` (0..1), `blurred` whether the OS blurs the wallpaper,
/// `focus` 0 (unfocused) to 1 (focused; single panes count as focused).
pub fn pane(bg: Color32, opacity: f32, blurred: bool, focus: f32) -> Material {
    let focus = focus.clamp(0.0, 1.0);
    // Sharp wallpaper behind (no OS blur) needs a stronger tint to keep text readable.
    let base = if blurred { 0.35 + 0.40 * opacity } else { 0.60 + 0.38 * opacity };
    // Unfocused panes get a little more tint (what unfocused-split-opacity did).
    let a = (base + 0.10 * (1.0 - focus)).clamp(0.0, 0.98);
    Material {
        tint: Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), (a * 255.0).round() as u8),
        rim: Material::PANEL.rim * (0.7 + 0.5 * focus),
        ..Material::PANEL
    }
}

/// The glass a notice is drawn on: a notice is drawn on the toasts' glass, from the context's backdrop.
pub fn notice(ctx: &egui::Context) -> Material {
    pill(Backdrop::get(ctx))
}

/// A dialog sheet, its frame's `fill` tinting the frosted glass.
pub fn sheet(fill: Color32) -> Material {
    Material::SHEET.tinted(fill.gamma_multiply(0.6))
}

/// The glass that marks an Agents pane card or row, an item in the Files pane, or the Changes
/// pane's selected file and picked filter, `strength`
/// strong (0 to 1.5; 1 is a highlight at rest): light glass tinted `accent`, a bright rim, what's behind it bent at its
/// edge. Strength 0 is a transparent tint; the opacity never goes past 1.
pub fn agents_highlight(accent: Color32, strength: f32) -> Material {
    let s = strength.clamp(0.0, 1.5);
    Material {
        tint: accent.gamma_multiply(0.30 * s),
        body: 0.05,
        glow: 0.12 * s.min(1.0),
        highlight: 0.22 * s.min(1.0),
        highlight_height: 0.45,
        rim_far: 0.5,
        shadow: 0.10 * s.min(1.0),
        opacity: s.min(1.0),
        ..Material::CLEAR
    }
}

/// A well in a dialog sheet, holding a list or a field: smoked glass, dark enough to stand
/// apart from the sheet and to keep its text readable over a bright window.
pub fn well() -> Material {
    Material { blur: 3.0, body: 0.0, glow: 0.05, highlight: 0.04, rim: 0.5, shadow: 0.0, ..Material::CONTROL }.tinted(Color32::from_black_alpha(61))
}

/// The highlight on what is picked in a [`well`]: [`agents_highlight`] in `color`, raised off
/// the dark glass by a stronger rim and more light along its top.
pub fn pick(color: Color32) -> Material {
    Material {
        tint: color.gamma_multiply(0.42),
        blur: 1.0,
        highlight: 0.34,
        rim: 1.0,
        rim_width: 1.1,
        rim_far: 0.6,
        shadow: 0.0,
        ..agents_highlight(color, 1.0)
    }
}

/// A button in a dialog sheet: clear glass with more light in it than a [`well`], or, with
/// `accent`, tinted for the button that acts, deep enough for white text on any accent.
pub fn button(accent: Option<Color32>) -> Material {
    let clear = Material { blur: 3.0, shadow: 0.08, ..Material::CONTROL };
    match accent {
        Some(accent) => Material { body: 0.0, highlight: 0.16, rim: 0.9, ..clear }.tinted(under_white(accent).gamma_multiply(0.8)),
        None => Material { body: 0.12, ..clear }.tinted(Color32::TRANSPARENT),
    }
}

/// `color`, darkened as far as white text on it needs (a contrast of 4.5).
fn under_white(color: Color32) -> Color32 {
    let contrast = |c: Color32| {
        let c = egui::Rgba::from(c);
        1.05 / (0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05)
    };
    let darker = (0..=20).map(|i| crate::ui::theme::darken(color, 1.0 - 0.05 * i as f32));
    darker.into_iter().find(|c| contrast(*c) >= 4.5).unwrap_or(Color32::BLACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backdrops() -> [Backdrop; 3] {
        let sharp = Backdrop { wallpaper: true, blurred: false, translucent: true };
        [Backdrop::default(), sharp, Backdrop { blurred: true, ..sharp }]
    }

    #[test]
    fn materials_match_what_each_surface_drew_before() {
        for backdrop in backdrops() {
            let old =
                if backdrop.wallpaper && !backdrop.blurred { Material::CONTROL.tinted(Color32::from_black_alpha(200)) } else { Material::CONTROL };
            assert_eq!(pill(backdrop), old);
            for bg in [Color32::from_rgb(0x1f, 0x1b, 0x1e), Color32::from_rgb(30, 20, 40)] {
                for opacity in [0.0, 0.5, 0.9, 1.0] {
                    for focus in [-0.5, 0.0, 0.4, 1.0, 2.0] {
                        let f: f32 = focus;
                        let f = f.clamp(0.0, 1.0);
                        let base = if backdrop.blurred { 0.35 + 0.40 * opacity } else { 0.60 + 0.38 * opacity };
                        let a = (base + 0.10 * (1.0 - f)).clamp(0.0, 0.98);
                        let old = Material {
                            tint: Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), (a * 255.0).round() as u8),
                            rim: Material::PANEL.rim * (0.7 + 0.5 * f),
                            ..Material::PANEL
                        };
                        assert_eq!(pane(bg, opacity, backdrop.blurred, focus), old);
                    }
                }
                assert_eq!(sheet(bg), Material::SHEET.tinted(bg.gamma_multiply(0.6)));
            }
            assert_eq!(pill_fallback(), Material::REGULAR);
        }
    }

    #[test]
    fn a_notice_is_drawn_on_pill_glass() {
        for backdrop in backdrops() {
            let ctx = egui::Context::default();
            backdrop.set(&ctx);
            assert_eq!(notice(&ctx), pill(backdrop));
            assert_eq!(crate::ui::overlays::notice::material(&ctx), pill(backdrop));
        }
    }

    #[test]
    fn the_agents_highlight_grows_with_strength_and_caps_its_opacity() {
        let accent = Color32::from_rgb(80, 120, 255);
        assert_eq!(agents_highlight(accent, 0.0).tint.a(), 0);
        assert!(agents_highlight(accent, 0.4).tint.a() < agents_highlight(accent, 1.0).tint.a());
        assert!(agents_highlight(accent, 1.0).tint.a() < agents_highlight(accent, 1.15).tint.a());
        assert_eq!(agents_highlight(accent, 1.15).opacity, 1.0);
        assert_eq!(agents_highlight(accent, 9.0), agents_highlight(accent, 1.5), "strength is capped");
    }

    #[test]
    fn pills_darken_over_a_sharp_wallpaper() {
        let sharp = Backdrop { wallpaper: true, blurred: false, translucent: true };
        let blurred = Backdrop { blurred: true, ..sharp };
        assert!(pill(sharp).tint.a() > pill(blurred).tint.a());
        assert_eq!(pill(blurred), Material::CONTROL);
        assert_eq!(pill(Backdrop::default()), Material::CONTROL);
    }

    #[test]
    fn pane_glass_is_tinted_for_readability_and_focus() {
        let bg = Color32::from_rgb(30, 20, 40);
        let mat = |opacity, blurred, focus| pane(bg, opacity, blurred, focus);
        let alpha = |m: Material| m.tint.a();
        assert!(alpha(mat(0.8, false, 1.0)) > alpha(mat(0.8, true, 1.0)));
        assert!(alpha(mat(0.8, true, 0.0)) > alpha(mat(0.8, true, 1.0)));
        assert!(alpha(mat(0.9, true, 1.0)) > alpha(mat(0.5, true, 1.0)));
        let tint = mat(1.0, true, 1.0).tint;
        let want = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), tint.a());
        assert_eq!(tint, want);
        assert!(mat(0.8, true, 1.0).rim > mat(0.8, true, 0.0).rim);
    }

    #[test]
    fn a_well_is_smoked_glass_without_a_shadow() {
        assert_eq!(well().tint, Color32::from_black_alpha(61));
        assert_eq!(well().shadow, 0.0);
    }

    #[test]
    fn the_pick_stands_out_more_than_the_agents_highlight() {
        let accent = crate::ui::theme::ACCENT;
        let (picked, resting) = (pick(accent), agents_highlight(accent, 1.0));
        assert!(picked.rim > resting.rim);
        assert!(picked.highlight > resting.highlight);
        assert!(picked.tint.a() > resting.tint.a());
    }

    #[test]
    fn white_text_reads_on_any_color_put_under_it() {
        let contrast = |c: Color32| {
            let c = egui::Rgba::from(c);
            1.05 / (0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05)
        };
        for color in [crate::ui::theme::ACCENT, Color32::WHITE, Color32::YELLOW] {
            assert!(contrast(under_white(color)) >= 4.5, "{color:?}");
        }
        let dark = Color32::from_rgb(20, 40, 90);
        assert_eq!(under_white(dark), dark);
    }

    #[test]
    fn only_the_button_that_acts_is_tinted() {
        assert!(button(Some(crate::ui::theme::ACCENT)).tint.a() > 0);
        assert_eq!(button(None).tint, Color32::TRANSPARENT);
    }
}
