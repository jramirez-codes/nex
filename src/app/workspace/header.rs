//! A pane's header: its title (scrolled or rolling), the process label and its buttons.
//! The header is also the handle for dragging its pane. The label and title painters are
//! shared with closing panes' ghosts and the connect screen's handoff.

use egui::{Color32, CursorIcon, Id, Painter, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2};

use crate::pane::Axis;
use crate::ui::theme::{ERROR, HOVER, Theme};
use crate::ui::widgets::{HoverShape, IconButton, IconFn, pressed_in};
use crate::ui::{glide, icons, paint};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::animation::handoff::HeaderLabel;
use crate::app::animation::title_roll::RollFrame;
use crate::app::input::keymap;
use crate::app::ssh::mic::MicState;
use crate::app::workspace::draw::{PaneView, pane_painter};

/// A pane header button on desktop, and how far its icon sits inside it.
const DESKTOP_BUTTON: f32 = 28.0;
const DESKTOP_INSET: f32 = 4.5;

/// A pane header's sizes: desktop ones, or finger-sized ones with the sidebar tab bar (the
/// phone layout). The connect screen's card and the handoff use the same header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct HeaderMetrics {
    /// The header's height.
    pub(in crate::app) height: f32,
    /// A button's side, the distance from one button's center to the next, and how far its
    /// icon sits inside it.
    pub(in crate::app) button: f32,
    pub(in crate::app) step: f32,
    pub(in crate::app) inset: f32,
    /// From the header's right edge to the first (rightmost) button's center.
    pub(in crate::app) first_button: f32,
    /// The title's text size.
    pub(in crate::app) font: f32,
}

impl HeaderMetrics {
    /// The sizes for the sidebar tab bar (`sidebar`), or the desktop's.
    pub(in crate::app) fn new(sidebar: bool) -> Self {
        if sidebar {
            Self { height: 44.0, button: 36.0, step: 38.0, inset: 7.0, first_button: 26.0, font: 15.0 }
        } else {
            Self { height: 34.0, button: DESKTOP_BUTTON, step: 30.0, inset: DESKTOP_INSET, first_button: 22.0, font: 13.5 }
        }
    }

    /// The sizes `cfg`'s tab bar calls for.
    pub(in crate::app) fn for_config(cfg: &crate::config::Config) -> Self {
        Self::new(cfg.sidebar())
    }
}

impl App {
    /// Process glyph, title, and (on the focused or hovered card only, keeping the other
    /// headers clean) close / zoom / split buttons. Clicking the header focuses the pane.
    pub(super) fn pane_header(&mut self, ui: &Ui, header: Rect, pane: &PaneView, theme: &Theme) {
        let m = HeaderMetrics::for_config(&self.cfg);
        // Clipped to the card, which may still be growing out of a split.
        let painter = &pane_painter(ui, pane).with_clip_rect(pane.card);
        let show_buttons = !pane.lifted && (pane.focused || ui.rect_contains_pointer(pane.card));
        let handle = self.header_drag_handle(ui, header, pane);
        let cy = header.center().y + 1.0;
        let title_color = theme.text.gamma_multiply(0.85).lerp_to_gamma(theme.text_bright, pane.focus);

        // Buttons, laid out right to left: 28px buttons like the tab bar's +, with smaller (~12px)
        // glyphs so the header stays quiet. Mobile mode makes them finger-sized.
        let bx = header.right() - m.first_button;
        let bx = self.header_buttons(ui, painter, pane, theme, &m, cy, bx, show_buttons);
        let bx = self.header_mic_button(ui, painter, pane, theme, &m, cy, bx, show_buttons);

        self.header_title_text(ui, painter, header, pane, &handle, title_color, bx - 4.0, m.font);
        if pressed_in(ui, header) {
            self.pending.push(Action::FocusPane(pane.id));
        }
    }

    /// The header is the handle for dragging the pane: onto another pane, or to the tabs
    /// (see `pane_drag`). It is registered before the buttons, so they stay on top and
    /// keep their clicks. A tab's only pane can still be dragged to another tab.
    fn header_drag_handle(&mut self, ui: &Ui, header: Rect, pane: &PaneView) -> Response {
        let id = pane.id;
        let handle = ui.interact(header, Id::new(("pane-drag", id)), Sense::click_and_drag());
        if pane.multi || (self.tabs.len() > 1 && !self.tabs.home_shown()) {
            if handle.hovered() && !handle.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
            // A finger holding the header to read its title doesn't pick the pane up as it
            // slides (see `header_title_text`).
            if handle.drag_started_by(PointerButton::Primary)
                && !self.anim.title_scroll.held(id)
                && let Some(at) = ui.input(|i| i.pointer.press_origin()).or(handle.interact_pointer_pos())
            {
                self.start_pane_drag(id, at, pane.target);
            }
        }
        handle
    }

