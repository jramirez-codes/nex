//! What is drawn: the palette, the panes and controls, and the scenes made of them.

use egui::{Align2, Color32, FontId, Painter, Rect, Shadow, Stroke, StrokeKind, Vec2, pos2, vec2};
use egui_glass::Material;

use crate::image::Image;
use crate::wallpaper::{colorful, dark_busy};

const BG: Color32 = Color32::from_rgb(0x1f, 0x1b, 0x1e);
const OPACITY: f32 = 0.9;
const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe1, 0xe4);
const DIM: Color32 = Color32::from_rgb(0xa9, 0xa1, 0xa7);
const GREEN: Color32 = Color32::from_rgb(0x8c, 0xd8, 0x7a);
const YELLOW: Color32 = Color32::from_rgb(0xf0, 0xc6, 0x5e);
const BLUE: Color32 = Color32::from_rgb(0x6c, 0xa8, 0xff);

/// The glass of a pane over the wallpaper. `bg` is the config's `background` color,
/// `opacity` its `background-opacity` (0..1), `blurred` whether the OS blurs the wallpaper,
/// `focus` 0 (unfocused) to 1 (focused; single panes count as focused).
fn pane_material(bg: Color32, opacity: f32, blurred: bool, focus: f32) -> Material {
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

/// What draws the panes and chrome of scene 1.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Glass panes; `blurred` is whether the wallpaper behind them is.
    Glass { blurred: bool },
    /// nex before panes were glass.
    Before,
}

/// The lines of a terminal, as runs of colored text.
fn terminal_lines() -> Vec<Vec<(&'static str, Color32)>> {
    let prompt = |command: &'static str| vec![("user@host", GREEN), (" ~/src/nex", BLUE), (" $ ", DIM), (command, TEXT)];
    let file = |meta: &'static str, name: &'static str, color| vec![(meta, DIM), (name, color)];
    let commit = |hash: &'static str, subject: &'static str| vec![(hash, YELLOW), (subject, TEXT)];
    vec![
        prompt("ls -la"),
        vec![("total 184", TEXT)],
        file("drwxr-xr-x  9 user  4096 ", ".", BLUE),
        file("drwxr-xr-x  4 user  4096 ", "egui-glass", BLUE),
        file("drwxr-xr-x  3 user  4096 ", "nex-host", BLUE),
        file("drwxr-xr-x  8 user  4096 ", "src", BLUE),
        file("-rw-r--r--  1 user  5120 ", "Cargo.toml", TEXT),
        file("-rw-r--r--  1 user 98304 ", "Cargo.lock", TEXT),
        file("-rw-r--r--  1 user  7012 ", "README.md", TEXT),
        file("-rwxr-xr-x  1 user  2210 ", "install.sh", GREEN),
        prompt("cargo build"),
        vec![("   Compiling", GREEN), (" egui-glass v0.1.0", TEXT)],
        vec![("   Compiling", GREEN), (" nex v0.17.0", TEXT)],
        vec![("warning", YELLOW), (": unused variable: `frame`", TEXT)],
        vec![("  --> ", BLUE), ("src/app/mod.rs:214:9", TEXT)],
        vec![("    Finished", GREEN), (" `dev` profile in 12.41s", TEXT)],
        prompt("git log --oneline"),
        commit("49dc949 ", "Liquid Glass round 2, shared code"),
        commit("fb89a44 ", "egui-glass: share a capture less"),
        commit("3f2c9cc ", "egui-glass: no unused code"),
        commit("b3c30fc ", "Merge part 5"),
        commit("0de4b50 ", "Merge part 4"),
        prompt("█"),
    ]
}

/// A process name and lines of terminal text inside `rect`, clipped to it.
fn terminal(painter: &Painter, rect: Rect, process: &str) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.text(pos2(rect.left() + 14.0, rect.top() + 14.0), Align2::LEFT_CENTER, process, FontId::proportional(13.0), DIM);
    let line = Stroke::new(1.0, Color32::from_white_alpha(18));
    painter.line_segment([pos2(rect.left(), rect.top() + 28.0), pos2(rect.right(), rect.top() + 28.0)], line);
    let mut y = rect.top() + 34.0;
    // Repeated, so tall panes are full.
    for runs in terminal_lines().iter().cycle() {
        if y > rect.bottom() - 8.0 {
            break;
        }
        let mut x = rect.left() + 12.0;
        for &(text, color) in runs {
            x = painter.text(pos2(x, y), Align2::LEFT_TOP, text, FontId::monospace(13.0), color).right();
        }
        y += 17.0;
    }
}

