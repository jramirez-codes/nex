//! Icons drawn from the embedded icon font: the buttons in pane headers and window chrome, the
//! Agents pane's section glyphs and the edit menu's.

use std::sync::OnceLock;

use egui::{Color32, FontFamily, Painter, Rect};

use crate::pane::Axis;
use crate::render::FONT_ICONS;
use crate::ui::icons::file_icons::paint_glyph_ink;

/// Codicons (VS Code's icon set), from the embedded Nerd Font so the window chrome looks the
/// same whatever font the grid uses, on desktop and Android alike.
/// Each is drawn by its ink: the larger side of every one is this share of the icon rect, and
/// the ink is centered on it, so the header's buttons share one height and one center line.
const GLYPH_INK: f32 = 0.64;
const COD_ADD: char = '\u{ea60}';
const COD_CLOSE: char = '\u{ea76}';
const COD_MIC: char = '\u{ec12}';
const COD_MIC_FILLED: char = '\u{ec1c}';
/// An upright pin (the sticky pane). Codicons' plain `pin` (U+EB2B) is tilted.
const COD_PINNED: char = '\u{eba0}';
const COD_SCREEN_FULL: char = '\u{eb4c}';
const COD_SCREEN_NORMAL: char = '\u{eb4d}';
/// Two panes side by side (a vertical divider).
const COD_SPLIT_HORIZONTAL: char = '\u{eb56}';
/// Two panes stacked (a horizontal divider).
const COD_SPLIT_VERTICAL: char = '\u{eb57}';
const COD_TRASH: char = '\u{ea81}';
const COD_PLAY: char = '\u{eb2c}';
const COD_PAUSE: char = '\u{ead1}';
const COD_SOURCE_CONTROL: char = '\u{ea68}';

/// The font the codicons come from. Made once: naming a family allocates, cloning one doesn't.
fn icons_family() -> FontFamily {
    static FAMILY: OnceLock<FontFamily> = OnceLock::new();
    FAMILY.get_or_init(|| FontFamily::Name(FONT_ICONS.into())).clone()
}

/// The ink size codicons are drawn at in icon rect `r`.
fn codicon_side(r: Rect) -> f32 {
    r.width().min(r.height()) * GLYPH_INK
}

fn codicon(p: &Painter, r: Rect, c: Color32, ch: char) {
    paint_glyph_ink(p, icons_family(), r.center(), codicon_side(r), ch, c);
}

/// The Agents pane's section glyphs (codicons): a branch merging for Pipelines, a bell for
/// Needs you, a bolt for Working, a check for Done, a pause for Idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionGlyph {
    Pipelines,
    NeedsYou,
    Working,
    Done,
    Idle,
}

impl SectionGlyph {
    pub fn char(self) -> char {
        match self {
            SectionGlyph::Pipelines => '\u{eafe}', // git-merge
            SectionGlyph::NeedsYou => '\u{eaa2}',  // bell
            SectionGlyph::Working => '\u{ea86}',   // symbol-event (a bolt)
            SectionGlyph::Done => '\u{eab2}',      // check
            SectionGlyph::Idle => '\u{ead1}',      // debug-pause
        }
    }
}

/// Section glyph `g` in icon rect `r`, drawn as the other codicons are.
pub fn icon_section(p: &Painter, r: Rect, c: Color32, g: SectionGlyph) {
    codicon(p, r, c, g.char());
}

/// The edit menu's glyphs: codicons, but for Cut's scissors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditGlyph {
    Cut,
    Copy,
    Paste,
    SelectAll,
    SelectLine,
    Open,
    Search,
    Read,
}

impl EditGlyph {
    pub fn char(self) -> char {
        match self {
            EditGlyph::Cut => '\u{f0190}',       // content-cut, scissors (Material Design's: the codicons have none)
            EditGlyph::Copy => '\u{ebcc}',       // copy
            EditGlyph::Paste => '\u{eac0}',      // clippy (a clipboard)
            EditGlyph::SelectAll => '\u{ebb1}',  // check-all
            EditGlyph::SelectLine => '\u{eb85}', // list-selection
            EditGlyph::Open => '\u{eb14}',       // link-external
            EditGlyph::Search => '\u{ea6d}',     // search
            EditGlyph::Read => '\u{eaa4}',       // book
        }
    }
}

/// Edit glyph `g` in icon rect `r`, drawn as the other codicons are.
pub fn icon_edit(p: &Painter, r: Rect, c: Color32, g: EditGlyph) {
    codicon(p, r, c, g.char());
}

pub fn icon_close(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_CLOSE);
}

/// A microphone: filled while it's recording.
pub fn icon_mic(p: &Painter, r: Rect, c: Color32, filled: bool) {
    codicon(p, r, c, if filled { COD_MIC_FILLED } else { COD_MIC });
}

