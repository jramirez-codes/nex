//! What the window paints behind its panes: nothing opaque over the wallpaper, the window
//! fill and flat cards on a solid background.

use egui::{Color32, Rect, Shape};

use crate::app::tests::{DESKTOP, TestApp};
use crate::config::{BackgroundStyle, Config};
use crate::ui::backdrop::Backdrop;
use crate::ui::paint::pane_material;
use crate::ui::theme::Theme;

/// Every rect in `shape`, with its fill.
fn rects(shape: &Shape, out: &mut Vec<(Rect, Color32)>) {
    match shape {
        Shape::Rect(r) => out.push((r.rect, r.fill)),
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
    assert!(!rects.iter().any(|&(r, fill)| r.contains_rect(window) && fill != Color32::TRANSPARENT), "{rects:?}");
    let cfg = Config::default();
    let glass = pane_material(cfg.background, cfg.background_opacity, backdrop.blurred, 1.0).tint;
    assert!(rects.iter().any(|&(_, fill)| fill == glass), "no pane glass");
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