fn pane(painter: &Painter, rect: Rect, look: Look, focused: bool, process: &str) {
    match look {
        Look::Glass { blurred } => {
            let focus = if focused { 1.0 } else { 0.0 };
            egui_glass::panel(painter, rect, 14.0, &pane_material(BG, OPACITY, blurred, focus));
        }
        Look::Before => {
            let shadow = Shadow { offset: [0, 3], blur: 16, color: Color32::from_black_alpha(70), ..Shadow::NONE };
            painter.add(shadow.as_shape(rect, 14.0));
            painter.rect_filled(rect, 14.0, Color32::from_rgba_unmultiplied(0x25, 0x21, 0x24, 230));
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(if focused { 30 } else { 20 }));
            painter.rect_stroke(rect, 14.0, stroke, StrokeKind::Inside);
        }
    }
    terminal(painter, rect, process);
}

/// The tab pill, sidebar pill and toast.
fn control(painter: &Painter, rect: Rect, radius: f32, look: Look) {
    let mat = match look {
        // As nex's `paint::pill_material`: darker over a sharp wallpaper.
        Look::Glass { blurred: true } => Material::CONTROL,
        Look::Glass { blurred: false } => Material::CONTROL.tinted(Color32::from_black_alpha(200)),
        Look::Before => Material::REGULAR.tinted(Color32::from_black_alpha(56)),
    };
    egui_glass::paint(painter, rect, radius, &mat);
}

/// Title bar tabs, a sidebar, two panes and a toast; with `cursor`, a terminal cursor under the
/// toast's glass.
fn window_scene(painter: &Painter, screen: Rect, look: Look, cursor: bool) {
    const GAP: f32 = 10.0;
    const TITLE: f32 = 44.0;
    const SIDEBAR: f32 = 64.0;
    if look == Look::Before {
        painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0x18, 0x15, 0x17, 230));
    }

    let track_width = (screen.width() - 2.0 * GAP).min(480.0);
    let track = Rect::from_min_size(pos2(screen.center().x - track_width / 2.0, screen.top() + 7.0), vec2(track_width, 30.0));
    // As nex's `paint::track_fill`: the focused pane's tint.
    let track_fill = match look {
        Look::Glass { blurred } => pane_material(BG, OPACITY, blurred, 1.0).tint,
        Look::Before => Color32::from_black_alpha(70),
    };
    painter.rect_filled(track, track.height() / 2.0, track_fill);
    for (i, title) in ["nex — zsh", "cargo watch", "logs"].into_iter().enumerate() {
        let width = track.width() / 3.0;
        let tab = Rect::from_min_size(pos2(track.left() + i as f32 * width, track.top()), vec2(width, track.height())).shrink(2.0);
        if i == 0 {
            control(painter, tab, tab.height() / 2.0, look);
        }
        let color = if i == 0 { Color32::WHITE } else { DIM };
        painter.text(tab.center(), Align2::CENTER_CENTER, title, FontId::proportional(13.0), color);
    }

    let body = Rect::from_min_max(pos2(screen.left(), screen.top() + TITLE), screen.max);
    for (i, letter) in ["T", "F", "G", "S"].into_iter().enumerate() {
        let center = pos2(body.left() + SIDEBAR / 2.0, body.top() + 30.0 + i as f32 * 52.0);
        if i == 0 {
            control(painter, Rect::from_center_size(center, Vec2::splat(46.0)), 14.0, look);
        }
        painter.circle_filled(center, 15.0, Color32::from_black_alpha(if i == 0 { 70 } else { 120 }));
        painter.text(center, Align2::CENTER_CENTER, letter, FontId::proportional(14.0), Color32::WHITE);
    }

    let area = Rect::from_min_max(pos2(body.left() + SIDEBAR, body.top()), body.max - Vec2::splat(GAP));
    let (first, second) = if screen.width() > screen.height() {
        let w = (area.width() - GAP) / 2.0;
        (Rect::from_min_size(area.min, vec2(w, area.height())), Rect::from_min_max(pos2(area.right() - w, area.top()), area.max))
    } else {
        let h = (area.height() - GAP) / 2.0;
        (Rect::from_min_size(area.min, vec2(area.width(), h)), Rect::from_min_max(pos2(area.left(), area.bottom() - h), area.max))
    };
    let toast = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 52.0), vec2(170.0, 38.0));
    pane(painter, first, look, true, "zsh");
    pane(painter, second, look, false, "cargo");
    if cursor {
        painter.rect_filled(Rect::from_center_size(toast.center() - vec2(30.0, 0.0), vec2(9.0, 18.0)), 0.0, GREEN);
    }
    control(painter, toast, toast.height() / 2.0, look);
    painter.text(toast.center(), Align2::CENTER_CENTER, "Copied 3 lines", FontId::proportional(14.0), Color32::WHITE);
}

