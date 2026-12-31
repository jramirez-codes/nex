//! Drawing the panes of the current tab: cards, terminals, file explorers, search.
//!
//! An idle window costs nothing here: a terminal's shapes are rebuilt only when its
//! [`FrameKey`](crate::render::FrameKey) changes, the lists a frame needs are kept between
//! frames ([`DrawBuffers`]), and the next frame is scheduled for the cursor's blink only
//! while something is blinking.
//!
//! - `frame.rs`: one frame of the pane area, the order things are painted in, closing panes.
//! - `cut.rs`: keeping the tabs' panes out from under a pinned card on the move.
//! - `pane.rs`: what every pane kind shares, and the panes that aren't terminals.
//! - `terminal.rs`: a terminal pane, its search field and scrollback badge.
//! - `header.rs`: a pane's header (its title and buttons).
//! - `metrics.rs`: cell sizes and the fonts in use.
//!
//! Start with `frame.rs`.

use std::collections::HashMap;

use egui::Rect;

use crate::app::animation::pane_motion::DrawnCard;
use crate::app::workspace::draw::metrics::MetricsKey;
use crate::app::workspace::layout::Divider;
use crate::pane::PaneId;
use crate::render::CellMetrics;
use crate::render::cursor::CursorCell;
use crate::render::glyphs::GlyphCache;
use crate::render::moved::Moved;

mod cut;
mod frame;
pub(in crate::app) mod header;
pub(in crate::app) mod metrics;
mod pane;
mod terminal;
#[cfg(test)]
mod tests;

pub(in crate::app) use crate::app::workspace::draw::header::{TitleStyle, header_glyph_rect, header_label, header_title};
pub(super) use crate::app::workspace::draw::pane::pane_painter;

pub(in crate::app) const PANE_RADIUS: u8 = 12;

/// One pane being drawn this frame.
pub(super) struct PaneView {
    pub(super) id: PaneId,
    /// The whole card, header included, where it is drawn (mid-animation, maybe not yet
    /// where the layout puts it).
    pub(super) card: Rect,
    /// Where the layout puts the card: terminals are sized and hit-tested against this.
    pub(super) target: Rect,
    pub(super) focused: bool,
    /// How focused the pane looks, 0 to 1 (fades when focus moves).
    pub(super) focus: f32,
    /// The tab shows more than one pane (focus is highlighted, the rest dimmed).
    pub(super) multi: bool,
    /// Being dragged by its header: drawn on top, lifted off the page.
    pub(super) lifted: bool,
    /// Opacity (below 1 while fading in).
    alpha: f32,
    /// Drawn over the other panes (shrinking back from a zoom).
    on_top: bool,
    /// A pinned pane easing here from its place in the last tab.
    arriving: bool,
    /// The content scales with the card rather than being clipped by it (zooming).
    scale_content: bool,
}

/// Where this frame put things, and what it measured them with: kept between frames for
/// hit-testing, focus moves and new panes' sizes. Kept by `App` as `frame`.
pub(in crate::app) struct FrameLayout {
    /// Cell metrics for every font size in use this frame, keyed by `f32::to_bits`.
    pub(in crate::app) metrics: HashMap<u32, CellMetrics>,
    /// What `metrics` was last built from: it is rebuilt only when this changes.
    pub(in crate::app) metrics_key: Option<MetricsKey>,
    /// Terminal (content) rects from the current frame, used for mouse hit-testing.
    pub(in crate::app) term_rects: Vec<(PaneId, Rect)>,
    /// What shows of the terminals (pinned ones easing to their place) whose rect in
    /// `term_rects` starts above that: the mouse is over them only there.
    pub(in crate::app) term_views: Vec<(PaneId, Rect)>,
    /// Card rects (including header), used for directional focus.
    pub(in crate::app) card_rects: Vec<(PaneId, Rect)>,
    /// The lists drawing the panes fills each frame, kept for their allocations.
    pub(in crate::app) draw_bufs: DrawBuffers,
    /// Where the layout put the focused pane's card this frame, and how it looked (the
    /// connect handoff lands there).
    pub(in crate::app) focused_card: Option<crate::app::animation::handoff::FocusedCard>,
    /// The tab (by uid) drawn last frame, to tell when another comes on screen.
    pub(in crate::app) drawn_tab: Option<u64>,
    /// Its cards as they were drawn: a pinned one starts from there in the next tab.
    pub(in crate::app) drawn_cards: Vec<DrawnCard>,
    /// Area available for panes in the current window (used to size new terminals).
    pub(in crate::app) content_area: Rect,
    /// Where each character's bitmap is in egui's font atlas (shared by all panes).
    pub(in crate::app) glyphs: GlyphCache,
    /// Each terminal's cursor cell from its last rebuild of shapes: the cursor is drawn from
    /// it every frame, over the cached shapes (which leave the cell out).
    pub(in crate::app) cursors: HashMap<PaneId, Option<CursorCell>>,
    /// The buffers of panes drawn moved last frame (gliding, zooming, dragged), so moving
    /// them again writes into the same allocations.
    pub(in crate::app) moved: HashMap<PaneId, Moved>,
    /// A moved pane's shapes on their way to the painter, kept for its allocation.
    moved_shapes: Vec<egui::Shape>,
}

impl Default for FrameLayout {
    fn default() -> Self {
        FrameLayout {
            metrics: HashMap::new(),
            metrics_key: None,
            term_rects: Vec::new(),
            term_views: Vec::new(),
            card_rects: Vec::new(),
            draw_bufs: Default::default(),
            focused_card: None,
            drawn_tab: None,
            drawn_cards: Vec::new(),
            content_area: Rect::NOTHING,
            glyphs: GlyphCache::default(),
            cursors: HashMap::new(),
            moved: HashMap::new(),
            moved_shapes: Vec::new(),
        }
    }
}

/// The lists `panes_area` fills each frame. They stay on `App` between frames, like
/// `term_rects`, so a frame reuses their allocations instead of making new ones.
#[derive(Default)]
pub(in crate::app) struct DrawBuffers {
    /// Where the layout puts each pane of the shown tab.
    rects: Vec<(PaneId, Rect)>,
    dividers: Vec<Divider>,
    /// The panes to draw, in paint order, apart from those in `lifted`.
    views: Vec<PaneView>,
    /// The dragged card, drawn over the others.
    lifted: Vec<PaneView>,
}

impl DrawBuffers {
    fn clear(&mut self) {
        self.rects.clear();
        self.dividers.clear();
        self.views.clear();
        self.lifted.clear();
    }
}
