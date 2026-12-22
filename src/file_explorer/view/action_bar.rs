//! The bottom action bar (status line or job progress, and the selection and clipboard
//! buttons) and the delete confirmation.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Color32, FontId, Id, Key, Painter, PointerButton, Pos2, Rect, RichText, Sense, Ui, Vec2};

use crate::file_explorer::fs::ops::count;
use crate::file_explorer::fs::transfer::{Clip, JobSummary};
use crate::file_explorer::input::Command;
use crate::file_explorer::view::items::sizes;
use crate::file_explorer::view::{Frame, glass};
use crate::file_explorer::{FileExplorer, StatusLine};
use crate::pane::PaneId;
use crate::ui::icons::file_icons::paint_glyph;
use crate::ui::theme::{ACCENT, ERROR, Theme, white_alpha};
use crate::ui::{overlays::sheet, surfaces::paint};

/// What the action bar draws this frame, decided before the listing handles input.
pub(super) struct ActionBar {
    pub(super) rect: Rect,
    status: Option<StatusLine>,
    jobs: Option<JobSummary>,
}

/// How long a finished operation's message stays in the action bar.
pub(in crate::file_explorer) const STATUS_TIME: Duration = Duration::from_secs(4);
/// The action bar's icons (Material Design glyphs from the embedded Nerd Font).
const GLYPH_SELECT_ALL: char = '\u{f0486}';
const GLYPH_COPY: char = '\u{f018f}';
const GLYPH_CUT: char = '\u{f0190}';
const GLYPH_RENAME: char = '\u{f0cb6}';
const GLYPH_DELETE: char = '\u{f0a7a}';
const GLYPH_PASTE: char = '\u{f0192}';
const GLYPH_MOVE: char = '\u{f0252}';
const GLYPH_CLOSE: char = '\u{f0156}';
const GLYPH_DONE: char = '\u{f012c}';

/// The gap between the bar and the pane's edges, the bar's greatest width and its corner
/// radius, at zoom 1.
pub(in crate::file_explorer) const BAR_MARGIN: f32 = 6.0;
pub(in crate::file_explorer) const BAR_MAX_WIDTH: f32 = 640.0;
const BAR_RADIUS: f32 = 12.0;

/// Whether the action bar at `bar`, or the gap between it and the pane's bottom, covers the
/// listing at `pos`: presses, and drops of files dragged inside nex, don't reach the listing
/// there. (Files dropped there from another app go into the current folder.)
pub(in crate::file_explorer) fn bar_covers(bar: Option<Rect>, pos: Pos2) -> bool {
    bar.is_some_and(|r| r.with_max_y(f32::INFINITY).contains(pos))
}

/// Where the progress line goes in the bar `ab`: between its rounded corners, in the strip
/// under the buttons.
fn progress_track(ab: Rect, scale: f32) -> Rect {
    let bottom = ab.bottom() - scale;
    let inset = BAR_RADIUS * scale;
    Rect::from_min_max(Pos2::new(ab.left() + inset, bottom - 2.5 * scale), Pos2::new(ab.right() - inset, bottom))
}

/// How an action-bar button looks.
#[derive(Clone, Copy)]
enum Style {
    Plain,
    Primary,
    Danger,
}

/// The side of each of `n` square action-bar buttons, and the gap between them, so they fit
/// in `room`: `side` and `gap` when there's space, shrinking (the gap first) when there isn't.
fn fit_buttons(room: f32, n: usize, side: f32, gap: f32) -> (f32, f32) {
    if n == 0 {
        return (side, gap);
    }
    let n = n as f32;
    let room = room.max(0.0);
    if n * side + (n - 1.0) * gap <= room {
        return (side, gap);
    }
    let gap = if n * side <= room { (room - n * side) / (n - 1.0).max(1.0) } else { 0.0 };
    (side.min(room / n), gap)
}

