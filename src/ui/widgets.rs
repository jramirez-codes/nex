//! Small interactive pieces built from the painting primitives: icon buttons, a segmented
//! control, the overlay scrollbar, the frame a pane's drawing shares, plus helpers for
//! questions every part of the UI asks (is the window maximized? was this rect pressed?).

use egui::epaint::Shadow;
use egui::{Align2, Color32, FontId, Id, Painter, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::ui::motion::glide::Glide;
use crate::ui::surfaces::paint::glass_highlight;
use crate::ui::theme::{ACCENT, HOVER, SEGMENT_ON, SEGMENT_TRACK, Theme, white_alpha};

/// Draws an icon into a rect in a color (the shape of every `icons::icon_*` function).
pub type IconFn<'a> = dyn Fn(&Painter, Rect, Color32) + 'a;

/// How a button's hover background is drawn.
#[derive(Clone, Copy)]
pub enum HoverShape {
    /// A rounded rectangle filling the button.
    Rounded(u8),
    /// A circle of this radius at the button's center.
    Circle(f32),
}

/// A clickable icon: a hover background, an icon that brightens on hover, an optional tooltip.
///
/// ```ignore
/// let clicked = IconButton::new(rect, Id::new("close"), theme.text_dim, theme.text_bright)
///     .tooltip("Close")
///     .show(ui, painter, |p, r, c| icons::icon_close(p, r, c));
/// ```
pub struct IconButton<'a> {
    rect: Rect,
    icon_rect: Rect,
    id: Id,
    tip: Option<&'a str>,
    color: Color32,
    hover_color: Color32,
    hover_fill: Color32,
    shape: HoverShape,
    enabled: bool,
    active: bool,
}

impl<'a> IconButton<'a> {
    /// A button at `rect`; the icon is drawn in `color`, or `hover_color` while hovered.
    pub fn new(rect: Rect, id: Id, color: Color32, hover_color: Color32) -> Self {
        Self {
            rect,
            icon_rect: rect,
            id,
            tip: None,
            color,
            hover_color,
            hover_fill: HOVER,
            shape: HoverShape::Rounded(6),
            enabled: true,
            active: false,
        }
    }

    pub fn tooltip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// Where the icon is drawn (defaults to the whole button).
    pub fn icon_rect(mut self, r: Rect) -> Self {
        self.icon_rect = r;
        self
    }

    pub fn hover(mut self, shape: HoverShape, fill: Color32) -> Self {
        self.shape = shape;
        self.hover_fill = fill;
        self
    }

    /// A disabled button is drawn faded and never reports clicks.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// An active (toggled on, or drop-target) button gets an accent background.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Draw the button with `draw(painter, icon_rect, color)`; returns whether it was clicked.
    pub fn show(self, ui: &Ui, painter: &Painter, draw: impl FnOnce(&Painter, Rect, Color32)) -> bool {
        let resp = ui.interact(self.rect, self.id, Sense::click());
        let hovered = resp.hovered();
        if self.active {
            self.fill(painter, ACCENT.gamma_multiply(0.25));
        } else if self.enabled && hovered {
            self.fill(painter, self.hover_fill);
        }
        let color = match (self.enabled, hovered || self.active) {
            (false, _) => self.color.gamma_multiply(0.4),
            (true, true) => self.hover_color,
            (true, false) => self.color,
        };
        draw(painter, self.icon_rect, color);
        let resp = match self.tip {
            Some(tip) => resp.on_hover_text(tip),
            None => resp,
        };
        self.enabled && resp.clicked_by(PointerButton::Primary)
    }

    fn fill(&self, painter: &Painter, color: Color32) {
        match self.shape {
            HoverShape::Rounded(radius) => {
                painter.rect_filled(self.rect, radius, color);
            }
            HoverShape::Circle(radius) => {
                painter.circle_filled(self.rect.center(), radius, color);
            }
        }
    }
}