    /// The close (or pin) / zoom / split buttons, right to left from `bx`. Returns where the
    /// next button would go.
    #[allow(clippy::too_many_arguments)]
    fn header_buttons(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        pane: &PaneView,
        theme: &Theme,
        m: &HeaderMetrics,
        cy: f32,
        mut bx: f32,
        show_buttons: bool,
    ) -> f32 {
        let id = pane.id;
        let zoomed = self.cur_tab().is_some_and(|t| t.zoomed);
        let pinned = self.is_sticky(id);
        // Holding Shift turns the × into a pin: the pane follows the user to every tab. On
        // the pinned pane that slot is the pin (click to unpin, back to the ×), and Shift
        // brings the × back to close it. On Android, Ctrl armed with the keyboard button (no
        // Shift to hold there) does the same for the focused pane, and the tap uses it up.
        let armed = pane.focused && self.chrome.keyboard_button.ctrl_armed;
        let shift = ui.input(|i| i.modifiers.shift) || armed;
        // The pinned pane's pin shows even when its other buttons are hidden.
        let shown = if show_buttons {
            4
        } else if pinned {
            1
        } else {
            0
        };
        if shown > 0 {
            let close: (&str, Action, Action, &IconFn<'_>) = match (pinned, shift) {
                (true, false) => ("Unpin from other tabs  (Shift: close)", Action::ToggleSticky(0), Action::ToggleSticky(id), &icons::icon_pin),
                (false, true) => ("Pin to every tab", Action::ToggleSticky(0), Action::ToggleSticky(id), &icons::icon_pin),
                _ => ("Close  (Shift: pin to every tab)", Action::ClosePane(0), Action::ClosePane(id), &icons::icon_close),
            };
            // (label, the shortcut's action for the focused pane, this button's action, icon)
            let buttons: [(&str, Action, Action, &IconFn<'_>); 4] = [
                close,
                ("Zoom", Action::ToggleZoom, Action::ToggleZoomPane(id), &|p, r, c| icons::icon_zoom(p, r, c, zoomed)),
                ("Split down", Action::Split(Axis::Vertical), Action::SplitPane(id, Axis::Vertical), &|p, r, c| {
                    icons::icon_split(p, r, c, Axis::Vertical)
                }),
                ("Split right", Action::Split(Axis::Horizontal), Action::SplitPane(id, Axis::Horizontal), &|p, r, c| {
                    icons::icon_split(p, r, c, Axis::Horizontal)
                }),
            ];
            for (i, (label, shortcut, action, draw)) in buttons.into_iter().enumerate().take(shown) {
                let tip = match keymap::shortcut_label(&self.bindings, shortcut) {
                    Some(keys) => format!("{label}  ({keys})"),
                    None => label.to_string(),
                };
                let tip = tip.as_str();
                let r = Rect::from_center_size(Pos2::new(bx, cy), Vec2::splat(m.button));
                bx -= m.step;
                // Keyed by slot, so the × turning into a pin keeps its hover.
                // The pin stands out a little: it's a state, not just a button.
                let normal = if i == 0 && pinned && !shift { theme.text_bright.gamma_multiply(0.85) } else { theme.text_dim };
                if IconButton::new(r, Id::new(("pane-btn", id, i)), normal, theme.text_bright)
                    .icon_rect(r.shrink(m.inset))
                    .hover(HoverShape::Rounded(8), HOVER)
                    .tooltip(tip)
                    .show(ui, painter, draw)
                {
                    if i == 0 && armed {
                        self.chrome.keyboard_button.ctrl_armed = false;
                    }
                    self.pending.push(action);
                }
            }
        }
        bx
    }

    /// The mic button at `bx`, when there is one to show. Returns where the next button
    /// would go.
    #[allow(clippy::too_many_arguments)]
    fn header_mic_button(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        pane: &PaneView,
        theme: &Theme,
        m: &HeaderMetrics,
        cy: f32,
        mut bx: f32,
        show_buttons: bool,
    ) -> f32 {
        let id = pane.id;
        // The mic button, for a pane running ssh: on hover like the others, but always while
        // the mic is shared, so it's never on without showing it.
        if let Some(mic) = self.mic_state(id).filter(|&m| show_buttons || m != MicState::Off) {
            let host = self.mic_host(id).unwrap_or_default();
            let label = match mic {
                MicState::Off => format!("Share microphone with {host}"),
                MicState::Shared => format!("Stop sharing microphone with {host}"),
                MicState::Live => format!("Stop sharing microphone with {host} (recording)"),
            };
            let tip = match keymap::shortcut_label(&self.bindings, Action::ToggleMic(0)) {
                Some(keys) if pane.focused => format!("{label}  ({keys})"),
                _ => label,
            };
            let (normal, hover) = match mic {
                MicState::Live => (ERROR, ERROR),
                MicState::Shared => (theme.text_bright, theme.text_bright),
                MicState::Off => (theme.text_dim, theme.text_bright),
            };
            let r = Rect::from_center_size(Pos2::new(bx, cy), Vec2::splat(m.button));
            bx -= m.step;
            if IconButton::new(r, Id::new(("pane-mic", id)), normal, hover)
                .icon_rect(r.shrink(m.inset))
                .hover(HoverShape::Rounded(8), HOVER)
                .tooltip(&tip)
                .show(ui, painter, |p: &Painter, r: Rect, c: Color32| icons::icon_mic(p, r, c, mic != MicState::Off))
            {
                self.pending.push(Action::ToggleMic(id));
            }
        }
        bx
    }

    /// The process glyph and the title, faded out before `right`: rolling over when an
    /// agent's title changes, or scrolled while `handle` is held.
    #[allow(clippy::too_many_arguments)]
    fn header_title_text(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        header: Rect,
        pane: &PaneView,
        handle: &Response,
        title_color: Color32,
        right: f32,
        font: f32,
    ) {
        let id = pane.id;
        // Borrowed from the pane, so read here, once the buttons are done changing things.
        let mut rolls = std::mem::take(&mut self.anim.title_rolls);
        let mut scroll = std::mem::take(&mut self.anim.title_scroll);
        let (title, process) = self.pane_label(id);
        let (mark, text) = icons::title_mark(process, &title);
        icons::header_glyph(painter, header_glyph_rect(header), process, mark, title_color);
        // An agent's title rolls over when it changes (its spinner mark, above, doesn't).
        let roll = if self.is_agent_pane(id) {
            let now = ui.input(|i| i.time);
            let roll = rolls.show(id, now, text, glide::animations(ui.ctx()));
            if roll.moving(now) {
                ui.ctx().request_repaint();
            }
            roll.frame(now)
        } else {
            rolls.forget(id);
            None
        };
        // A long title scrolls sideways while the header is held, to be read whole: a finger
        // held still (`ui::hold`; once held, the header doesn't drag the pane, above), or the
        // secondary button held on desktop. One that fits ignores the hold.
        let now = ui.input(|i| i.time);
        let overflow = || header_title_width(painter, text, title_color, font) - (right - title_left(header));
        let secondary = handle.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_down(PointerButton::Secondary));
        if (crate::ui::hold::held_still(handle) || handle.long_touched() || secondary) && !scroll.held(id) && overflow() > 0.5 {
            scroll.hold(id, now);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            scroll.release();
        }
        // The held title is the current one, whole; a roll under way carries on underneath
        // and shows again on release if it hasn't finished.
        let offset = if scroll.held(id) { scroll.offset(id, now, overflow(), glide::animations(ui.ctx())) } else { None };
        match (offset, roll) {
            (Some(offset), _) => {
                ui.ctx().request_repaint();
                header_title_scrolled(painter, header, text, title_color, right, font, offset);
            }
            (None, Some(frame)) => header_title_rolling(painter, header, frame, title_color, right, font),
            (None, None) => header_title(painter, header, text, title_color, right, font),
        }
        // The connect handoff draws the same label on its card as it lands here: a copy it
        // keeps, made only while it plays.
        if self.anim.handoff.is_some() && self.frame.focused_card.as_ref().is_some_and(|f| pane.focused && f.rect == pane.target) {
            let (process, title) = (process.to_string(), title.into_owned());
            self.capture_handoff_label(header, process, title, title_color, right, font);
        }
        self.anim.title_rolls = rolls;
        self.anim.title_scroll = scroll;
    }

