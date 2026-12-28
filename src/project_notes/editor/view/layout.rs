//! Laying the lines out: each becomes a [`LineView`], stacked down one centred column. [`layout`] is
//! the way in; what can be asked of the [`Layout`] it makes is in `places`.

use std::ops::Range;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Painter, Pos2, Rect};

use crate::project_notes::editor::model::fold::{self, Folds};
use crate::project_notes::editor::model::reveal::Reveal;
use crate::project_notes::editor::model::{self, LineKind};
use crate::project_notes::editor::view::highlight::Highlights;
use crate::project_notes::editor::view::line::LineView;
use crate::project_notes::editor::view::sizes::*;
use crate::project_notes::editor::view::table;
use crate::project_notes::editor::view::text::{Look, ascent, build, end_x, font, format, look, lower, measure, seat};
use crate::ui::theme::Theme;

/// What [`layout`] depends on besides the text: when it is equal, the last layout stands.
#[derive(Clone, PartialEq)]
pub struct LayoutKey {
    pub edits: u64,
    pub reveal: Reveal,
    /// What is folded ([`Folds::rev`]).
    pub folds: u64,
    pub width: u32,
    pub ppp: u32,
    /// The theme's colours a layout bakes in: the text's, and the palette the code's
    /// syntax colours come from.
    pub colors: [Color32; 10],
    /// The zoom's bits (`f32::to_bits`).
    pub zoom: u32,
    /// Whether shell blocks have a Run button.
    pub can_run: bool,
}

/// All the lines, laid out.
pub struct Layout {
    pub lines: Vec<LineView>,
    /// The column's left edge in the pane.
    pub left: f32,
    /// Everything's height, with the room below.
    pub height: f32,
    /// The backgrounds of the code blocks.
    pub blocks: Vec<Rect>,
    /// The lines of each block's code (not its fences), by block: empty for a block with none.
    pub block_code: Vec<Range<usize>>,
    /// What each block's Run button runs, by block: `None` for one that has no such button.
    pub block_run: Vec<Option<String>>,
    /// The zoom it was laid out at (1.0: the normal size); every size in it is scaled by it.
    pub zoom: f32,
    /// The column's width.
    pub width: f32,
}

/// Lay out `lines` for a pane `pane_w` wide.
#[allow(clippy::too_many_arguments)]
pub fn layout(
    p: &Painter,
    lines: &[String],
    kinds: &[LineKind],
    reveal: &Reveal,
    folds: &Folds,
    t: &Theme,
    pane_w: f32,
    zoom: f32,
    hl: &mut Highlights,
    can_run: bool,
) -> Layout {
    let side = if pane_w < NARROW { SIDE_NARROW } else { SIDE };
    let width = (pane_w - 2.0 * side).clamp(MIN_COL, MAX_COL * zoom);
    let levels = model::list_levels(lines, kinds);
    let mut stack = Stack {
        p,
        lines,
        kinds,
        reveal,
        folds,
        t,
        zoom,
        left: ((pane_w - width) / 2.0).max(0.0),
        width,
        // By the wider margin, so that it only grows with the pane (see `NARROW`).
        least: (pane_w - 2.0 * SIDE).clamp(MIN_COL, MAX_COL * zoom),
        can_run,
        folded_away: folds.hidden(lines, kinds),
        step: level_step(p, kinds, &levels, width, zoom),
        levels,
        views: Vec::with_capacity(lines.len()),
        blocks: Vec::new(),
        block_code: Vec::new(),
        block_run: Vec::new(),
        y: TOP_PAD * zoom,
        below: 0.0,
    };
    let mut i = 0;
    while i < lines.len() {
        if stack.folded_away[i] {
            stack.push_hidden(i);
        } else if kinds[i].is_code_block() {
            let span = model::block(kinds, i);
            i = span.end;
            stack.push_code_block(span, hl);
            continue;
        } else if kinds[i].is_table() {
            let span = model::block(kinds, i);
            i = span.end;
            stack.push_table(span);
            continue;
        } else {
            stack.push_line(i);
        }
        i += 1;
    }
    hl.end_layout();
    let Stack { views, left, blocks, block_code, block_run, y, below, .. } = stack;
    Layout { lines: views, left, height: y + below + BOTTOM_PAD * zoom, blocks, block_code, block_run, zoom, width }
}

