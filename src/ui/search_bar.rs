//! The floating search field in the top-right of a pane: the terminal's scrollback search and a
//! note's find.

use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::ui::icons::tile::is_light;
use crate::ui::theme::{ERROR, Theme};

/// The search field's width (less on a narrow card).
const SEARCH_WIDTH: f32 = 300.0;
/// The search field's height.
const SEARCH_HEIGHT: f32 = 30.0;
/// The search field's distance from the card's sides.
const SEARCH_INSET: f32 = 12.0;
/// How far below the content's top the search field sits.
const SEARCH_TOP: f32 = 4.0;
/// The height a pane keeps free for the field, with the same gap under it as over it.
pub const SEARCH_ROOM: f32 = 2.0 * SEARCH_TOP + SEARCH_HEIGHT;
/// The search field's corner radius.
const SEARCH_ROUNDING: u8 = 8;
/// The search field's background on a dark theme.
const SEARCH_FILL: Color32 = Color32::from_rgb(0x2a, 0x27, 0x30);
/// The text size in the search field.
const SEARCH_FONT: f32 = 12.5;
/// How far below the search field its shadow falls.
const SEARCH_SHADOW_DROP: f32 = 2.0;
/// How dark the search field's shadow is (alpha of black).
const SEARCH_SHADOW_ALPHA: u8 = 80;
/// How strong the search field's border is (alpha of white, or of black on a light theme).
const SEARCH_BORDER_ALPHA: u8 = 40;
/// The magnifier's lens: its center, from the field's left edge and above its middle.
const MAGNIFIER_AT: Vec2 = Vec2::new(16.0, -1.0);
/// The radius of the magnifier's lens.
const MAGNIFIER_RADIUS: f32 = 4.5;
/// The width of the magnifier's lines.
const MAGNIFIER_STROKE: f32 = 1.4;
/// Where the magnifier's handle starts and ends, down and right of the lens's center.
const MAGNIFIER_HANDLE: (f32, f32) = (3.2, 6.5);
/// Where the query starts, from the field's left edge (past the magnifier).
const SEARCH_TEXT_LEFT: f32 = 30.0;
/// The gap between the match count and the field's right edge.
const SEARCH_COUNT_RIGHT: f32 = 10.0;
/// The gap between the query and the match count.
const SEARCH_COUNT_GAP: f32 = 8.0;
/// The room kept after a query too long for the field, for its caret.
const SEARCH_TEXT_END: f32 = 3.0;
/// How much the "Search…" placeholder is faded.
const SEARCH_PLACEHOLDER_FADE: f32 = 0.7;
/// The gap between the query's last letter and the caret.
const CARET_GAP: f32 = 1.0;
/// Half the caret's height.
const CARET_HALF_HEIGHT: f32 = 7.0;
/// The caret's width.
const CARET_STROKE: f32 = 1.2;

/// What the search field shows.
pub struct SearchField<'a> {
    /// What is searched for.
    pub query: &'a str,
    /// The current match, counted from 0.
    pub index: Option<usize>,
    /// How many matches there are.
    pub count: usize,
}

/// The field's fill and border: dark, or on a light theme the card's own colour with a dark
/// edge, so that the theme's text reads on it.
fn field_colors(theme: &Theme) -> (Color32, Color32) {
    let card = theme.card.to_opaque();
    if is_light(card) {
        (card, Color32::from_black_alpha(SEARCH_BORDER_ALPHA))
    } else {
        (SEARCH_FILL, Color32::from_white_alpha(SEARCH_BORDER_ALPHA))
    }
}

/// The current match's number out of how many; 0 while none is current.
fn count_label(s: &SearchField) -> String {
    match (s.query.is_empty(), s.index) {
        (true, _) => String::new(),
        (false, index) => format!("{}/{}", index.map_or(0, |i| i + 1), s.count),
    }
}

