//! The egui-glass demo: a moving, colorful backdrop, a pill of glass to drag over it, and a
//! window (itself on glass) with every [`Material`] setting to tune.
//!
//! ```sh
//! cargo run -p egui-glass --example demo --release
//! ```

use eframe::egui::{self, Align2, Color32, FontId, Frame, Pos2, Rect, Sense, Slider, Stroke, Vec2, pos2, vec2};
use egui_glass::Material;

/// The draggable glass's size, in points.
const GLASS: Vec2 = vec2(320.0, 120.0);

fn main() -> eframe::Result {
    eframe::run_native(
        "egui-glass demo",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            egui_glass::install(&cc.egui_ctx, cc.gl.clone());
            Ok(Box::new(Demo { mat: Material::REGULAR, radius: GLASS.y / 2.0, center: None }))
        }),
    )
}

struct Demo {
    mat: Material,
    /// Corner radius of the draggable glass.
    radius: f32,
    /// Where the draggable glass is; the middle of the window until the first frame.
    center: Option<Pos2>,
}

impl eframe::App for Demo {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let area = ui.max_rect();
            backdrop(ui.painter(), area, ctx.input(|i| i.time) as f32);
            pane(ui.painter(), area);

            let mut center = self.center.unwrap_or_else(|| area.center());
            let response = ui.interact(Rect::from_center_size(center, GLASS), egui::Id::new("glass"), Sense::drag());
            center = area.clamp(center + response.drag_delta());
            self.center = Some(center);

            let rect = Rect::from_center_size(center, GLASS);
            egui_glass::paint(ui.painter(), rect, self.radius, &self.mat);
            ui.painter().text(center, Align2::CENTER_CENTER, "Drag me", FontId::proportional(24.0), Color32::WHITE);
        });

        egui::Window::new("Material").title_bar(false).resizable(false).default_pos(pos2(16.0, 16.0)).frame(Frame::NONE).show(ctx, |ui| {
            egui_glass::show(ui, Frame::window(&ctx.style()), &Material::THICK, |ui| self.controls(ui));
        });

        // The backdrop never stops moving.
        ctx.request_repaint();
    }
}

impl Demo {
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Material");
        ui.horizontal_wrapped(|ui| {
            for (name, preset) in [
                ("REGULAR", Material::REGULAR),
                ("CLEAR", Material::CLEAR),
                ("THICK", Material::THICK),
                ("PANEL", Material::PANEL),
                ("CONTROL", Material::CONTROL),
                ("LENS", Material::LENS),
                ("SHEET", Material::SHEET),
                ("SELECTED", Material::SELECTED),
            ] {
                if ui.button(name).clicked() {
                    self.mat = preset;
                }
            }
        });

        let m = &mut self.mat;
        for (name, value, range) in [
            ("refraction", &mut m.refraction, 0.0..=60.0),
            ("depth", &mut m.depth, 0.0..=60.0),
            ("blur", &mut m.blur, 0.0..=30.0),
            ("saturation", &mut m.saturation, 0.0..=3.0),
            ("rim", &mut m.rim, 0.0..=2.0),
            ("rim_width", &mut m.rim_width, 0.0..=4.0),
            ("dispersion", &mut m.dispersion, 0.0..=1.0),
            ("shadow", &mut m.shadow, 0.0..=1.0),
            ("shadow_radius", &mut m.shadow_radius, 0.0..=60.0),
            ("shadow_y", &mut m.shadow_y, -30.0..=30.0),
            ("corner_smoothing", &mut m.corner_smoothing, 0.0..=1.0),
            ("opacity", &mut m.opacity, 0.0..=1.0),
            ("body", &mut m.body, 0.0..=1.0),
            ("glow", &mut m.glow, 0.0..=1.0),
            ("highlight", &mut m.highlight, 0.0..=1.0),
            ("highlight_height", &mut m.highlight_height, 0.0..=1.0),
            ("rim_far", &mut m.rim_far, 0.0..=1.0),
            ("magnify", &mut m.magnify, 1.0..=2.0),
        ] {
            ui.add(Slider::new(value, range).text(name));
        }
        ui.horizontal(|ui| {
            ui.color_edit_button_srgba(&mut m.tint);
            ui.label("tint");
        });
        ui.add(Slider::new(&mut self.radius, 0.0..=GLASS.y / 2.0).text("corner radius"));

