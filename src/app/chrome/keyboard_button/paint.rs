//! Painting the keyboard button: the glass disc, the joystick's track and knob, and their icons.

use std::f32::consts::{PI, TAU};

use egui::epaint::{PathShape, PathStroke, Shadow};
use egui::{Color32, Id, Key, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::app::App;
use crate::app::chrome::keyboard_button::gesture::{SPRING_TIME, unit};
use crate::app::chrome::keyboard_button::{SIZE, Target};
use crate::ui::glide::{Lerp, animations, ease_out};
use crate::ui::icons::{icon_control, icon_keyboard, icon_keyboard_hide, icon_mic};
use crate::ui::theme::Theme;

/// The joystick's track, as wide as the button opens to.
const TRACK: f32 = 76.0;

impl App {
    pub(super) fn paint_keyboard_button(&self, ctx: &egui::Context, rect: Rect, fade: f32, target: Target, now: f64) {
        let theme = Theme::from_config(&self.cfg);
        let kb = &self.chrome.keyboard_button;
        let anim = animations(ctx);
        let ease = |id: &str, on: bool, time: f32| {
            if anim {
                ctx.animate_bool_with_time(Id::new(("keyboard-button", id)), on, time)
            } else if on {
                1.0
            } else {
                0.0
            }
        };
        let pressing = kb.press.as_ref().is_some_and(|p| p.stick.is_none());
        let press = ease("pressed", pressing, 0.08);
        let talk = ease("talk", kb.talk.is_some(), 0.15);
        let track = ease_out(ease("track", kb.stick_active(), 0.18));
        let armed = ease("armed", kb.ctrl_armed, 0.2);
        let up = ease("up", !kb.down(target), 0.15);
        // The button glides up and down with the keyboard rather than jumping.
        let cy = if anim { ctx.animate_value_with_time(Id::new(("keyboard-button", "y")), rect.center().y, 0.25) } else { rect.center().y };
        let center = Pos2::new(rect.center().x, cy);
        // Without animations the knob doesn't spring back: it is centered once let go.
        let knob = if anim || kb.stick_active() { kb.knob(now) } else { Vec2::ZERO };
        if anim && (kb.spring.is_some_and(|(_, at)| now - at < SPRING_TIME) || kb.ctrl_armed || kb.talk.is_some()) {
            ctx.request_repaint();
        }

        let mut p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("keyboard-button")));
        p.multiply_opacity(fade);

        // The joystick's track, opening out from under the button.
        if track > 0.0 {
            let radius = SIZE / 2.0 + (TRACK - SIZE) / 2.0 * track;
            glass(&p, center, radius, Glass { fill: fill_color(0.0).gamma_multiply(0.55), rim: Color32::from_white_alpha(26), shadow: 0.5 }, track);
            let active = kb.press.as_ref().and_then(|p| p.stick.as_ref()).and_then(|s| s.dir);
            let tick = if anim { (1.0 - (now - kb.tick_at) as f32 / 0.12).clamp(0.0, 1.0) } else { 0.0 };
            for dir in [Key::ArrowUp, Key::ArrowRight, Key::ArrowDown, Key::ArrowLeft] {
                let on = active == Some(dir);
                let nudge = if on { 2.0 * tick } else { 0.0 };
                let at = center + unit(dir) * (radius - 9.0 + nudge);
                let color = theme.text_bright.gamma_multiply(if on { 0.95 } else { 0.32 } * track);
                chevron(&p, at, unit(dir), 4.0, color);
            }
            if tick > 0.0 {
                ctx.request_repaint();
            }
        }

        // The button itself (the knob, while it's a joystick).
        let pulse = if kb.ctrl_armed && anim && now - kb.armed_at < 0.3 { 1.0 + 0.08 * (PI * ((now - kb.armed_at) / 0.3) as f32).sin() } else { 1.0 };
        // Talking: a slow, gentle swell, as if breathing with the voice.
        let swell = if anim { 1.0 + 0.05 * talk * (0.5 + 0.5 * (TAU * (now / 1.1) as f32).sin()) } else { 1.0 };
        let radius = SIZE / 2.0 * (1.0 - 0.08 * press) * pulse * swell;
        let c = center + knob;
        let tint = theme.blue.gamma_multiply(0.5);
        let fill = Color32::lerp(Color32::lerp(fill_color(press), tint, armed), theme.red.gamma_multiply(0.8), talk);
        let rim = Color32::lerp(Color32::lerp(Color32::from_white_alpha(34), theme.blue.gamma_multiply(0.85), armed), theme.red, talk);
        glass(&p, c, radius, Glass { fill, rim, shadow: 1.0 }, 1.0);

        // Armed: a hairline ring that breathes while it waits for the key.
        if armed > 0.0 {
            let breath = if anim { 0.4 + 0.4 * (0.5 + 0.5 * (TAU * (now / 1.6) as f32).sin()) } else { 0.8 };
            p.circle_stroke(c, radius + 3.5, Stroke::new(1.0_f32, theme.blue.gamma_multiply(breath * armed)));
        }

        // The glyph: the keyboard (with a down chevron while it's up, to put it away), turning
        // into ⌃ while Ctrl is armed; gone while the button is a joystick.
        let glyph_alpha = 1.0 - track;
        if glyph_alpha > 0.0 {
            let color = theme.text_bright.gamma_multiply(0.88 * glyph_alpha);
            let side = radius * 2.0 * 0.5;
            let kb_scale = 1.0 - 0.4 * armed;
            let kb_rect = Rect::from_center_size(c, Vec2::splat(side * kb_scale));
            // The mic takes the place of the other glyphs while talking.
            let rest = 1.0 - talk;
            if up < 1.0 {
                icon_keyboard(&p, kb_rect, color.gamma_multiply((1.0 - up) * (1.0 - armed) * rest));
            }
            if up > 0.0 {
                icon_keyboard_hide(&p, kb_rect, color.gamma_multiply(up * (1.0 - armed) * rest));
            }
            if armed > 0.0 {
                let ctrl = Rect::from_center_size(c, Vec2::splat(side * (0.6 + 0.4 * armed)));
                icon_control(&p, ctrl, theme.text_bright.gamma_multiply(armed * glyph_alpha * rest));
            }
            if talk > 0.0 {
                let mic = Rect::from_center_size(c, Vec2::splat(side * (0.7 + 0.3 * talk)));
                icon_mic(&p, mic, theme.text_bright.gamma_multiply(talk * glyph_alpha), true);
            }
        }
    }
}

