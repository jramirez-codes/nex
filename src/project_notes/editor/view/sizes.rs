//! Every size, weight and opacity the lines are drawn with, those of Obsidian's live preview. In
//! points at zoom 1, multiplied by the zoom where they are used, unless it says "at any zoom".

/// The column's widest, in points.
pub(super) const MAX_COL: f32 = 700.0;
/// The column's narrowest: a pane too small for it cuts it off. The same at any zoom.
pub(super) const MIN_COL: f32 = 40.0;
/// Space either side of the column, and in a pane narrower than [`NARROW`]. All three are the
/// same at any zoom.
pub(super) const SIDE: f32 = 32.0;
pub(super) const SIDE_NARROW: f32 = 24.0;
pub(super) const NARROW: f32 = 420.0;
/// Space above the first line (at zoom 1).
pub(super) const TOP_PAD: f32 = 8.0;
/// Space below the last line, so it can scroll clear of the pane's edge (at zoom 1).
pub(super) const BOTTOM_PAD: f32 = 48.0;

/// The body's font size.
pub(super) const BODY_FONT: f32 = 16.0;
/// A body line's height, as a multiple of the font.
pub(super) const BODY_LINE: f32 = 1.5;
/// A heading's font size as a multiple of the body font, H1 to H6.
pub(super) const HEADING_SCALE: [f32; 6] = [1.618, 1.462, 1.318, 1.188, 1.076, 1.0];
/// A heading's weight, H1 to H6 (the bold face is drawn for 600 and up).
pub(super) const HEADING_WEIGHT: [u16; 6] = [700, 600, 600, 600, 600, 600];
/// The lightest weight drawn in the bold face.
pub(super) const BOLD_FROM: u16 = 600;
/// A heading's line height, as a multiple of its own font size, H1 to H6.
pub(super) const HEADING_LINE: [f32; 6] = [1.2, 1.2, 1.3, 1.4, 1.5, 1.5];
/// Space above a heading (but the note's first line, and one a blank line after another
/// heading).
pub(super) const HEADING_ABOVE: f32 = 16.0;
/// A list level's indent, where there is room for it.
pub(super) const LEVEL: f32 = 36.0;
/// What a list leaves for the text of its deepest item: this many of the body's font size, but no
/// more than this share of the column.
pub(super) const TEXT_ROOM: (f32, f32) = (5.0, 0.4);
/// A list line's padding before its marker.
pub(super) const LIST_PAD: f32 = 12.0;
/// Space above and below each list line.
pub(super) const LIST_SPACE: f32 = 1.2;
/// A bullet's diameter, as a multiple of the body font.
pub(super) const BULLET: f32 = 0.3;
/// How much wider in radius a folded item's halo is than its bullet, and its opacity.
pub(super) const HALO: f32 = 4.0;
pub(super) const HALO_ALPHA: f32 = 0.1;
/// An indent guide's width.
pub(super) const GUIDE_WIDTH: f32 = 1.0;
/// Where an indent guide is, from its level's left edge.
pub(super) const GUIDE_X: f32 = 13.6;
/// An indent guide's opacity, of the text's colour.
pub(super) const GUIDE_ALPHA: f32 = 0.12;
/// A task's checkbox side.
pub(super) const BOX: f32 = 16.0;
/// A checkbox's corner radius.
pub(super) const BOX_RADIUS: f32 = 4.0;
/// An unchecked box's outline.
pub(super) const BOX_STROKE: f32 = 1.0;
/// How far around a checkbox a click still takes it, at any zoom.
pub(super) const BOX_SLOP: f32 = 3.0;
/// Space left of a task's box, past its level's edge, and between the box and the text.
pub(super) const TASK_PAD: f32 = 13.6;
pub(super) const TASK_GAP: f32 = 4.0;
/// The fold arrow's side.
pub(super) const ARROW: f32 = 10.0;
/// Where a heading's fold arrow ends, left of the text; also the arrow's distance from a
/// shown marker.
pub(super) const ARROW_GAP: f32 = 5.0;
/// The fold arrow's stroke, in the 24-unit box its points are in.
pub(super) const ARROW_STROKE: f32 = 4.0;
/// How far past a fold arrow, left and right, a click still takes it.
pub(super) const ARROW_SLOP: (f32, f32) = (6.0, 5.0);
/// Space between a folded line's text and its `…`, and how far past the dots a click takes them.
pub(super) const DOTS_GAP: f32 = 8.0;
pub(super) const DOTS_SLOP: f32 = 3.0;
/// The least space between a fold's arrow or dots and the pane's edge, at any zoom.
pub(super) const EDGE: f32 = 2.0;
/// The room kept between a shown marker and the pane's edge.
pub(super) const LEAD_MARGIN: f32 = 4.0;
/// A struck-through line's (a checked task, `~~x~~`) stroke, at any zoom.
pub(super) const STRIKE: f32 = 1.0;
/// Inline code and code blocks' font, as a multiple of the surrounding font.
pub(super) const CODE_SCALE: f32 = 0.875;
/// The least width a line's text is wrapped at, however deep its indent, at any zoom.
pub(super) const MIN_WRAP: f32 = 20.0;
/// Inline code's corner radius.
pub(super) const INLINE_CODE_RADIUS: f32 = 4.0;
/// Inline code's padding left and right.
pub(super) const INLINE_CODE_PAD: f32 = 2.0;
/// A link's underline: how far below the baseline its top is, and how thick it is.
pub(super) const LINK_UNDERLINE_GAP: f32 = 2.0;
pub(super) const LINK_UNDERLINE: f32 = 1.0;
/// Inline code's background, as a white alpha.
pub(super) const INLINE_CODE_ALPHA: u8 = 14;
/// Inline code's padding above and below its glyphs' box.
pub(super) const INLINE_CODE_PAD_Y: f32 = 1.0;
/// A code block's side padding.
pub(super) const CODE_PAD: f32 = 12.0;
/// Space above and below a code block.
pub(super) const CODE_GAP: f32 = 8.0;
/// A code block's corner radius.
pub(super) const CODE_RADIUS: f32 = 4.0;
/// A code block's background, as a black alpha.
pub(super) const CODE_ALPHA: u8 = 60;
/// The Copy button's side.
pub(super) const COPY_SIZE: f32 = 22.0;
/// The Copy button's distance from the code block's top-right corner.
pub(super) const COPY_INSET: f32 = 6.0;
/// The least space between the Copy button and the code beside it.
pub(super) const COPY_CLEAR: f32 = 4.0;
/// The Run button's width (it is as high as Copy), and its distance left of the Copy button.
pub(super) const RUN_WIDTH: f32 = 52.0;
pub(super) const BUTTON_GAP: f32 = 6.0;
/// The least width of code beside the buttons; narrower, they get a row of their own.
pub(super) const CODE_BESIDE: f32 = 120.0;
/// The fold arrows' alpha on a touch screen, where they are always shown.
pub(super) const ARROW_TOUCH_ALPHA: f32 = 0.45;
/// A table cell's padding left and right, and above and below.
pub(super) const TABLE_PAD: f32 = 8.0;
pub(super) const TABLE_PAD_Y: f32 = 4.0;
/// The weight of a table's header.
pub(super) const TABLE_HEAD_WEIGHT: u16 = 600;
/// A table's column is never narrower than its longest word, up to so many times the body font: a
/// longer one is broken.
pub(super) const TABLE_WORD: f32 = 9.0;
/// Nor, when it has that much text, than this many times the body font.
pub(super) const TABLE_LEAST: f32 = 3.0;
/// The headers' font in a table shown row by row, as a multiple of the body font.
pub(super) const TABLE_LABEL: f32 = 0.8;
/// The opacity of a table's lines; the one under its header is a rule's.
pub(super) const TABLE_LINE_ALPHA: f32 = 0.22;
/// A blockquote's bar width.
pub(super) const QUOTE_BAR: f32 = 2.0;
/// A blockquote's text indent, as a multiple of the body font.
pub(super) const QUOTE_INDENT: f32 = 1.5;
/// A rule's thickness.
pub(super) const RULE_WIDTH: f32 = 1.0;
/// A rule's opacity.
pub(super) const RULE_ALPHA: f32 = 0.5;
/// The check mark's stroke.
pub(super) const CHECK_STROKE: f32 = 1.6;
/// Half the width of the caret's bar, at any zoom.
pub(super) const CARET_HALF: f32 = 0.75;
/// How far a selection that goes on to the next line reaches past the text, at any zoom.
pub(super) const LINE_END_STUB: f32 = 5.0;

/// The weight a heading of level `n` (1 to 6) is drawn in.
#[cfg(test)]
pub fn heading_weight(n: usize) -> u16 {
    HEADING_WEIGHT[n - 1]
}
