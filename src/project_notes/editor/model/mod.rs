//! The note as text: what its lines are and mean, and changing them. Nothing here draws or knows
//! the editor; the document is a list of lines, and every function takes what it needs.
//!
//! Start with `kind` (what each line is: a heading, a task, code, …) and `text` (places in the
//! text, and the edits: inserting, deleting, Enter's list continuation, ticking a task). Then
//! `words` (where words start and end), `inline` (`code`, bold, italic and links as styled spans,
//! and the map from shown chars back to source columns), `links` (where a link's address is, and
//! which open), `reveal` (what raw syntax shows around
//! the caret) and `fold` (what folds, and what is folded).

pub mod fold;
pub mod inline;
mod kind;
pub mod links;
pub mod marking;
pub mod reveal;
mod text;
mod words;

pub use kind::{LineKind, block, classify, list_levels, marker_len, nesting, raw_lines};
pub use text::{Pos, clamp, delete, enter, insert, join, line_len, lines_of, range_text, toggle_task};
pub use words::{word_at, word_left, word_right};
