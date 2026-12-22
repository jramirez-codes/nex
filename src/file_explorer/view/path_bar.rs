//! The path bar: Back / Forward / Up, the breadcrumbs (or the location field), the select
//! toggle and the list | grid control.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, Vec2};

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::input::Command;
use crate::file_explorer::view::{Frame, glass};
use crate::platform::SHORTCUTS;
use crate::ui::theme::{HAIRLINE, white_alpha};
use crate::ui::widgets::{IconButton, Segmented};
use crate::ui::{icons, surfaces::paint};

/// The corner radius of what lights up behind a button or a breadcrumb.
const RADIUS: f32 = 6.0;

/// A path-bar button.
struct NavButton {
    /// Salts its widget id.
    id: &'static str,
    /// Its tooltip.
    tip: String,
    /// Whether it can be clicked.
    enabled: bool,
    /// What a click does.
    cmd: Command,
    /// Draws its icon.
    icon: fn(&Painter, Rect, Color32),
}

/// `(label, folder)` for each breadcrumb of `dir`: the root (or `~` for the home folder and
/// everything under it), then each folder down to `dir`.
fn crumbs(dir: &Path, home: Option<&Path>) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut chain: Vec<&Path> = dir.ancestors().collect();
    chain.reverse();
    for a in chain {
        if home == Some(a) && a.parent().is_some() {
            out.clear();
            out.push(("~".to_string(), a.to_path_buf()));
            continue;
        }
        let label = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| a.display().to_string());
        out.push((label, a.to_path_buf()));
    }
    out
}