pub fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Whether the window is in full screen (on macOS this hides the traffic lights).
pub fn is_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// Whether the primary button was pressed this frame with the pointer inside `rect`.
pub fn pressed_in(ui: &Ui, rect: Rect) -> bool {
    ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_pressed())
}

/// How long the overlay scrollbar stays fully shown after the last scroll or hover (seconds);
/// it fades out after that.
const SHOWN_FOR: f32 = 0.9;

/// Where a scrolled view is: `offset` into `content` points, `view` of them visible.
#[derive(Clone, Copy)]
pub struct ScrollSpan {
    pub offset: f32,
    pub content: f32,
    pub view: f32,
}

/// A thin macOS-style overlay scrollbar along the right edge of `track`, for a view at `span`.
/// It fades in while the pointer is over the view or it was scrolled in the last second
/// (`active_at`, the last time it was), and widens when its thumb is hovered. Only the thumb
/// takes presses, from a mouse and while it shows: a click or a drag anywhere else, and a
/// finger anywhere, are left to the view under it (a finger scrolls the view itself). Dragging
/// the thumb returns the new offset.
pub fn overlay_scrollbar(ui: &Ui, painter: &Painter, track: Rect, id: Id, span: ScrollSpan, active_at: &mut f64) -> Option<f32> {
    let ScrollSpan { offset, content, view } = span;
    if content <= view + 0.5 || track.height() < 24.0 {
        return None;
    }
    let ctx = ui.ctx();
    let now = ui.input(|i| i.time);
    let inner = track.shrink2(Vec2::new(0.0, 4.0));
    let thumb_h = (inner.height() * view / content).max(28.0).min(inner.height());
    let max_offset = content - view;
    let t = (offset / max_offset).clamp(0.0, 1.0);
    let top = inner.top() + (inner.height() - thumb_h) * t;
    // The thumb's rows of a strip along the edge, wider than the thumb to be easy to grab.
    let grab = Rect::from_min_max(Pos2::new(track.right() - 14.0, top), Pos2::new(track.right(), top + thumb_h));
    // egui hands out a press by the last frame's widgets, so a finger landing on a thumb the
    // mouse could grab is given to it all the same: a touch never moves it.
    let touch = ui.input(|i| i.any_touches());
    let shown = now - *active_at < f64::from(SHOWN_FOR) || ui.rect_contains_pointer(track);
    let grabbable = !touch && (shown || ctx.is_being_dragged(id));
    let resp = ui.interact(grab, id, if grabbable { Sense::drag() } else { Sense::hover() });
    let held = !touch && resp.dragged();
    let near = (grabbable && resp.hovered()) || held;
    if near || ui.rect_contains_pointer(track) {
        *active_at = now;
    }
    let idle = (now - *active_at) as f32;
    let target = if idle < SHOWN_FOR { 1.0 } else { 0.0 };
    let alpha = ctx.animate_value_with_time(id.with("alpha"), target, if target > 0.5 { 0.12 } else { 0.35 });
    let width = ctx.animate_value_with_time(id.with("width"), if near { 9.0 } else { 6.0 }, 0.12);
    // One wake-up for when the fade-out should start; the fade itself asks for its frames.
    if idle < SHOWN_FOR {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(SHOWN_FOR - idle));
    }
    let thumb = Rect::from_min_size(Pos2::new(track.right() - width - 3.0, top), Vec2::new(width, thumb_h));
    if alpha > 0.01 {
        let fill = if near { Color32::from_white_alpha(110) } else { Color32::from_white_alpha(70) };
        painter.rect_filled(thumb, (width / 2.0) as u8, fill.gamma_multiply(alpha));
    }
    if held {
        let per_point = max_offset / (inner.height() - thumb_h).max(1.0);
        return Some((offset + resp.drag_delta().y * per_point).clamp(0.0, max_offset));
    }
    None
}

/// Whether the mouse holds the thumb of the [`overlay_scrollbar`] with id `id` (a press there
/// isn't one on the view under it).
pub fn scrollbar_held(ui: &Ui, id: Id) -> bool {
    ui.ctx().is_being_dragged(id) && !ui.input(|i| i.any_touches())
}

