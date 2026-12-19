//! Where things go on the Agents pane, without drawing them: the section headers, each
//! shown row (a closed team shows only its top row), the inset groups of the narrow layout,
//! the hairlines between rows, and the tree connectors (`branch_slots`). Pure geometry, so
//! the tests check it directly.
//!
//! Coordinates are the list's content coordinates: x from 0 at the body's left edge, y from
//! 0 at its top, before scrolling.

use std::collections::HashSet;

use egui::Rect;

use crate::agents::model::AgentKey;
use crate::agents::view::rows::{Row, Rows, Section};

/// Narrower than this, the list is the phone's: iOS inset grouped sections.
pub(super) const NARROW_W: f32 = 520.0;

/// The sizes of one layout, wide (desktop) or narrow (phone). See [`Metrics::for_width`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    /// The phone's inset grouped look.
    pub(super) narrow: bool,
    /// From the body's edge to a row's edge (wide: the highlight's inset; narrow: the
    /// group's).
    pub(super) side: f32,
    /// Inside a row, from its left edge to a top-level avatar.
    pub(super) pad: f32,
    /// How much further in each level of a team's tree sits.
    pub(super) step: f32,
    /// Levels indented before deeper rows line up with the deepest.
    pub(super) cap: usize,
    /// A top row's avatar, and a sub row's.
    pub(super) avatar: f32,
    pub(super) sub_avatar: f32,
    /// From an avatar's right edge to its row's text.
    pub(super) gap: f32,
    /// Row heights: a pipeline's, a standalone agent's, a team member's.
    pub(super) pipeline_h: f32,
    pub(super) agent_h: f32,
    pub(super) sub_h: f32,
    /// Added to a row with pipeline links under it.
    pub(super) links_h: f32,
    /// A section header's height.
    pub(super) section_h: f32,
    /// Font sizes: line 1 (name, age), line 2 (task), line 3 (meta), section headers.
    pub(super) font1: f32,
    pub(super) font2: f32,
    pub(super) font3: f32,
    pub(super) font_section: f32,
}

impl Metrics {
    /// The desktop's, from the mockup: 13 pt rows, 32 pt avatars, 30 pt steps, five levels.
    pub(super) const WIDE: Metrics = Metrics {
        narrow: false,
        side: 10.0,
        pad: 10.0,
        step: 30.0,
        cap: 5,
        avatar: 32.0,
        sub_avatar: 26.0,
        gap: 11.0,
        pipeline_h: 80.0,
        agent_h: 66.0,
        sub_h: 46.0,
        links_h: 28.0,
        section_h: 32.0,
        font1: 13.0,
        font2: 13.0,
        font3: 11.5,
        font_section: 11.0,
    };

    /// The phone's: 15 pt rows, 26 pt steps, three levels, inset groups.
    pub(super) const NARROW: Metrics = Metrics {
        narrow: true,
        side: 16.0,
        pad: 8.0,
        step: 26.0,
        cap: 3,
        avatar: 32.0,
        sub_avatar: 26.0,
        gap: 11.0,
        pipeline_h: 88.0,
        agent_h: 74.0,
        sub_h: 54.0,
        links_h: 30.0,
        section_h: 36.0,
        font1: 15.0,
        font2: 14.0,
        font3: 12.5,
        font_section: 12.0,
    };

    /// [`Metrics::NARROW`] for a body narrower than [`NARROW_W`], else [`Metrics::WIDE`].
    pub(super) fn for_width(width: f32) -> Metrics {
        if width < NARROW_W { Metrics::NARROW } else { Metrics::WIDE }
    }
}

/// One row where it goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    /// The row, by index in [`Rows::rows`].
    pub(super) row: usize,
    /// The whole row: its highlight's rect, and its click target.
    pub(super) rect: Rect,
    /// Its level, capped at [`Metrics::cap`].
    pub(super) level: usize,
    /// Its avatar: [`Metrics::avatar`] square for a top row, [`Metrics::sub_avatar`] for a
    /// member, `pad + level × step` in from the row's left edge, centred on the row's
    /// height without its links.
    pub(super) avatar: Rect,
    /// Where its text starts: the avatar's right edge plus [`Metrics::gap`].
    pub(super) text_x: f32,
    /// The hairline along its top, from this x (its own `text_x`) to the row's right edge
    /// less `pad`; `None` for the first row of a section (wide) or group (narrow).
    pub(super) separator: Option<f32>,
}

/// Where everything goes (see the module docs).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout {
    pub(super) metrics: Metrics,
    /// Each section's header.
    pub(super) headers: Vec<(Section, Rect)>,
    /// The narrow layout's inset groups, one per section (rounded, behind its rows); empty
    /// when wide.
    pub(super) groups: Vec<Rect>,
    /// The rows shown, in reading order: every team's top row, and an open team's members
    /// after it.
    pub(super) rows: Vec<Placed>,
    /// The tree connectors of the open teams ([`branch_slots`]).
    pub(super) slots: Vec<(Rect, bool)>,
    pub(super) content_h: f32,
}

/// How tall `row` is: by its kind, plus [`Metrics::links_h`] when it has links.
pub(super) fn row_height(row: &Row, m: &Metrics) -> f32 {
    let _ = (row, m);
    0.0
}

/// Lay `rows` out `width` wide (the body's width), with the teams in `open` open.
pub(super) fn layout(rows: &Rows, width: f32, open: &HashSet<AgentKey>) -> Layout {
    let _ = (rows, open);
    Layout { metrics: Metrics::for_width(width), headers: Vec::new(), groups: Vec::new(), rows: Vec::new(), slots: Vec::new(), content_h: 0.0 }
}

/// Where the connectors of the open teams in `placed` go: today's rules (a connected row
/// has its own `├` or `└` from the column of its parent's avatar centre to just short of
/// its own avatar; each parent's line comes down that column from under its avatar to its
/// last connected child, through the rows between and around an avatar sitting on it;
/// lines in one column merge), with each row's own height. As
/// [`icons::icon_branch`](crate::ui::icons::icon_branch) slots (`true`: it ends there, an
/// L) and zero-width runs of plain line.
pub(super) fn branch_slots(placed: &[Placed], rows: &Rows, m: &Metrics) -> Vec<(Rect, bool)> {
    let _ = (placed, rows, m);
    Vec::new()
}