/// The button's glass fill, lightened by `press` (0 to 1).
fn fill_color(press: f32) -> Color32 {
    let lift = (22.0 * press) as u8;
    Color32::from_rgba_unmultiplied(0x5a + lift, 0x55 + lift, 0x5e + lift, 165)
}

struct Glass {
    fill: Color32,
    rim: Color32,
    /// How much of the drop shadow to draw (0 to 1).
    shadow: f32,
}

/// A round glass shape, like [`glass_pill`](crate::ui::paint::glass_pill) for a circle: soft
/// shadow, translucent fill, hairline rim and a bright arc along the top edge, all faded by
/// `alpha`.
fn glass(p: &Painter, c: Pos2, radius: f32, g: Glass, alpha: f32) {
    let r = Rect::from_center_size(c, Vec2::splat(radius * 2.0));
    let shadow = Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha((120.0 * g.shadow * alpha) as u8) };
    p.add(shadow.as_shape(r, radius.min(255.0) as u8));
    p.circle_filled(c, radius, g.fill.gamma_multiply(alpha));
    p.circle_stroke(c, radius - 0.5, Stroke::new(1.0_f32, g.rim.gamma_multiply(alpha)));
    // The top highlight: an arc over the upper third, just inside the rim.
    let arc: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = PI * (1.25 + 0.5 * i as f32 / 24.0);
            c + Vec2::angled(a) * (radius - 1.5)
        })
        .collect();
    p.add(Shape::Path(PathShape::line(arc, PathStroke::new(1.0, Color32::from_white_alpha((50.0 * alpha) as u8)))));
}

/// A small chevron at `at` pointing along `dir`, `k` long on each arm.
fn chevron(p: &Painter, at: Pos2, dir: Vec2, k: f32, c: Color32) {
    let side = dir.rot90();
    let tip = at + dir * (k * 0.5);
    let back = tip - dir * k;
    p.add(Shape::line(vec![back + side * k, tip, back - side * k], Stroke::new(1.5_f32, c)));
}