/// A layout being made: the lines so far, stacked from the top down.
struct Stack<'a> {
    p: &'a Painter,
    lines: &'a [String],
    kinds: &'a [LineKind],
    reveal: &'a Reveal,
    folds: &'a Folds,
    t: &'a Theme,
    zoom: f32,
    /// The column's left edge in the pane, and its width.
    left: f32,
    width: f32,
    /// The column's width with the wide margin, by which the buttons are placed.
    least: f32,
    can_run: bool,
    /// By line: whether it is folded away, and how deep in its list it is.
    folded_away: Vec<bool>,
    levels: Vec<usize>,
    /// How far in each list level is.
    step: f32,
    views: Vec<LineView>,
    /// The code blocks so far (see [`Layout`]).
    blocks: Vec<Rect>,
    block_code: Vec<Range<usize>>,
    block_run: Vec<Option<String>>,
    /// Where the next line goes, and the space still owed above it by the last code block or table.
    y: f32,
    below: f32,
}

impl Stack<'_> {
    /// Line `n` with nothing laid out yet.
    fn blank(&self, n: usize) -> LineView {
        let l = look(self.kinds[n], self.t, self.zoom);
        LineView {
            kind: self.kinds[n],
            raw: false,
            hidden: false,
            top: self.y,
            height: 0.0,
            x: 0.0,
            galley: None,
            table: None,
            lead: None,
            lead_yields: false,
            level: self.levels[n],
            step: self.step,
            space: 0.0,
            fold: None,
            dots: None,
            spans: Vec::new(),
            marker: 0,
            len: self.lines[n].chars().count(),
            codes: Vec::new(),
            links: Vec::new(),
            pitch: l.lh,
            seat: seat(self.p, &l),
            zoom: self.zoom,
        }
    }

    /// A line that is folded away: it takes no room.
    fn push_hidden(&mut self, n: usize) {
        self.views.push(LineView { hidden: true, ..self.blank(n) });
    }

    /// The code block of the lines `span`, its fences included.
    fn push_code_block(&mut self, span: Range<usize>, hl: &mut Highlights) {
        let (kinds, lines, t, zoom) = (self.kinds, self.lines, self.t, self.zoom);
        let open = self.reveal.lines.contains(&span.start);
        // The block's syntax colours, by the language after its opening fence.
        let code: Vec<usize> = span.clone().filter(|&n| kinds[n] == LineKind::Code).collect();
        let lang = lines[span.start].trim_start().trim_start_matches(['`', '~']).split_whitespace().next().unwrap_or("");
        let code_text: Vec<String> = code.iter().map(|&n| lines[n].clone()).collect();
        let colors = hl.colors(self.p.ctx(), lang, &code_text, t);
        // No Run where the two buttons don't fit side by side.
        let fits = self.least >= (RUN_WIDTH + BUTTON_GAP + COPY_SIZE + 2.0 * COPY_INSET) * zoom;
        // Room for Run goes by the language alone, never by whether the code can be followed
        // just now: typing must not move the block. (A prompt line is code in every shell's.)
        let shell = self.can_run && fits && model::runnable(lang, &["$ true".to_owned()]).is_some();
        // (What runs has the fence's own indentation off; what is drawn keeps it.)
        let run = model::runnable(lang, &model::without_fence_indent(&lines[span.start], &code_text)).filter(|_| shell);
        // The room the first two rows leave the buttons, or a row of their own above the code
        // where that would leave the code too little.
        let run_room = if shell { RUN_WIDTH + BUTTON_GAP } else { 0.0 };
        let room = (COPY_SIZE + 2.0 * COPY_INSET - CODE_PAD + COPY_CLEAR + run_room) * zoom;
        let own_row = !code.is_empty() && self.least - 2.0 * CODE_PAD * zoom - room < CODE_BESIDE * zoom;
        self.y += self.below + CODE_GAP * zoom;
        let block_top = self.y;
        if own_row {
            self.y += (COPY_INSET + COPY_SIZE + COPY_CLEAR) * zoom;
        }
        for n in span.clone() {
            if self.folded_away[n] {
                self.push_hidden(n);
                continue;
            }
            let l = look(kinds[n], t, zoom);
            let mut v = LineView { raw: open, x: text_x(self.p, kinds[n], 0.0, zoom), height: l.lh, ..self.blank(n) };
            let line_colors = colors.as_ref().and_then(|c| code.binary_search(&n).ok().and_then(|k| c.get(k)));
            // The block's first two rows clear the buttons in its corner.
            let beside = !own_row && n - span.start < 2 && !code.is_empty();
            let room = if beside { room } else { 0.0 };
            let b = build(kinds[n], &lines[n], 0..0, &l, t, self.width - 2.0 * CODE_PAD * zoom - room, line_colors);
            if !b.job.is_empty() {
                let g = self.p.layout_job(b.job);
                // A closed fence keeps its row, blank, so opening the block moves nothing.
                v.height = g.size().y.max(l.lh);
                v.galley = (open || kinds[n] == LineKind::Code).then_some(g);
            }
            self.y += v.height;
            self.views.push(v);
        }
        self.blocks.push(Rect::from_min_max(Pos2::new(0.0, block_top), Pos2::new(self.width, self.y)));
        self.block_run.push(run);
        self.block_code.push(code.first().map_or(span.start..span.start, |&a| a..code[code.len() - 1] + 1));
        self.below = CODE_GAP * zoom;
    }

    /// The table of the lines `span` (folds hide it whole or not at all): its source, in the code's
    /// font, while the caret is in it.
    fn push_table(&mut self, span: Range<usize>) {
        let (p, t, zoom) = (self.p, self.t, self.zoom);
        self.y += self.below + CODE_GAP * zoom;
        self.below = CODE_GAP * zoom;
        if self.reveal.tables.contains(&span.start) {
            let l = look(LineKind::Code, t, zoom);
            for n in span {
                let g = p.layout_job(build(LineKind::Code, &self.lines[n], 0..0, &l, t, self.width, None).job);
                let v = LineView { raw: true, height: g.size().y.max(l.lh), galley: Some(g), pitch: l.lh, seat: seat(p, &l), ..self.blank(n) };
                self.y += v.height;
                self.views.push(v);
            }
            return;
        }
        for (n, line) in span.clone().zip(table::lay_out(p, &self.lines[span], t, self.width, zoom)) {
            let v = LineView { height: line.height, table: Some(line), ..self.blank(n) };
            self.y += v.height;
            self.views.push(v);
        }
    }

    /// Any line but code's or a table's.
    fn push_line(&mut self, i: usize) {
        let (p, t, zoom) = (self.p, self.t, self.zoom);
        let (kind, text) = (self.kinds[i], &self.lines[i]);
        let l = look(kind, t, zoom);
        let heading = matches!(kind, LineKind::Heading(_));
        let x = text_x(p, kind, self.step * self.levels[i] as f32, zoom);
        let shows = self.reveal.marker(i, kind);
        let raw = kind == LineKind::Rule && shows;
        let revealed = if raw { 0..text.chars().count() } else { self.reveal.inline(i) };
        let b = build(kind, text, revealed, &l, t, (self.width - x).max(MIN_WRAP), None);
        let space = if kind.is_list() { LIST_SPACE * zoom } else { 0.0 };
        self.y += self.below + self.space_above(i) + space;
        self.below = 0.0;
        let mut v = LineView { raw, x, height: l.lh, space, spans: b.spans, marker: b.marker, codes: b.codes, links: b.links, ..self.blank(i) };
        let has_marker = heading || kind.is_list() || kind == LineKind::Quote;
        if has_marker && v.marker > 0 && (shows || heading && v.marker == v.len) {
            let marker: String = text.chars().take(v.marker).collect();
            v.lead = Some(lead_galley(p, &marker, &l, t, self.left + x - LEAD_MARGIN * zoom));
        }
        if !b.job.is_empty() {
            let mut g = p.layout_job(b.job);
            if !v.codes.is_empty() {
                let drop = ascent(p, font(&l, false, false)) - ascent(p, font(&l, false, true));
                lower(&mut g, &v.codes, drop);
            }
            v.height = g.size().y.max(l.lh);
            v.galley = Some(g);
        }
        if (heading || kind.is_list()) && fold::foldable(self.lines, self.kinds, i) {
            self.add_fold(&mut v, i, &l);
        }
        self.y += v.height + space;
        self.views.push(v);
    }

    /// The space a heading has above it; none above any other line.
    fn space_above(&self, i: usize) -> f32 {
        let heading = |n: usize| matches!(self.kinds[n], LineKind::Heading(_));
        // A heading a blank line after another has that line for its space.
        let after_heading = i >= 2 && self.kinds[i - 1] == LineKind::Blank && heading(i - 2);
        if heading(i) && i > 0 && !after_heading { HEADING_ABOVE * self.zoom } else { 0.0 }
    }

    /// Line `i`, laid out as `v` in the look `l`, can fold: whether it is folded, whether its marker
    /// makes way for the arrow, and the dots after it.
    fn add_fold(&self, v: &mut LineView, i: usize, l: &Look) {
        let folded = self.folds.is_folded(i);
        v.fold = Some(folded);
        let caret_in_marker = self.reveal.first_marker && i == self.reveal.lines.start;
        let room = v.lead_left().is_none_or(|x| self.left + x >= (ARROW_GAP + ARROW) * self.zoom);
        // A line that is only its marker has nothing else to show.
        v.lead_yields = matches!(v.kind, LineKind::Heading(_)) && !room && !caret_in_marker && v.marker < v.len;
        if !folded {
            return;
        }
        // In the text's row height, so they sit on its baseline.
        let dots = |l: &Look| {
            let format = format(l, font(l, false, false), self.t.text_dim, false);
            self.p.layout_job(LayoutJob::single_section("…".to_owned(), format))
        };
        // Smaller when a full row, zoomed in, leaves less than their width of margin.
        let room = self.left + self.width - EDGE * 2.0 - v.x - v.galley.as_ref().map_or(0.0, |g| end_x(g));
        let g = dots(l);
        let fit = room / g.size().x;
        v.dots = Some(if fit < 1.0 { dots(&Look { size: l.size * fit.max(0.1), ..*l }) } else { g });
    }
}