    /// Keeps a copy of the header's label on the focused card, for the connect handoff.
    fn capture_handoff_label(&mut self, header: Rect, process: String, title: String, color: Color32, right: f32, font: f32) {
        let label = HeaderLabel { process, title, color, right_inset: header.right() - right, font };
        if let Some(f) = self.frame.focused_card.as_mut() {
            f.label = Some(label);
        }
    }
}

/// Process glyph and title at the left of a pane header, the title fading out before `right`.
pub(in crate::app) fn header_label(painter: &Painter, header: Rect, process: &str, title: &str, color: Color32, right: f32, font: f32) {
    let (mark, title) = icons::title_mark(process, title);
    icons::header_glyph(painter, header_glyph_rect(header), process, mark, color);
    header_title(painter, header, title, color, right, font);
}

/// Where a pane header's process glyph goes (the connect card puts the dog there).
pub(in crate::app) fn header_glyph_rect(header: Rect) -> Rect {
    Rect::from_center_size(Pos2::new(header.left() + 20.0, header.center().y + 1.0), Vec2::splat(13.0))
}

/// Where a pane header's title starts, after the glyph.
fn title_left(header: Rect) -> f32 {
    header_glyph_rect(header).right() + 8.0
}

/// How wide a pane header's title is, whole.
fn header_title_width(painter: &Painter, title: &str, color: Color32, font: f32) -> f32 {
    painter.layout_no_wrap(title.to_owned(), paint::bold(font), color).size().x
}

