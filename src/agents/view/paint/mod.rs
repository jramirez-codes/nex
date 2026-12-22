//! The leaf painters of the Agents pane, each drawing one thing where `layout` put it. The
//! view's root decides what goes where and in what order; these only paint. Start with
//! `row`, then follow what it calls.
//!
//! - `badge`: a row's avatar and status badge.
//! - `card`: a team's glass card, the glass on what's highlighted, a member's highlight.
//! - `colors`: the status colors, and the section headers.
//! - `connectors`: the tree connectors, as they move, and drawing them.
//! - `lines`: a row's lines of text.
//! - `notices`: the host notices and the empty state.
//! - `row`: a whole row, its Viewing pill and its chevron.
//! - `step_bar`: a pipeline's step bar.
//! - `text`: the words a row shows.
//! - `titles`: the long titles that run on into line 2.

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
pub(in crate::agents::view) use badge::{BADGE_INK, BADGE_RING, badge_at, run_phase};
#[cfg(test)]
pub(in crate::agents::view) use card::{CARD_RADIUS, card_border, glass_fill, member_rect};
pub(in crate::agents::view) use card::{CardLook, GLASS_FAINT, GLASS_FULL, GLASS_PRESSED, card, glass, row_glass};
#[cfg(test)]
pub(in crate::agents::view) use colors::{BLUE, GREEN, ORANGE, PURPLE, RED, section_glyph};
pub(in crate::agents::view) use colors::{badge_color, section_header};
#[cfg(test)]
pub(in crate::agents::view) use connectors::BRANCH_INK;
pub(in crate::agents::view) use connectors::connector_marks;
pub(in crate::agents::view) use notices::{NotesLaid, empty_state, notes_layout, paint_notes};
#[cfg(test)]
pub(in crate::agents::view) use row::RowHits;
pub(in crate::agents::view) use row::{RowLook, row};
#[cfg(test)]
pub(in crate::agents::view) use step_bar::{label_rooms, step_bar};
#[cfg(test)]
pub(in crate::agents::view) use titles::long_titles;
