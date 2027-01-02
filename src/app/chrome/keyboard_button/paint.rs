//! Painting the keyboard button: the glass disc, the joystick's track and knob, and their icons.

use std::f32::consts::{PI, TAU};

use egui::{Color32, Id, Key, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use egui_glass::{Material, fallback};

use crate::app::App;
use crate::app::chrome::keyboard_button::gesture::{SPRING_TIME, unit};
use crate::app::chrome::keyboard_button::{KeyboardButton, SIZE, Target};
use crate::ui::icons::{icon_control, icon_keyboard, icon_keyboard_hide, icon_mic, icon_pause, icon_play};
use crate::ui::motion::glide::{Lerp, animations, ease_out};
use crate::ui::overlays::painted;
use crate::ui::theme::Theme;

/// The joystick's track, as wide as the button opens to.
const TRACK: f32 = 76.0;

/// How far along each of the button's animations is, 0 to 1.
struct Phases {
    /// Pressed (not as a joystick).
    press: f32,
    /// Listening (talking).
    talk: f32,
    /// The joystick's track opened out.
    track: f32,
    /// Ctrl armed for the next key.
    armed: f32,
    /// Over a reading (play and pause).
    reading: f32,
    /// The keyboard up.
    up: f32,
}

/// What every step of a frame paints with.
struct Brush<'a> {
    ctx: &'a egui::Context,
    painter: Painter,
    theme: Theme,
    /// Whether animations are on.
    anim: bool,
    now: f64,
}

impl App {
    /// The button for `target` in `rect`, faded by `fade`: the joystick's track, the disc (the
    /// knob, while it's a joystick), the armed ring, then the glyph.
    pub(super) fn paint_keyboard_button(&self, ctx: &egui::Context, rect: Rect, fade: f32, target: Target, now: f64) {
        let theme = Theme::from_config(&self.cfg);
        let kb = &self.chrome.keyboard_button;
        let anim = animations(ctx);
        let at = phases(ctx, kb, target, anim);
        // The button glides up and down with the keyboard rather than jumping.
        let cy = if anim { ctx.animate_value_with_time(Id::new(("keyboard-button", "y")), rect.center().y, 0.25) } else { rect.center().y };
        let center = Pos2::new(rect.center().x, cy);
        // Without animations the knob doesn't spring back: it is centered once let go.
        let knob = if anim || kb.stick_active() { kb.knob(now) } else { Vec2::ZERO };
        if anim && (kb.spring.is_some_and(|(_, at)| now - at < SPRING_TIME) || kb.ctrl_armed || kb.talk.is_some()) {
            ctx.request_repaint();
        }

        let mut painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("keyboard-button")));
        painter.multiply_opacity(fade);
        let brush = Brush { ctx, painter, theme, anim, now };

        if at.track > 0.0 {
            paint_track(&brush, kb, center, at.track);
        }
        let c = center + knob;
        let radius = paint_disc(&brush, kb, c, &at);
        // (Gliding with the keyboard, it is not where its presses are claimed.)
        if fade > 0.0 {
            let side = if at.track > 0.0 { TRACK } else { radius * 2.0 };
            painted::note(ctx, "keyboard-button", Rect::from_center_size(center, Vec2::splat(side)));
        }
        self.paint_glyph(&brush, c, radius, &at);
    }

    /// The glyph: the keyboard (with a down chevron while it's up, to put it away), turning
    /// into ⌃ while Ctrl is armed; play or pause over a reading; gone while the button is a
    /// joystick.
    fn paint_glyph(&self, brush: &Brush<'_>, c: Pos2, radius: f32, at: &Phases) {
        let (p, theme) = (&brush.painter, &brush.theme);
        let Phases { talk, track, armed, reading, up, .. } = *at;
        let glyph_alpha = 1.0 - track;
        if glyph_alpha > 0.0 {
            let color = theme.text_bright.gamma_multiply(0.88 * glyph_alpha);
            let side = radius * 2.0 * 0.5;
            let kb_scale = 1.0 - 0.4 * armed;
            let kb_rect = Rect::from_center_size(c, Vec2::splat(side * kb_scale));
            // The mic takes the place of the other glyphs while talking, play and pause while
            // reading.
            let rest = (1.0 - talk) * (1.0 - reading);
            if up < 1.0 {
                icon_keyboard(p, kb_rect, color.gamma_multiply((1.0 - up) * (1.0 - armed) * rest));
            }
            if up > 0.0 {
                icon_keyboard_hide(p, kb_rect, color.gamma_multiply(up * (1.0 - armed) * rest));
            }
            if armed > 0.0 {
                let ctrl = Rect::from_center_size(c, Vec2::splat(side * (0.6 + 0.4 * armed)));
                icon_control(p, ctrl, theme.text_bright.gamma_multiply(armed * glyph_alpha * rest));
            }
            if talk > 0.0 {
                let mic = Rect::from_center_size(c, Vec2::splat(side * (0.7 + 0.3 * talk)));
                icon_mic(p, mic, theme.text_bright.gamma_multiply(talk * glyph_alpha * (1.0 - reading)), true);
            }
            if reading > 0.0 {
                // Play while it fades out, the reading being closed by then.
                let icon = if self.focused_reading().is_some_and(|r| r.playing) { icon_pause } else { icon_play };
                icon(p, kb_rect, color.gamma_multiply(reading));
            }
        }
    }
}

/// Advances the button's animations toward its state for `target` (jumping there with
/// animations off).
fn phases(ctx: &egui::Context, kb: &KeyboardButton, target: Target, anim: bool) -> Phases {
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
    let reading = ease("reading", target == Target::Reading, 0.15);
    let up = ease("up", !kb.down(target), 0.15);
    Phases { press, talk, track, armed, reading, up }
}