/// A pane header's title, after the glyph, faded out before `right`.
pub(in crate::app) fn header_title(painter: &Painter, header: Rect, title: &str, color: Color32, right: f32, font: f32) {
    let glyph = header_glyph_rect(header);
    let text_left = title_left(header);
    if right > text_left {
        paint::faded_text(painter, Pos2::new(text_left, glyph.center().y), title, paint::bold(font), color, right - text_left, 24.0);
    }
}

/// A pane header's title scrolled `offset` points to the left while the header is held (see
/// `animation/title_scroll.rs`): cut off at the glyph, and still faded out before `right`
/// until its end comes into view.
fn header_title_scrolled(painter: &Painter, header: Rect, title: &str, color: Color32, right: f32, font: f32, offset: f32) {
    let left = title_left(header);
    if right <= left {
        return;
    }
    let clip = Rect::from_x_y_ranges(left..=right, header.y_range()).intersect(painter.clip_rect());
    let y = header_glyph_rect(header).center().y;
    paint::faded_text(&painter.with_clip_rect(clip), Pos2::new(left - offset, y), title, paint::bold(font), color, right - left + offset, 24.0);
}

/// A pane header's title mid-roll (see [`RollFrame`]): the words that stay, then the new
/// ones rising in and the old ones rising out after them, all faded out before `right`.
fn header_title_rolling(painter: &Painter, header: Rect, frame: RollFrame<'_>, color: Color32, right: f32, font: f32) {
    let glyph = header_glyph_rect(header);
    let left = glyph.right() + 8.0;
    let (font, y) = (paint::bold(font), glyph.center().y);
    let mut x = 0.0;
    if !frame.still.is_empty() {
        paint::faded_text(painter, Pos2::new(left, y), frame.still, font.clone(), color, right - left, 24.0);
        let galley = painter.layout_no_wrap(frame.still.to_owned(), font.clone(), color);
        x = galley.rows.first().and_then(|r| r.row.glyphs.last()).map_or(0.0, |g| g.pos.x + g.advance_width);
    }
    for layer in std::iter::once(frame.arriving).chain(frame.leaving) {
        let max = right - left - x;
        if max > 0.0 && !layer.text.is_empty() {
            let at = Pos2::new(left + x, y + layer.dy);
            paint::faded_text(painter, at, layer.text, font.clone(), color.gamma_multiply(layer.alpha), max, 24.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, TabBar};

    #[test]
    fn metrics_follow_the_tab_bar() {
        let mut cfg = Config::default();
        assert_eq!(HeaderMetrics::for_config(&cfg), HeaderMetrics::new(false));
        assert_eq!(HeaderMetrics::for_config(&cfg).height, 34.0);
        cfg.tab_bar = TabBar::Sidebar;
        let m = HeaderMetrics::for_config(&cfg);
        assert_eq!(m, HeaderMetrics::new(true));
        assert_eq!((m.height, m.button), (44.0, 36.0));
        assert_eq!(crate::app::header_height(true), 44.0);
        assert_eq!(crate::app::header_height(false), 34.0);
    }
}
