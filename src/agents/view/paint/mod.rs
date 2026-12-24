//! The leaf painters of the Agents pane, and what they are worked out from. The view's root
//! decides what goes where and in what order. Start with `row`, then follow what it calls.
//!
//! These paint, each one thing where `layout` put it:
//!
//! - `badge`: a row's avatar and status badge, a liquid blob on an agent whose pipeline run works.
//! - `card`: a team's glass card, the glass on what's highlighted, a member's highlight.
//! - `colors`: the status colors, and the section headers.
//! - `lines`: a row's lines of text.
//! - `notices`: the host notices and the empty state.
//! - `row`: a whole row, its Viewing pill and its chevron.
//! - `step_bar`: a pipeline's step bar.
//!
//! These support them:
//!
//! - `connectors`: works out where the tree connectors go as their rows move; its
//!   `connector_marks` then draws them.
//! - `text`: the words a row shows, as strings.
//! - `titles`: measures which titles run on into line 2, and keeps the answer between frames.

mod badge;
mod card;
mod colors;
pub(in crate::agents::view) mod connectors;
mod lines;
mod notices;
mod row;
mod step_bar;
pub(in crate::agents::view) mod text;
pub(in crate::agents::view) mod titles;

#[cfg(test)]
pub(in crate::agents::view) use badge::{BADGE_INK, BADGE_RING, POINTS, badge_at, outline, run_phase};
#[cfg(test)]
pub(in crate::agents::view) use card::{CARD_RADIUS, card_border, glass_fill, member_rect};
pub(in crate::agents::view) use card::{CardLook, GLASS_FAINT, GLASS_FULL, GLASS_PRESSED, card, glass, row_glass};
#[cfg(test)]
pub(in crate::agents::view) use colors::{BLUE, section_glyph};
pub(in crate::agents::view) use colors::{GREEN, ORANGE, PURPLE, RED, badge_color, section_header};
#[cfg(test)]
pub(in crate::agents::view) use connectors::BRANCH_INK;
pub(in crate::agents::view) use connectors::connector_marks;
pub(in crate::agents::view) use notices::{NotesLaid, empty_state, notes_layout, paint_notes};
pub(in crate::agents::view) use row::{RowHits, RowLook, row};
#[cfg(test)]
pub(in crate::agents::view) use step_bar::{label_rooms, step_bar};
#[cfg(test)]
pub(in crate::agents::view) use titles::long_titles;