impl FileExplorer {
    /// "Permanently delete …?" with Cancel and Delete. Enter confirms; Escape or a tap
    /// outside cancels. Buttons are sized for fingers on touch screens.
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context, pane: PaneId, c: &Theme) {
        let Some(paths) = &self.confirm_delete else { return };
        let s = sizes(self.touch, 1.0);
        let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
        let has_folder = self.delete_has_folder;
        let title = match paths.as_slice() {
            [one] => format!("Permanently delete “{}”?", name(one)),
            many => format!("Permanently delete {}?", count(many.len())),
        };
        let mut body = String::new();
        if paths.len() > 1 {
            for p in paths.iter().take(5) {
                body.push_str(&format!("•  {}\n", name(p)));
            }
            if paths.len() > 5 {
                body.push_str(&format!("…and {} more\n", paths.len() - 5));
            }
            body.push('\n');
        }
        body.push_str(if has_folder {
            "Folders are deleted with everything inside them. Nothing goes to the trash, and this can't be undone."
        } else {
            "Nothing goes to the trash, and this can't be undone."
        });

        let (mut confirm, mut cancel) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let touch = self.touch;
        let modal = sheet::show(ctx, Id::new(("files-delete", pane)), sheet::card_frame(ctx, c), 340.0, None, |ui| {
            ui.label(RichText::new(title).size(s.font + 3.0).strong().color(c.text_bright));
            ui.add_space(8.0);
            ui.label(RichText::new(body).size(s.font).color(c.text));
            ui.add_space(16.0);
            let button = |label: &str, fill: Color32, text: Color32| {
                egui::Button::new(RichText::new(label).size(s.font).color(text))
                    .fill(fill)
                    .corner_radius(s.button / 2.0)
                    .min_size(Vec2::new(if touch { 110.0 } else { 88.0 }, s.button))
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                confirm |= ui.add(button("Delete", ERROR, Color32::WHITE)).clicked();
                ui.add_space(6.0);
                cancel |= ui.add(button("Cancel", Color32::from_white_alpha(18), c.text_bright)).clicked();
            });
        });
        cancel |= modal.backdrop_response.clicked();
        if cancel {
            self.cancel_delete();
        } else if confirm {
            self.confirm_delete(ctx);
        }
    }

    /// Whether the floating action bar shows, and where: it does while selecting, while
    /// something is on the file clipboard or while an operation runs or reports. Sets
    /// `bar_rect` and returns what `action_bar` draws, after the listing.
    pub(super) fn action_bar_area(&mut self, f: &mut Frame, rect: Rect, clip: Option<&Clip>) -> Option<ActionBar> {
        let jobs = self.job_summary();
        let status = self.status.as_ref().filter(|s| s.at.elapsed() < STATUS_TIME).cloned();
        let show = self.selecting || !self.marked.is_empty() || clip.is_some() || status.is_some() || jobs.is_some();
        if jobs.is_none() {
            self.shown_progress = 0.0;
        }
        self.bar_rect = show.then(|| {
            let margin = BAR_MARGIN * f.s.scale;
            let w = (rect.width() - 2.0 * margin).min(BAR_MAX_WIDTH * f.s.scale);
            let top = rect.bottom() - margin - f.s.action_bar;
            Rect::from_min_size(Pos2::new(rect.center().x - w / 2.0, top), Vec2::new(w, f.s.action_bar))
        });
        let ab = self.bar_rect?;
        if let (Some(StatusLine { at, .. }), None) = (&status, &jobs) {
            f.ui.ctx().request_repaint_after(STATUS_TIME.saturating_sub(at.elapsed()));
        }
        Some(ActionBar { rect: ab, status, jobs })
    }

    /// The floating bar, a glass pill over the listing: a status line (or a running job's
    /// progress) plus selection, clipboard and Cancel buttons. The buttons are icons (named by
    /// their tooltips and accessibility labels), laid out from the right; in a narrow pane they
    /// shrink to fit rather than dropping off, and the status line gives up its room first.
    pub(super) fn action_bar(&mut self, f: &mut Frame, bar: &ActionBar, clip: Option<&Clip>) {
        let (ui, painter, c, s) = (f.ui, f.painter, f.c, &f.s);
        let (ab, status, jobs) = (bar.rect, bar.status.as_ref(), bar.jobs.as_ref());
        // Clicks and right-clicks on the bar, or in the gap below it, don't reach the listing.
        let covered = ab.with_max_y(ab.bottom() + BAR_MARGIN * s.scale);
        ui.interact(covered, Id::new(("files-action-bar", f.pane)), Sense::click_and_drag());
        glass::floating(painter, ab, BAR_RADIUS * s.scale, c);
        if let Some(jobs) = jobs {
            self.progress_bar(ui, painter, ab, jobs.fraction, s.scale);
        }
        let selecting = self.selecting || !self.marked.is_empty();
        let mut buttons: Vec<(&str, char, Command, Style)> = Vec::new();
        if selecting {
            buttons.push(("Select all", GLYPH_SELECT_ALL, Command::SelectAll, Style::Plain));
            if !self.marked.is_empty() {
                buttons.push(("Copy", GLYPH_COPY, Command::Copy, Style::Plain));
                buttons.push(("Cut", GLYPH_CUT, Command::Cut, Style::Plain));
                if self.marked.len() == 1 {
                    buttons.push(("Rename", GLYPH_RENAME, Command::Rename, Style::Plain));
                }
                buttons.push(("Delete", GLYPH_DELETE, Command::Delete, Style::Danger));
            }
        }
        if jobs.is_some() {
            buttons.push(("Cancel", GLYPH_CLOSE, Command::CancelJobs, Style::Plain));
        } else if let Some(clip) = clip {
            let (label, glyph) = if clip.cut { ("Move here", GLYPH_MOVE) } else { ("Paste here", GLYPH_PASTE) };
            buttons.push((label, glyph, Command::Paste, Style::Primary));
            if !selecting {
                buttons.push(("Cancel", GLYPH_CLOSE, Command::ClearClipboard, Style::Plain));
            }
        }
        if selecting {
            buttons.push(("Done", GLYPH_DONE, Command::ClearSelection, Style::Plain));
        }

        // Icon buttons, laid out from the right.
        let pad = 4.0 * s.scale;
        let (side, gap) = fit_buttons(ab.width() - 2.0 * pad, buttons.len(), s.button, 2.0 * s.scale);
        let mut x = ab.right() - pad;
        for (k, (label, glyph, cmd, style)) in buttons.iter().enumerate().rev() {
            let r = Rect::from_min_size(Pos2::new(x - side, ab.center().y - side / 2.0), Vec2::splat(side));
            x = r.left() - gap;
            let resp = ui.interact(r, Id::new(("files-action", f.pane, k)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, *label));
            let hot = resp.hovered();
            let fill = match style {
                Style::Primary => Some(f.c.accent.gamma_multiply(if hot { 1.0 } else { 0.8 })),
                Style::Danger => hot.then(|| ERROR.gamma_multiply(0.25)),
                Style::Plain => hot.then(|| Color32::from_white_alpha(26)),
            };
            if let Some(fill) = fill {
                painter.rect_filled(r, (side * 0.3) as u8, fill);
            }
            let col = match style {
                Style::Primary => Color32::WHITE,
                Style::Danger => ERROR,
                Style::Plain if hot => c.text_bright,
                Style::Plain => c.text,
            };
            paint_glyph(painter, r.center(), side * 0.62, *glyph, col);
            if resp.on_hover_text(*label).clicked_by(PointerButton::Primary) {
                f.commands.push(*cmd);
            }
        }

        // Status / progress / summary on the left, in whatever room the buttons leave.
        let font = FontId::proportional(s.font - 0.5);
        let left = ab.left() + 8.0 * s.scale;
        let room = x - left - 6.0 * s.scale;
        if room < 24.0 * s.scale {
            return;
        }
        if let Some(jobs) = jobs {
            let w = painter.layout_no_wrap(jobs.text.clone(), font.clone(), c.text).size().x.min(room);
            paint::faded_text(painter, Pos2::new(left, ab.center().y), &jobs.text, font.clone(), c.text, room, 18.0);
            let rest = room - w - 12.0;
            if rest > 30.0 && !jobs.current.is_empty() {
                paint::faded_text(painter, Pos2::new(left + w + 12.0, ab.center().y), &jobs.current, font, c.text_dim, rest, 18.0);
            }
            return;
        }
        let (text, col) = match (status, clip) {
            (Some(s), _) => (s.text.clone(), if s.is_error { ERROR } else { c.text }),
            _ if !self.marked.is_empty() => (format!("{} selected", count(self.marked.len())), c.text),
            _ if self.selecting => ("Tap items to select".to_string(), c.text_dim),
            (None, Some(clip)) => (format!("{} to {}", count(clip.paths.len()), if clip.cut { "move" } else { "copy" }), c.text_dim),
            _ => (String::new(), c.text_dim),
        };
        paint::faded_text(painter, Pos2::new(left, ab.center().y), &text, font, col, room, 18.0);
    }

    /// A thin accent bar inside the action bar, just above its bottom edge, easing toward
    /// `fraction`.
    fn progress_bar(&mut self, ui: &Ui, painter: &Painter, ab: Rect, fraction: f32, scale: f32) {
        if fraction < self.shown_progress {
            // A new job started from zero: don't animate backwards.
            self.shown_progress = fraction;
        } else {
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            self.shown_progress += (fraction - self.shown_progress) * (dt * 10.0).min(1.0);
        }
        if (fraction - self.shown_progress).abs() > 0.002 {
            ui.ctx().request_repaint();
        }
        let track = progress_track(ab, scale);
        let h = track.height();
        painter.rect_filled(track, h / 2.0, white_alpha(14));
        let fill = Rect::from_min_size(track.min, Vec2::new(track.width() * self.shown_progress, h));
        if fill.width() > 0.5 {
            painter.rect_filled(fill, h / 2.0, ACCENT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_buttons_shrink_to_fit() {
        // Room to spare: full size.
        assert_eq!(fit_buttons(200.0, 4, 26.0, 2.0), (26.0, 2.0));
        // A little short: the gaps close up first.
        let (side, gap) = fit_buttons(106.0, 4, 26.0, 2.0);
        assert_eq!(side, 26.0);
        assert!((gap - 2.0 / 3.0).abs() < 1e-4);
        // Shorter still: the buttons shrink, exactly filling the room.
        assert_eq!(fit_buttons(80.0, 4, 26.0, 2.0), (20.0, 0.0));
        assert_eq!(fit_buttons(-5.0, 3, 26.0, 2.0), (0.0, 0.0));
        assert_eq!(fit_buttons(50.0, 0, 26.0, 2.0), (26.0, 2.0));
    }

    #[test]
    fn the_progress_line_is_clear_of_the_buttons() {
        for (touch, zoom) in [(false, 1.0), (true, 1.0), (false, 0.6), (false, 2.0)] {
            let s = sizes(touch, zoom);
            let ab = Rect::from_min_size(Pos2::new(6.0, 500.0), Vec2::new(400.0, s.action_bar));
            let track = progress_track(ab, s.scale);
            let buttons_end = ab.center().y + s.button / 2.0;
            assert!(ab.contains_rect(track) && track.top() >= buttons_end, "{track:?} under {buttons_end}");
        }
    }
}