/// The joystick's track, opening out from under the button, with a chevron each way (the
/// one being held brighter, and nudged out at each arrow it sends).
fn paint_track(brush: &Brush<'_>, kb: &KeyboardButton, center: Pos2, track: f32) {
    let Brush { ctx, painter: p, theme, anim, now } = brush;
    let (anim, now) = (*anim, *now);
    let radius = SIZE / 2.0 + (TRACK - SIZE) / 2.0 * track;
    let fill = fill_color(0.0).gamma_multiply(0.55);
    let plain = Glass { fill, tint: Color32::TRANSPARENT, rim: Color32::from_white_alpha(26), shadow: 0.5 };
    glass(p, center, radius, plain, track);
    let active = kb.press.as_ref().and_then(|p| p.stick.as_ref()).and_then(|s| s.dir);
    let tick = if anim { (1.0 - (now - kb.tick_at) as f32 / 0.12).clamp(0.0, 1.0) } else { 0.0 };
    for dir in [Key::ArrowUp, Key::ArrowRight, Key::ArrowDown, Key::ArrowLeft] {
        let on = active == Some(dir);
        let nudge = if on { 2.0 * tick } else { 0.0 };
        let at = center + unit(dir) * (radius - 9.0 + nudge);
        let color = theme.text_bright.gamma_multiply(if on { 0.95 } else { 0.32 } * track);
        chevron(p, at, unit(dir), 4.0, color);
    }
    if tick > 0.0 {
        ctx.request_repaint();
    }
}

/// The button itself at `c` (the knob, while it's a joystick), and around it the hairline
/// ring that breathes while Ctrl is armed. Returns the disc's radius.
fn paint_disc(brush: &Brush<'_>, kb: &KeyboardButton, c: Pos2, at: &Phases) -> f32 {
    let Brush { painter: p, theme, anim, now, .. } = brush;
    let (anim, now) = (*anim, *now);
    let Phases { press, talk, armed, .. } = *at;
    let pulse = if kb.ctrl_armed && anim && now - kb.armed_at < 0.3 { 1.0 + 0.08 * (PI * ((now - kb.armed_at) / 0.3) as f32).sin() } else { 1.0 };
    // Talking: a slow, gentle swell, as if breathing with the voice.
    let swell = if anim { 1.0 + 0.05 * talk * (0.5 + 0.5 * (TAU * (now / 1.1) as f32).sin()) } else { 1.0 };
    let radius = SIZE / 2.0 * (1.0 - 0.08 * press) * pulse * swell;
    // The plain button's color (`from`) turning blue when armed and red while talking.
    let colored = |from: Color32| Color32::lerp(Color32::lerp(from, theme.blue.gamma_multiply(0.5), armed), theme.red.gamma_multiply(0.8), talk);
    let fill = colored(fill_color(press));
    // Real glass is darkened like the flat disc until then, so it isn't a bare rim.
    let tint = colored(Color32::from_black_alpha(70));
    let rim = Color32::lerp(Color32::lerp(Color32::from_white_alpha(34), theme.blue.gamma_multiply(0.85), armed), theme.red, talk);
    glass(p, c, radius, Glass { fill, tint, rim, shadow: 1.0 }, 1.0);

    // Armed: a hairline ring that breathes while it waits for the key.
    if armed > 0.0 {
        let breath = if anim { 0.4 + 0.4 * (0.5 + 0.5 * (TAU * (now / 1.6) as f32).sin()) } else { 0.8 };
        p.circle_stroke(c, radius + 3.5, Stroke::new(1.0_f32, theme.blue.gamma_multiply(breath * armed)));
    }
    radius
}

/// The button's glass fill, lightened by `press` (0 to 1).
fn fill_color(press: f32) -> Color32 {
    let lift = (22.0 * press) as u8;
    Color32::from_rgba_unmultiplied(0x5a + lift, 0x55 + lift, 0x5e + lift, 165)
}

struct Glass {
    /// The flat disc's fill.
    fill: Color32,
    /// The color of the real glass; transparent is clear.
    tint: Color32,
    rim: Color32,
    /// How much of the drop shadow to draw (0 to 1).
    shadow: f32,
}

/// A round glass shape, like [`glass_pill`](crate::ui::surfaces::paint::glass_pill) for a circle, faded
/// by `alpha`: Liquid Glass tinted with `g.tint` (with `g.rim` drawn on it unless it is the
/// plain rim), or without it the flat [`fallback::circle`].
fn glass(p: &Painter, c: Pos2, radius: f32, g: Glass, alpha: f32) {
    if !egui_glass::is_active(p.ctx()) {
        p.add(fallback::circle(c, radius, g.fill, g.rim, g.shadow, alpha));
        return;
    }
    let mat = Material { shadow: Material::LENS.shadow * g.shadow, opacity: alpha, ..Material::LENS }.tinted(g.tint);
    egui_glass::paint(p, Rect::from_center_size(c, Vec2::splat(radius * 2.0)), radius, &mat);
    if g.rim != fallback::default_rim() {
        p.circle_stroke(c, radius - 0.5, Stroke::new(1.0_f32, g.rim.gamma_multiply(alpha)));
    }
}

/// A small chevron at `at` pointing along `dir`, `k` long on each arm.
fn chevron(p: &Painter, at: Pos2, dir: Vec2, k: f32, c: Color32) {
    let side = dir.rot90();
    let tip = at + dir * (k * 0.5);
    let back = tip - dir * k;
    p.add(Shape::line(vec![back + side * k, tip, back - side * k], Stroke::new(1.5_f32, c)));
}