/// What a pane's drawing shares each frame, for panes that draw their own content (Agents,
/// Changes): where it may take input, and ids unique to the pane. A pane's own frame struct
/// holds one and derefs to it.
#[derive(Clone, Copy)]
pub struct PaneFrame<'a> {
    pub ui: &'a Ui,
    pub theme: &'a Theme,
    /// The pane's id (`PaneId`'s number), which makes the ids its own.
    pub pane: u64,
    /// Where interaction is allowed (the pane's visible content).
    pub clip: Rect,
    /// The pane has keyboard focus (its selection is drawn in the accent color only then).
    pub focused: bool,
}

impl PaneFrame<'_> {
    /// An id for `what`, unique to this pane.
    pub fn id(&self, what: impl std::hash::Hash) -> Id {
        Id::new(("pane", self.pane, what))
    }

    /// A click target, cut to the visible area so off-screen rows never take clicks.
    pub fn interact(&self, r: Rect, what: impl std::hash::Hash) -> Option<egui::Response> {
        let r = r.intersect(self.clip);
        r.is_positive().then(|| self.ui.interact(r, self.id(what), Sense::click()))
    }
}

/// What a segment of a [`Segmented`] control shows.
pub enum SegmentFace<'a> {
    Text(String),
    /// An icon, drawn `icon_size` points square in the segment's middle.
    Icon(&'a IconFn<'a>),
}

/// A macOS-style segmented control: segments side by side in a recessed track, the selected
/// one on a raised pill that glides (and stretches) to the next one picked. Segments brighten
/// on hover and may have tooltips.
///
/// ```ignore
/// let picked = Segmented::new(f.id("filter"))
///     .text("All", 40.0)
///     .text("Staged 3", 70.0)
///     .show(ui, painter, track, on, &mut self.view.segment, theme);
/// ```
pub struct Segmented<'a> {
    id: Id,
    segments: Vec<(SegmentFace<'a>, f32, Option<String>)>,
    font: FontId,
    icon_size: f32,
    glass: bool,
}

impl<'a> Segmented<'a> {
    pub fn new(id: Id) -> Self {
        Segmented { id, segments: Vec::new(), font: FontId::proportional(12.0), icon_size: 12.0, glass: false }
    }

    /// A segment labeled `label`, `width` points wide.
    pub fn text(mut self, label: impl Into<String>, width: f32) -> Self {
        self.segments.push((SegmentFace::Text(label.into()), width, None));
        self
    }

    /// A segment showing `icon`, `width` points wide.
    pub fn icon(mut self, icon: &'a IconFn<'a>, width: f32) -> Self {
        self.segments.push((SegmentFace::Icon(icon), width, None));
        self
    }

    /// A tooltip for the segment added last.
    pub fn tooltip(mut self, tip: impl Into<String>) -> Self {
        if let Some(last) = self.segments.last_mut() {
            last.2 = Some(tip.into());
        }
        self
    }

    /// The labels' font (12 pt proportional unless set).
    pub fn font(mut self, font: FontId) -> Self {
        self.font = font;
        self
    }

    /// The icons' size (12 pt unless set).
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// The selected segment's pill is accent-tinted glass, as what's selected in the Files
    /// pane's listing is (a translucent accent fill where glass can't draw).
    pub fn glass(mut self) -> Self {
        self.glass = true;
        self
    }

    /// The track's width for these segments: theirs plus its 2 pt inset on each side.
    pub fn width(&self) -> f32 {
        self.segments.iter().map(|s| s.1).sum::<f32>() + 4.0
    }

