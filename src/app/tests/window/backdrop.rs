//! What the window paints behind its panes: nothing opaque over the wallpaper, the window
//! fill and flat cards on a solid background.

use egui::{Color32, Rect, Shape};

use crate::app::tests::{DESKTOP, TestApp};
use crate::config::{BackgroundStyle, Config};
use crate::ui::surfaces::backdrop::Backdrop;
use crate::ui::surfaces::paint::pane_material;
use crate::ui::theme::{Theme, WALLPAPER_FILL};

/// Every rect in `shape`, with its fill; meshes (pane glass) as their bounds and their most
/// opaque vertex's color (the body, not the anti-aliased edge).
fn rects(shape: &Shape, out: &mut Vec<(Rect, Color32)>) {
    match shape {
        Shape::Rect(r) => out.push((r.rect, r.fill)),
        Shape::Mesh(m) => {
            if let Some(v) = m.vertices.iter().max_by_key(|v| v.color.a()) {
                out.push((m.calc_bounds(), v.color));
            }
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| rects(s, out)),
        _ => {}
    }
}

/// Run a few frames with `background-style` `style`; the backdrop and the rects painted.
fn painted(style: BackgroundStyle) -> (Backdrop, Theme, Vec<(Rect, Color32)>) {
    let cfg = Config { background_style: style, ..Config::default() };
    let theme = Theme::from_config(&cfg);
    let mut s = TestApp::new(cfg, DESKTOP);
    s.frames(2);
    let mut out = Vec::new();
    for clipped in s.frame(Vec::new()).shapes {
        rects(&clipped.shape, &mut out);
    }
    (Backdrop::get(&s.ctx), theme, out)
}

#[test]
fn the_wallpaper_shows_between_frosted_panes() {
    if !crate::platform::WINDOW.wallpaper {
        return;
    }
    let (backdrop, theme, rects) = painted(BackgroundStyle::Wallpaper);
    assert!(backdrop.wallpaper);
    let window = Rect::from_min_size(egui::Pos2::ZERO, DESKTOP);
    // Only the invisible fill that keeps clicks on the window on macOS covers it all.
    assert!(rects.iter().any(|&(r, fill)| r.contains_rect(window) && fill == WALLPAPER_FILL), "no click-catching fill: {rects:?}");
    assert!(!rects.iter().any(|&(r, fill)| r.contains_rect(window) && fill.a() > WALLPAPER_FILL.a()), "{rects:?}");
    // The pane: a glass mesh about as big as the window's content area, in the tint's hue.
    let cfg = Config::default();
    let tint = pane_material(cfg.background, cfg.background_opacity, backdrop.blurred, 1.0).tint;
    // (Not its shadow, which is black.)
    let pane = rects.iter().find(|&&(r, c)| c.r() > 0 && r.width() > window.width() * 0.8 && r.height() > window.height() * 0.6);
    let &(_, color) = pane.expect("no pane glass");
    assert!(color.a() >= tint.a(), "{color:?} over {tint:?}");
    assert!(!rects.iter().any(|&(_, fill)| fill == theme.card));
}

#[test]
fn a_solid_background_is_filled_as_before() {
    let (backdrop, theme, rects) = painted(BackgroundStyle::Solid);
    assert!(!backdrop.wallpaper);
    let window = Rect::from_min_size(egui::Pos2::ZERO, DESKTOP);
    assert!(rects.contains(&(window, theme.window)), "{rects:?}");
    assert!(rects.iter().any(|&(_, fill)| fill == theme.card));
}