/// Ghostty-style floating search field in the top-right of the pane.
pub fn search_bar(painter: &Painter, card: Rect, top: f32, s: SearchField, theme: &Theme, caret_on: bool) {
    let w = SEARCH_WIDTH.min(card.width() - 2.0 * SEARCH_INSET);
    let r = Rect::from_min_size(Pos2::new(card.right() - w - SEARCH_INSET, top + SEARCH_TOP), Vec2::new(w, SEARCH_HEIGHT));
    painter.rect_filled(r.translate(Vec2::new(0.0, SEARCH_SHADOW_DROP)), SEARCH_ROUNDING, Color32::from_black_alpha(SEARCH_SHADOW_ALPHA));
    let (fill, border) = field_colors(theme);
    painter.rect_filled(r, SEARCH_ROUNDING, fill);
    painter.rect_stroke(r, SEARCH_ROUNDING, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    // Magnifier icon.
    let c = Pos2::new(r.left(), r.center().y) + MAGNIFIER_AT;
    painter.circle_stroke(c, MAGNIFIER_RADIUS, Stroke::new(MAGNIFIER_STROKE, theme.text_dim));
    let (from, to) = MAGNIFIER_HANDLE;
    painter.line_segment([c + Vec2::splat(from), c + Vec2::splat(to)], Stroke::new(MAGNIFIER_STROKE, theme.text_dim));

    let count = count_label(&s);
    let font = FontId::proportional(SEARCH_FONT);
    let count_galley = painter.layout_no_wrap(count, font.clone(), theme.text_dim);
    let count_x = r.right() - SEARCH_COUNT_RIGHT - count_galley.size().x;
    painter.galley(Pos2::new(count_x, r.center().y - count_galley.size().y / 2.0), count_galley, theme.text_dim);

    let text_rect = Rect::from_min_max(Pos2::new(r.left() + SEARCH_TEXT_LEFT, r.top()), Pos2::new(count_x - SEARCH_COUNT_GAP, r.bottom()));
    let clip = painter.with_clip_rect(text_rect);
    let (text, color) = if s.query.is_empty() {
        ("Search…".to_string(), theme.text_dim.gamma_multiply(SEARCH_PLACEHOLDER_FADE))
    } else {
        (s.query.to_string(), if s.count == 0 { ERROR } else { theme.text })
    };
    let galley = painter.layout_no_wrap(text, font, color);
    // Keep the end of long queries visible.
    let tx = text_rect.left().min(text_rect.right() - galley.size().x - SEARCH_TEXT_END);
    let caret_x = if s.query.is_empty() { text_rect.left() } else { tx + galley.size().x + CARET_GAP };
    clip.galley(Pos2::new(tx, r.center().y - galley.size().y / 2.0), galley, color);
    if caret_on {
        let (top, bottom) = (r.center().y - CARET_HALF_HEIGHT, r.center().y + CARET_HALF_HEIGHT);
        clip.line_segment([Pos2::new(caret_x, top), Pos2::new(caret_x, bottom)], Stroke::new(CARET_STROKE, theme.text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn the_field_is_dark_on_a_dark_theme_and_the_cards_colour_on_a_light_one() {
        let mut config = Config::default();
        let dark = Theme::from_config(&config);
        assert_eq!(field_colors(&dark), (SEARCH_FILL, Color32::from_white_alpha(SEARCH_BORDER_ALPHA)));
        config.background = Color32::from_rgb(0xfa, 0xf8, 0xf2);
        let light = Theme::from_config(&config);
        assert_eq!(field_colors(&light), (light.card.to_opaque(), Color32::from_black_alpha(SEARCH_BORDER_ALPHA)));
    }

    #[test]
    fn the_count_reads_none_current_as_zero_of_all() {
        let label = |index, count| count_label(&SearchField { query: "a", index, count });
        assert_eq!((label(None, 0), label(None, 3), label(Some(1), 3)), ("0/0".into(), "0/3".into(), "2/3".into()));
    }
}
