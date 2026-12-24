//! Drawing the Run and Copy buttons: pills of Liquid Glass (a flat tint without a renderer for
//! it), then what is on them.

use std::sync::Arc;

use egui::{Color32, CursorIcon, FontId, Galley, Painter, Pos2, Rect, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::view::sizes::{BODY_FONT, COPY_SIZE};
use crate::ui::icons;
use crate::ui::surfaces::glass::agents_highlight;
use crate::ui::theme::Theme;

use super::Button;

/// Copy's label once it has copied, the labels' font as a multiple of the body's, and the space
/// at its left (and between it and the check).
const COPIED_LABEL: &str = "Copied";
const LABEL_SCALE: f32 = 0.75;
const LABEL_PAD: f32 = 6.0;
/// The icon's distance from the Copy button's edges.
const ICON_INSET: f32 = 4.0;
/// Run's label, the size of its icon and the space between them.
const RUN_LABEL: &str = "Run";
const PLAY_SIZE: f32 = 12.0;
const PLAY_GAP: f32 = 4.0;

/// A button as it is drawn this frame.
struct Drawn {
    button: Button,
    /// The pill, on screen; Copy's reaches left over its label.
    pill: Rect,
    /// The pointer is on it.
    hot: bool,
    /// A press on it is going on.
    pressed: bool,
    /// It has just copied.
    copied: bool,
    /// "Copied", where there is room for it.
    label: Option<Arc<Galley>>,
}

impl Editor {
    /// Paint every code block's buttons over the text; `origin` is the column's top-left.
    pub(in crate::project_notes::editor) fn paint_block_buttons(&self, p: &Painter, origin: Pos2, t: &Theme) {
        let Some(lay) = self.layout() else { return };
        // Here, after the mouse has set its text cursor.
        if self.buttons.hot.is_some() {
            p.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let now = p.ctx().input(|i| i.time);
        let z = lay.zoom;
        let font = FontId::proportional(BODY_FONT * LABEL_SCALE * z);
        let mut drawn = Vec::new();
        for (i, code) in lay.block_code.iter().enumerate().filter(|(i, _)| lay.has_buttons(*i)) {
            let (copy, run) = (lay.copy_button(i), lay.run_button(i));
            let copied = self.copied_now(i, code, now);
            // The label only where it covers no text; with Run, that is where it would go.
            let label = (copied && run.is_none())
                .then(|| p.layout_no_wrap(COPIED_LABEL.to_owned(), font.clone(), t.text_dim))
                .filter(|g| !lay.covers_text(i, copy.with_min_x(copy.left() - g.size().x - LABEL_PAD * z)));
            let wide = label.as_ref().map_or(copy, |g| copy.with_min_x(copy.left() - g.size().x - LABEL_PAD * z));
            for (button, r, label) in [(Button::Run, run, None), (Button::Copy, Some(wide), label)] {
                let Some(pill) = r.map(|r| r.translate(origin.to_vec2())).filter(|r| p.clip_rect().intersects(*r)) else { continue };
                let hot = self.buttons.hot == Some((i, button));
                let pressed = self.buttons.armed.as_ref().is_some_and(|a| a.on == (i, button));
                drawn.push(Drawn { button, pill, hot, pressed, copied: button == Button::Copy && copied, label });
            }
        }
        // All the glass first: painted back to back it shares one capture of what is behind it.
        let glass = egui_glass::is_active(p.ctx());
        for d in &drawn {
            let accent = if d.button == Button::Run { t.green } else { Color32::WHITE };
            let (strength, flat) = match (d.pressed, d.hot) {
                (true, _) => (1.3, 0.28),
                (false, true) => (1.0, 0.2),
                (false, false) => (0.6, 0.12),
            };
            let radius = d.pill.height() / 2.0;
            if glass {
                egui_glass::paint(p, d.pill, radius, &agents_highlight(accent, strength));
            } else {
                p.rect_filled(d.pill, radius, accent.gamma_multiply(flat));
            }
        }
        for d in drawn {
            let color = if d.hot || d.copied { t.text } else { t.text_dim };
            match d.button {
                Button::Copy => {
                    if let Some(g) = d.label {
                        p.galley(Pos2::new(d.pill.left() + LABEL_PAD * z, d.pill.center().y - g.size().y / 2.0), g, t.text_dim);
                    }
                    let side = COPY_SIZE * z;
                    let glyph = Rect::from_min_max(Pos2::new(d.pill.right() - side, d.pill.top()), d.pill.max).shrink(ICON_INSET * z);
                    if d.copied {
                        icons::icon_tick(p, glyph, color);
                    } else {
                        // The selection menu's Copy glyph, so both copy buttons look alike.
                        icons::icon_edit(p, glyph, color, icons::EditGlyph::Copy);
                    }
                }
                Button::Run => {
                    let g = p.layout_no_wrap(RUN_LABEL.to_owned(), font.clone(), color);
                    let (side, gap) = (PLAY_SIZE * z, PLAY_GAP * z);
                    let left = d.pill.center().x - (side + gap + g.size().x) / 2.0;
                    let icon = Rect::from_min_size(Pos2::new(left, d.pill.center().y - side / 2.0), Vec2::splat(side));
                    icons::icon_play(p, icon, t.green);
                    p.galley(Pos2::new(left + side + gap, d.pill.center().y - g.size().y / 2.0), g, color);
                }
            }
        }
    }
}