    /// Draw the control in `track` with segment `selected` on, the pill's position kept in
    /// `glide` (the caller's, between frames). Returns the segment clicked, if it's another
    /// one than `selected`.
    pub fn show(self, ui: &Ui, painter: &Painter, track: Rect, selected: usize, glide: &mut Glide, theme: &Theme) -> Option<usize> {
        if self.segments.is_empty() {
            return None;
        }
        painter.rect_filled(track, 8, SEGMENT_TRACK);
        painter.rect_stroke(track, 8, Stroke::new(1.0_f32, white_alpha(8)), StrokeKind::Inside);
        let mut x = track.left() + 2.0;
        let slots: Vec<Rect> = self
            .segments
            .iter()
            .map(|(_, w, _)| {
                let r = Rect::from_min_size(Pos2::new(x, track.top() + 2.0), Vec2::new(*w, track.height() - 4.0));
                x += w;
                r
            })
            .collect();
        let last = slots.len() - 1;
        let selected = selected.min(last);
        // The pill glides between segments, stretching to their widths.
        let at = glide.value(ui.ctx(), selected as f32).clamp(0.0, last as f32);
        let (i, frac) = (at.floor() as usize, at.fract());
        let (a, b) = (slots[i.min(last)], slots[(i + 1).min(last)]);
        let pill = Rect::from_min_max(a.min.lerp(b.min, frac), a.max.lerp(b.max, frac));
        if self.glass {
            glass_highlight(painter, pill, 6.0, theme.accent, 1.0);
        } else {
            let shadow = Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(70) };
            painter.add(shadow.as_shape(pill, 6));
            painter.rect_filled(pill, 6, SEGMENT_ON);
            painter.rect_stroke(pill, 6, Stroke::new(1.0_f32, white_alpha(16)), StrokeKind::Inside);
        }

        let clip = painter.clip_rect();
        let mut picked = None;
        for (k, ((face, _, tip), slot)) in self.segments.into_iter().zip(&slots).enumerate() {
            let r = slot.intersect(clip);
            let resp = r.is_positive().then(|| ui.interact(r, self.id.with(k), Sense::click()));
            let resp = match (resp, tip) {
                (Some(resp), Some(tip)) => Some(resp.on_hover_text(tip)),
                (resp, _) => resp,
            };
            let hovered = resp.as_ref().is_some_and(|r| r.hovered());
            let color = if k == selected {
                theme.text_bright
            } else if hovered {
                theme.text
            } else {
                theme.text_dim
            };
            match face {
                SegmentFace::Text(label) => {
                    painter.text(slot.center(), Align2::CENTER_CENTER, label, self.font.clone(), color);
                }
                SegmentFace::Icon(icon) => icon(painter, Rect::from_center_size(slot.center(), Vec2::splat(self.icon_size)), color),
            }
            if resp.is_some_and(|r| r.clicked()) && k != selected {
                picked = Some(k);
            }
        }
        picked
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// One frame at `time` with the scrollbar of a long view; returns the repaint delay asked for.
    fn frame(ctx: &egui::Context, time: f64, active_at: &mut f64) -> Duration {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 600.0));
        // An idle frame first: a request made by an earlier frame is still pending until one passes.
        let _ = ctx.run(egui::RawInput { time: Some(time - 0.001), screen_rect: Some(area), ..Default::default() }, |_| {});
        let input = egui::RawInput { time: Some(time), screen_rect: Some(area), ..Default::default() };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let span = ScrollSpan { offset: 100.0, content: 2000.0, view: 600.0 };
                overlay_scrollbar(ui, ui.painter(), area, Id::new("bar"), span, active_at);
            });
        });
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn the_scrollbar_wakes_once_to_fade_not_ten_times_a_second() {
        let ctx = egui::Context::default();
        let mut active_at = 10.0;
        let d = frame(&ctx, 10.0, &mut active_at);
        assert!((d.as_secs_f64() - 0.9).abs() < 0.03, "{d:?}");
        // Fading out: frames until the alpha reaches 0.
        let d = frame(&ctx, 10.95, &mut active_at);
        assert_eq!(d, Duration::ZERO);
        // Long after, with the alpha at 0: nothing requested.
        let mut ctx_active = 10.0;
        for t in [11.0, 11.2, 11.4, 11.6, 11.8, 12.0] {
            frame(&ctx, t, &mut ctx_active);
        }
        assert_eq!(frame(&ctx, 12.5, &mut ctx_active), Duration::MAX);
    }
}