        ui.separator();
        let mut on = egui_glass::is_enabled(ui.ctx());
        if ui.checkbox(&mut on, "Glass on").changed() {
            egui_glass::set_enabled(ui.ctx(), on);
        }
        let active = egui_glass::is_active(ui.ctx());
        let quality = match egui_glass::quality(ui.ctx()) {
            Some(quality) => format!("{quality:?}"),
            None => "fallback".to_owned(),
        };
        ui.label(format!("active: {active}, quality: {quality}"));
    }
}

/// Paints a pane of glass with fake terminal text in the lower middle of `area`.
fn pane(painter: &egui::Painter, area: Rect) {
    let rect = Rect::from_center_size(area.center() + vec2(0.0, area.height() * 0.18), area.size() * vec2(0.7, 0.55));
    egui_glass::panel(painter, rect, 16.0, &Material::PANEL);
    let lines = [
        "$ cargo test -p egui-glass",
        "   Compiling egui-glass v0.1.0",
        "    Finished `test` profile in 4.21s",
        "     Running unittests src/lib.rs",
        "test result: ok. 0 failed",
        "$ git log --oneline",
        "$ _",
    ];
    let text = painter.with_clip_rect(rect);
    for (i, line) in lines.into_iter().enumerate() {
        let pos = rect.left_top() + vec2(18.0, 16.0 + 22.0 * i as f32);
        text.text(pos, Align2::LEFT_TOP, line, FontId::monospace(15.0), Color32::from_gray(220));
    }
}

/// Paints drifting stripes, circles and large text over `area` at `time` seconds, so that
/// what the glass does to them shows.
fn backdrop(painter: &egui::Painter, area: Rect, time: f32) {
    painter.rect_filled(area, 0.0, Color32::from_rgb(20, 24, 48));

    let colors = [
        Color32::from_rgb(255, 59, 48),
        Color32::from_rgb(255, 204, 0),
        Color32::from_rgb(52, 199, 89),
        Color32::from_rgb(0, 122, 255),
        Color32::from_rgb(175, 82, 222),
    ];

    // Diagonal stripes, sliding to the right.
    let spacing = 90.0;
    let period = spacing * colors.len() as f32;
    let slide = (time * 20.0).rem_euclid(period);
    let mut x = area.left() - period + slide;
    let mut colors_in_turn = colors.iter().cycle();
    while x < area.right() + area.height() {
        if let Some(&color) = colors_in_turn.next() {
            let ends = [pos2(x, area.top()), pos2(x - area.height(), area.bottom())];
            painter.line_segment(ends, Stroke::new(26.0, color));
        }
        x += spacing;
    }

    // Big circles, each on its own slow loop.
    for (i, &color) in colors.iter().enumerate() {
        let phase = i as f32 * 1.3;
        let drift = vec2((time * 0.23 + phase).sin() * 0.4, (time * 0.31 + phase * 2.0).cos() * 0.35);
        painter.circle_filled(area.center() + drift * area.size(), 60.0 + 12.0 * i as f32, color);
    }

    let lines = ["Liquid Glass", "The quick brown fox jumps", "over the lazy dog 0123456789"];
    for (i, line) in lines.into_iter().enumerate() {
        let pos = area.center() + vec2((time * 0.4 + i as f32).sin() * 40.0, (i as f32 - 1.0) * 70.0);
        painter.text(pos, Align2::CENTER_CENTER, line, FontId::proportional(48.0), Color32::WHITE);
    }
}