/// The keyboard button plain, armed and talking, over a pane of text.
fn lens_scene(painter: &Painter, screen: Rect, _t: f32) {
    let area = screen.shrink(10.0);
    pane(painter, area, Look::Glass { blurred: true }, true, "zsh");
    let states = [
        ("plain", Material::LENS),
        ("armed", Material::LENS.tinted(Color32::from_rgba_unmultiplied(0x6c, 0xa8, 0xff, 110))),
        ("talking", Material::LENS.tinted(Color32::from_rgba_unmultiplied(0xf2, 0x77, 0x7a, 120))),
    ];
    for (i, (caption, mat)) in states.into_iter().enumerate() {
        // At the left, where the listing is, so there is text under each lens to bend.
        let center = pos2(area.left() + 80.0 + i as f32 * 110.0, area.top() + 150.0);
        egui_glass::paint(painter, Rect::from_center_size(center, Vec2::splat(56.0)), 28.0, &mat);
        painter.text(center, Align2::CENTER_CENTER, "⌨", FontId::proportional(24.0), Color32::WHITE);
        let at = center + vec2(0.0, 44.0);
        let galley = painter.layout_no_wrap(caption.into(), FontId::proportional(13.0), Color32::WHITE);
        let back = Align2::CENTER_CENTER.anchor_size(at, galley.size()).expand2(vec2(8.0, 3.0));
        painter.rect_filled(back, back.height() / 2.0, Color32::from_black_alpha(200));
        painter.text(at, Align2::CENTER_CENTER, caption, FontId::proportional(13.0), Color32::WHITE);
    }
}

/// One sheet of the glide scene: a glass notice card with text, and three opaque agent cards.
fn sheet(painter: &Painter, area: Rect, title: &str, accent: Color32, notice_drop: f32) {
    let inner = area.shrink(24.0);
    let card = Rect::from_min_size(inner.min + vec2(0.0, notice_drop), vec2(inner.width(), 72.0));
    egui_glass::paint(painter, card, 14.0, &Material::REGULAR);
    painter.text(card.min + vec2(16.0, 22.0), Align2::LEFT_CENTER, title, FontId::proportional(16.0), TEXT);
    painter.text(card.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, "A notice on glass, mid-glide", FontId::proportional(13.0), DIM);
    for i in 0..3 {
        let top = card.bottom() + 16.0 + i as f32 * 64.0;
        let rect = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 52.0));
        painter.rect_filled(rect, 10.0, BG);
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(5.0, rect.height())).shrink2(vec2(0.0, 6.0)), 2.0, accent);
        painter.text(rect.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, format!("{title} agent {}", i + 1), FontId::proportional(14.0), TEXT);
    }
}

/// The offset and alpha of the old and the new sheet at `t` (0..1) of the glide.
fn glide_params(t: f32) -> [(Vec2, f32); 2] {
    [(vec2(-96.0 * t, 0.0), 0.9 * (1.0 - t)), (vec2(112.0 * (1.0 - t), 0.0), (1.2 * t).min(1.0))]
}