impl FileExplorer {
    /// The top bar: Back / Forward / Up, the breadcrumbs (or the location field), the select
    /// toggle and the list | grid control. Returns the bar's rect and the folder dragged
    /// files would drop into from it (the Up button or a breadcrumb), if any.
    pub(super) fn path_bar(&mut self, f: &mut Frame, rect: Rect) -> (Rect, Option<PathBuf>) {
        let (ui, painter, c, pane) = (f.ui, f.painter, f.c, f.pane);
        let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), f.s.bar));
        let scale = f.s.scale;
        let btn = f.s.bar - 8.0 * scale;
        let icon_rect = |r: Rect| Rect::from_center_size(r.center(), Vec2::splat(r.width().min(26.0 * scale) - 10.0 * scale));
        let hovering = |r: Rect| f.drag.is_some() && f.input.pos.is_some_and(|p| r.contains(p));
        let mut bar_drop = None;

        // Back, Forward and Up. Up is also a drop target for the parent folder.
        let alt = SHORTCUTS.alt_key_name();
        let parent = self.dir.parent().map(Path::to_path_buf);
        let mut x = bar.left() + 1.0;
        let buttons = [
            NavButton {
                id: "files-back",
                tip: format!("Back  ({alt}+Left)"),
                enabled: self.can_go_back(),
                cmd: Command::Back,
                icon: icons::icon_chevron_left,
            },
            NavButton {
                id: "files-forward",
                tip: format!("Forward  ({alt}+Right)"),
                enabled: self.can_go_forward(),
                cmd: Command::Forward,
                icon: icons::icon_chevron_right,
            },
            NavButton {
                id: "files-up",
                tip: "Parent folder  (Backspace)".into(),
                enabled: parent.is_some(),
                cmd: Command::Up,
                icon: icons::icon_chevron_up,
            },
        ];
        for NavButton { id, tip, enabled, cmd, icon } in buttons {
            let r = Rect::from_min_size(Pos2::new(x, bar.center().y - btn / 2.0), Vec2::splat(btn));
            x = r.right() + 1.0;
            let drop_here = cmd == Command::Up && enabled && hovering(r);
            if drop_here {
                bar_drop.clone_from(&parent);
                glass::drop_target(painter, r, RADIUS, f.c.accent);
            }
            if IconButton::new(r, Id::new((id, pane)), c.text_dim, c.text_bright)
                .icon_rect(icon_rect(r))
                .tooltip(&tip)
                .enabled(enabled)
                .show(ui, painter, icon)
            {
                f.commands.push(cmd);
            }
        }

        // View toggle: a two-segment control (list | grid).
        let key = SHORTCUTS.primary_key_name();
        let seg = Segmented::new(Id::new(("files-view", pane)))
            .icon(&icons::icon_list, btn)
            .tooltip(format!("List view  ({key}+G)"))
            .icon(&icons::icon_grid, btn)
            .tooltip(format!("Grid view  ({key}+G)"))
            .icon_size(12.0 * scale);
        let seg_top = bar.center().y - btn / 2.0;
        let track = Rect::from_min_size(Pos2::new(bar.right() - seg.width(), seg_top), Vec2::new(seg.width(), btn));
        let on = usize::from(self.view == View::Grid);
        if seg.show(ui, painter, track, on, &mut self.segment, c).is_some() {
            f.commands.push(Command::ToggleView);
        }

        // Selection-mode toggle (mainly for touch screens; a long press also starts it).
        let sel_r = Rect::from_center_size(Pos2::new(track.left() - 6.0 - btn / 2.0, bar.center().y), Vec2::splat(btn));
        let selecting = self.selecting;
        if IconButton::new(sel_r, Id::new(("files-select", pane)), c.text_dim, c.text_bright)
            .icon_rect(icon_rect(sel_r))
            .tooltip("Select items")
            .active(selecting)
            .show(ui, painter, |p, r, col| icons::icon_check(p, r.shrink(1.0), if selecting { f.c.accent } else { col }, selecting))
        {
            f.commands.push(if selecting { Command::ClearSelection } else { Command::SelectMode });
        }

        let area = Rect::from_min_max(Pos2::new(x + 4.0 * scale, bar.top() + 4.0 * scale), Pos2::new(sel_r.left() - 6.0, bar.bottom() - 4.0 * scale));
        if area.width() > 24.0 {
            let font = FontId::proportional(f.s.font - 0.5);
            if let Some(field) = self.location.as_mut() {
                field.paint(painter, area, font, c);
            } else if let Some(target) = self.breadcrumbs(f, area, font) {
                bar_drop = Some(target);
            }
        }
        painter.line_segment([Pos2::new(rect.left(), bar.bottom()), Pos2::new(rect.right(), bar.bottom())], Stroke::new(1.0_f32, HAIRLINE));
        (bar, bar_drop)
    }

    /// One pill per folder of the path; leading ones fold into "…" when they don't fit.
    /// Clicking one goes there, and dragged files can be dropped on one. Clicking the empty
    /// space after them types a location instead. Returns the crumb dragged files are over.
    fn breadcrumbs(&mut self, f: &mut Frame, area: Rect, font: FontId) -> Option<PathBuf> {
        let (ui, painter, c, pane) = (f.ui, f.painter, f.c, f.pane);
        let k = f.s.scale;
        let (pad, sep) = (7.0 * k, 12.0 * k);
        let home = self.home();
        let all = crumbs(&self.dir, home.as_deref());
        let width = |label: &str| painter.layout_no_wrap(label.to_string(), font.clone(), c.text).size().x + pad * 2.0;
        let widths: Vec<f32> = all.iter().map(|(l, _)| width(l)).collect();
        let ellipsis_w = width("…");

        // Drop leading crumbs until the rest fit; the last one always stays.
        let mut first = 0;
        let total = |first: usize| {
            let shown: f32 = widths[first..].iter().sum::<f32>() + sep * (all.len() - first).saturating_sub(1) as f32;
            if first > 0 { shown + ellipsis_w + sep } else { shown }
        };
        while first + 1 < all.len() && total(first) > area.width() {
            first += 1;
        }
        let mut shown: Vec<(String, PathBuf, f32)> = Vec::new();
        if first > 0 {
            shown.push(("…".into(), all[first - 1].1.clone(), ellipsis_w));
        }
        shown.extend(all.iter().zip(&widths).skip(first).map(|((l, p), w)| (l.clone(), p.clone(), *w)));

        let mut x = area.left();
        let mut go = None;
        let mut drop_target = None;
        let last = shown.len().saturating_sub(1);
        for (i, (label, path, w)) in shown.iter().enumerate() {
            let current = i == last;
            let r = Rect::from_min_size(Pos2::new(x, area.top()), Vec2::new(w.min(area.right() - x), area.height()));
            let resp = ui.interact(r, Id::new(("files-crumb", pane, i)), Sense::click());
            let dropping = !current && f.drag.is_some() && f.input.pos.is_some_and(|p| r.contains(p));
            if dropping {
                glass::drop_target(painter, r, RADIUS, f.c.accent);
                drop_target = Some(path.clone());
            } else if resp.hovered() && !current {
                painter.rect_filled(r, RADIUS, white_alpha(16));
            } else if current {
                paint::glass_pill(painter, r, (r.height() / 2.0).round() as u8);
            }
            let col = if current {
                c.text_bright
            } else if resp.hovered() {
                c.text
            } else {
                c.text_dim
            };
            paint::faded_text(painter, Pos2::new(r.left() + pad, r.center().y), label, font.clone(), col, r.width() - pad * 2.0, 14.0);
            let resp = resp.on_hover_text(self.shown_path(path));
            if resp.clicked() && !current {
                go = Some(path.clone());
            }
            x = r.right();
            if !current {
                painter.text(Pos2::new(x + sep / 2.0, area.center().y), Align2::CENTER_CENTER, "›", font.clone(), c.text_dim.gamma_multiply(0.7));
                x += sep;
            }
        }

        // The rest of the bar: click to type a location.
        let rest = Rect::from_min_max(Pos2::new(x + 2.0, area.top()), area.max);
        if rest.width() > 4.0 {
            let tip = format!("Type a location  ({}+L)", SHORTCUTS.primary_key_name());
            let resp =
                ui.interact(rest, Id::new(("files-location", pane)), Sense::click()).on_hover_cursor(egui::CursorIcon::Text).on_hover_text(tip);
            if resp.clicked() {
                f.commands.push(Command::EditLocation);
            }
        }
        if let Some(dir) = go {
            self.navigate(dir);
        }
        drop_target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumbs_fold_home_into_a_tilde() {
        let names = |dir: &str, home: Option<&str>| -> Vec<String> { crumbs(Path::new(dir), home.map(Path::new)).into_iter().map(|c| c.0).collect() };
        assert_eq!(names("/usr/share/fonts", Some("/home/me")), ["/", "usr", "share", "fonts"]);
        assert_eq!(names("/home/me/code/nex", Some("/home/me")), ["~", "code", "nex"]);
        assert_eq!(names("/home/me", Some("/home/me")), ["~"]);
        assert_eq!(names("/home", Some("/home/me")), ["/", "home"]);
        assert_eq!(crumbs(Path::new("/home/me/code"), Some(Path::new("/home/me")))[1].1, PathBuf::from("/home/me/code"));
    }
}