/// How far in each list level is: [`LEVEL`], or less when the note's deepest items, zoomed in or in a
/// narrow pane, would have no room left for their text.
fn level_step(p: &Painter, kinds: &[LineKind], levels: &[usize], width: f32, zoom: f32) -> f32 {
    let room = (TEXT_ROOM.0 * BODY_FONT * zoom).min(TEXT_ROOM.1 * width);
    let nested = levels.iter().zip(kinds).filter(|(level, _)| **level > 0);
    nested.fold(LEVEL * zoom, |step, (level, kind)| {
        // (Most lines need no measuring.)
        if step * *level as f32 + (LIST_PAD + 2.0 * BODY_FONT) * zoom + room < width && !matches!(kind, LineKind::Ordered { .. }) {
            return step;
        }
        step.min(((width - room - text_x(p, *kind, 0.0, zoom)) / *level as f32).max(0.0))
    })
}

/// Where the text of a `kind` line `level` deep in its list starts, from the column's left.
/// The same whether or not its marker shows.
fn text_x(p: &Painter, kind: LineKind, base: f32, zoom: f32) -> f32 {
    let width = |s: &str| measure(p, FontId::proportional(BODY_FONT * zoom), s);
    match kind {
        LineKind::Bullet { .. } => base + LIST_PAD * zoom + width("- "),
        LineKind::Ordered { n, .. } => base + LIST_PAD * zoom + width(&format!("{n}. ")),
        LineKind::Task { .. } => base + (TASK_PAD + BOX + TASK_GAP) * zoom + width(" "),
        LineKind::Quote => QUOTE_INDENT * BODY_FONT * zoom,
        LineKind::Code | LineKind::Fence => CODE_PAD * zoom,
        LineKind::Blank | LineKind::Paragraph | LineKind::Heading(_) | LineKind::Rule => 0.0,
        LineKind::TableHead | LineKind::TableRule | LineKind::TableRow => 0.0,
    }
}

/// A shown marker in its line's font, unwrapped; its font is scaled down when it is wider
/// than `room`.
fn lead_galley(p: &Painter, marker: &str, l: &Look, t: &Theme, room: f32) -> Arc<Galley> {
    let lay = |size: f32| {
        let font = font(&Look { size, ..*l }, false, false);
        p.layout_job(LayoutJob::single_section(marker.to_owned(), format(l, font, t.text_dim, false)))
    };
    let g = lay(l.size);
    let width = end_x(&g);
    if width > room { lay(l.size * room.max(1.0) / width) } else { g }
}