/// A tab switch at `t` (0..1) of its glide: the old sheet and the new one, each moved and faded as the
/// app's glide transition does.
pub(crate) fn glide_scene(painter: &Painter, screen: Rect, t: f32) {
    use egui::emath::TSTransform;
    use egui::epaint::shape_transform::adjust_colors;

    let area = screen.shrink(10.0);
    pane(painter, area, Look::Glass { blurred: true }, true, "zsh");
    let ctx = painter.ctx();
    let layer = painter.layer_id();
    let [old, new] = glide_params(t);
    let sheets = [("Old tab", BLUE, 0.0, old), ("New tab", GREEN, 140.0, new)];
    for (title, accent, drop, (offset, alpha)) in sheets {
        let start = painter.add(egui::Shape::Noop);
        sheet(painter, area, title, accent, drop);
        let end = painter.add(egui::Shape::Noop);
        ctx.graphics_mut(move |g| {
            let list = g.entry(layer);
            list.transform_range(start, end, TSTransform::from_translation(offset));
            for i in start.0..end.0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), move |cs| {
                    adjust_colors(&mut cs.shape, move |c| {
                        if *c != Color32::PLACEHOLDER {
                            *c = c.gamma_multiply(alpha);
                        }
                    });
                    egui_glass::restyle(&mut cs.shape, alpha);
                    cs.clip_rect = cs.clip_rect.intersect(area);
                });
            }
        });
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Scene {
    pub(crate) name: &'static str,
    pub(crate) wallpaper: fn(usize, usize) -> Image,
    pub(crate) blurred: bool,
    /// Draws the scene at time `t`; the still scenes ignore it.
    pub(crate) draw: fn(&Painter, Rect, f32),
}

pub(crate) const SCENES: [Scene; 5] = [
    Scene { name: "scene1", wallpaper: colorful, blurred: true, draw: |p, r, _| window_scene(p, r, Look::Glass { blurred: true }, false) },
    Scene { name: "scene2", wallpaper: dark_busy, blurred: false, draw: |p, r, _| window_scene(p, r, Look::Glass { blurred: false }, false) },
    Scene { name: "scene3", wallpaper: colorful, blurred: true, draw: lens_scene },
    Scene { name: "glide", wallpaper: colorful, blurred: true, draw: glide_scene },
    Scene { name: "before-scene1", wallpaper: colorful, blurred: false, draw: |p, r, _| window_scene(p, r, Look::Before, false) },
];

/// The window scene whose terminal cursor, under the toast's glass, shows from `t = 0.5` on.
pub(crate) fn blink_scene(painter: &Painter, screen: Rect, t: f32) {
    window_scene(painter, screen, Look::Glass { blurred: true }, t >= 0.5);
}

/// The gap between the two cards of [`pair_scene`], in points: close enough to share one
/// capture on `Quality::Mobile`.
const PAIR_GAP: f32 = 8.0;

/// Two glass cards [`PAIR_GAP`] apart, painted one right after the other with nothing between
/// them, over opaque terminal text. `t` (0..1) slides the pair to the right. Only `--check`
/// draws it.
pub(crate) fn pair_scene(painter: &Painter, screen: Rect, t: f32) {
    const SLIDE: f32 = 80.0;
    let area = screen.shrink(10.0);
    painter.rect_filled(area, 0.0, BG);
    terminal(painter, area, "zsh");
    let size = vec2(120.0, 72.0);
    let first = Rect::from_min_size(area.min + vec2(24.0 + SLIDE * t, 60.0), size);
    let second = first.translate(vec2(0.0, size.y + PAIR_GAP));
    egui_glass::paint(painter, first, 14.0, &Material::REGULAR);
    egui_glass::paint(painter, second, 14.0, &Material::REGULAR);
}

/// The time every PNG is drawn at.
pub(crate) const FROZEN: f32 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_at_half_is_the_frozen_glide() {
        let [(old, old_alpha), (new, new_alpha)] = glide_params(0.5);
        assert_eq!((old.x, old.y, old_alpha), (-48.0, 0.0, 0.45));
        assert_eq!((new.x, new.y, new_alpha), (56.0, 0.0, 0.6));
    }
}
