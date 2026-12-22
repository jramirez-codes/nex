//! The status colors, what takes its color from them (a badge's kind, a section's glyph),
//! and a section's header.

use egui::{Color32, Painter, Pos2, Rect, Vec2};

use crate::agents::model::Status;
use crate::agents::view::layout::Metrics;
use crate::agents::view::rows::{Badge, Section};
use crate::ui::theme::Theme;
use crate::ui::{icons, surfaces::paint};

/// The status colors, from the mockup (Apple's dark-mode system colors).
pub(in crate::agents::view) const ORANGE: Color32 = Color32::from_rgb(0xff, 0x9f, 0x0a);
pub(in crate::agents::view) const GREEN: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);
pub(in crate::agents::view) const PURPLE: Color32 = Color32::from_rgb(0xbf, 0x5a, 0xf2);
pub(in crate::agents::view) const BLUE: Color32 = Color32::from_rgb(0x64, 0xd2, 0xff);
pub(in crate::agents::view) const RED: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);

/// A badge's color: its dot's, its step segment's, its link dot's, its header count's.
pub(in crate::agents::view) fn badge_color(b: Badge) -> Color32 {
    match b {
        Badge::Working => GREEN,
        Badge::NeedsYou => ORANGE,
        Badge::InReview => PURPLE,
        Badge::Done => BLUE,
        Badge::Failed => RED,
        Badge::Queued | Badge::Idle => Color32::from_rgba_unmultiplied(235, 235, 245, 102),
    }
}

/// A section's header: its glyph in its color, then its title, bold and grey, as large as a
/// card's name, left-aligned with the cards' content (wide) or the group's inset (narrow).
/// Returns the glyph's rect.
pub(in crate::agents::view) fn section_header(p: &Painter, r: Rect, section: Section, m: &Metrics, c: &Theme) -> Rect {
    let x = if m.narrow { r.left() + 16.0 } else { r.left() + m.pad };
    let title = p.layout_no_wrap(section.title().into(), paint::bold(m.font_section), c.text_dim);
    let baseline = r.bottom() - 9.0;
    let size = (m.font_section + 4.0).round();
    let icon = Rect::from_min_size(Pos2::new(x, baseline - title.size().y / 2.0 - size / 2.0), Vec2::splat(size));
    let (glyph, color) = section_glyph(section);
    icons::icon_section(p, icon, color, glyph);
    p.galley(Pos2::new(icon.right() + 6.0, baseline - title.size().y), title, c.text_dim);
    icon
}

/// A section's glyph and its color: its status's (a pipeline tile's for Pipelines).
pub(in crate::agents::view) fn section_glyph(section: Section) -> (icons::SectionGlyph, Color32) {
    use icons::SectionGlyph as G;
    match section {
        Section::Pipelines => (G::Pipelines, crate::ui::icons::tile::tile_color(icons::PIPELINE_PROCESS)),
        Section::Status(Status::NeedsYou) => (G::NeedsYou, badge_color(Badge::NeedsYou)),
        Section::Status(Status::Working) => (G::Working, badge_color(Badge::Working)),
        Section::Status(Status::Done) => (G::Done, badge_color(Badge::Done)),
        Section::Status(Status::Idle) => (G::Idle, badge_color(Badge::Idle)),
    }
}