/// An upright pin. Pinned or not, it's the same pin: the button's colour tells them apart.
pub fn icon_pin(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PINNED);
}

pub fn icon_split(p: &Painter, r: Rect, c: Color32, axis: Axis) {
    let ch = match axis {
        Axis::Horizontal => COD_SPLIT_HORIZONTAL,
        Axis::Vertical => COD_SPLIT_VERTICAL,
    };
    codicon(p, r, c, ch);
}

pub fn icon_zoom(p: &Painter, r: Rect, c: Color32, zoomed: bool) {
    codicon(p, r, c, if zoomed { COD_SCREEN_NORMAL } else { COD_SCREEN_FULL });
}

pub fn icon_plus(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_ADD);
}

/// A play triangle.
pub fn icon_play(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PLAY);
}

/// Two pause bars.
pub fn icon_pause(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PAUSE);
}

/// A trash can (delete).
pub fn icon_trash(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_TRASH);
}

/// A branch (codicon `git-branch`).
pub fn icon_branch(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_SOURCE_CONTROL);
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Vec2};

    use super::*;

    /// A context whose icon font is the embedded one, at `ppp` pixels per point.
    fn icons_ctx(ppp: f32) -> egui::Context {
        let font = include_bytes!("../../../assets/fonts/JetBrainsMonoNLNerdFontMono-Regular.ttf");
        let mut defs = egui::FontDefinitions::default();
        defs.font_data.insert("nerd".into(), std::sync::Arc::new(egui::FontData::from_static(font)));
        defs.families.insert(icons_family(), vec!["nerd".into()]);
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        ctx.set_pixels_per_point(ppp);
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    /// Every pane header icon, drawn in the same icon rect, has the same ink height and the
    /// same ink center: in the desktop's and mobile mode's rects, at 1x and 2x.
    #[test]
    fn header_icons_share_one_height_and_center() {
        use crate::ui::icons::file_icons::{ink_placement, ink_ratio};
        let header = [COD_CLOSE, COD_SCREEN_FULL, COD_SCREEN_NORMAL, COD_SPLIT_VERTICAL, COD_SPLIT_HORIZONTAL, COD_MIC, COD_MIC_FILLED, COD_PINNED];
        for ppp in [1.0, 2.0] {
            let ctx = icons_ctx(ppp);
            // The desktop's icon rect (a 28px button less 4.5 each side) and mobile mode's (36, 7).
            for (side, center) in [(19.0, Pos2::new(100.0, 40.5)), (22.0, Pos2::new(300.25, 41.0))] {
                let r = Rect::from_center_size(center, Vec2::splat(side));
                let target = codicon_side(r);
                let mut heights = Vec::new();
                for ch in header {
                    let (galley, origin) = ink_placement(&ctx, icons_family(), r.center(), target, ch);
                    let size = galley.job.sections[0].format.font_id.size;
                    let what = format!("U+{:x} in {side}px at {ppp}x", ch as u32);
                    // The outline's own height, and the bitmap drawn: it can be one (anti-aliased)
                    // pixel taller where the outline's edges fall between pixels.
                    let ink = ink_ratio(&ctx, &icons_family(), ch);
                    let height = ink.height() * size;
                    assert!((height - (target * ppp).round() / ppp).abs() <= 0.5, "{what}: ink {height} tall, for {target}");
                    heights.push(height);
                    let drawn = galley.mesh_bounds.translate(origin.to_vec2());
                    assert!(
                        drawn.height() >= height - 0.5 && drawn.height() <= height + 1.0 / ppp + 0.5,
                        "{what}: drawn {drawn:?}, ink {height} tall"
                    );
                    assert!((drawn.center() - r.center()).length() <= 0.5 * 2f32.sqrt(), "{what}: drawn {drawn:?}, centered on {:?}", r.center());
                    // On the pixel grid.
                    for v in [drawn.min.x, drawn.min.y] {
                        assert!(((v * ppp).round() - v * ppp).abs() < 1e-3, "{what}: {drawn:?} is between pixels");
                    }
                }
                let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)));
                assert!(hi - lo <= 0.5, "in {side}px at {ppp}x, ink heights {heights:?}");
            }
        }
    }

    /// Cut's glyph is a pair of scissors the embedded font really has: about as tall as
    /// wide, not the flat dash it was.
    #[test]
    fn cut_is_scissors_the_embedded_font_has() {
        use crate::ui::icons::file_icons::ink_ratio;
        let ch = EditGlyph::Cut.char();
        assert_eq!(ch, '\u{f0190}');
        let ctx = icons_ctx(1.0);
        assert!(ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::new(16.0, icons_family()), ch)));
        let ink = ink_ratio(&ctx, &icons_family(), ch);
        let aspect = ink.height() / ink.width();
        assert!((0.8..=1.25).contains(&aspect), "ink {ink:?}");
    }
}
