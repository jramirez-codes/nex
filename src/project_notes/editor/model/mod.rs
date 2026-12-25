//! The note as text: what its lines are and mean, and changing them. Nothing here draws or knows
//! the editor; the document is a list of lines, and every function takes what it needs.
//!
//! Start with `kind` (what each line is: a heading, a task, code, …) and `text` (places in the
//! text, and the edits: inserting, deleting, Enter's list continuation, ticking a task). Then
//! `kind::table` (a table's cells), `words` (where words start and end), `inline` (`code`, bold, italic and links as styled spans,
//! and the map from shown chars back to source columns), `links` (where a link's address is, and
//! which open), `reveal` (what raw syntax shows around the caret), `fold` (what folds, and what is
//! folded) and `shell` (what a code block's Run button runs).

pub mod fold;
mod indent;
pub mod inline;
mod kind;
pub mod links;
pub mod marking;
pub mod reveal;
mod shell;
mod text;
mod words;

pub use indent::without_fence_indent;
pub use kind::{LineKind, bare_fence, block, classify, list_levels, marker_len, nesting, opens_block, raw_lines, table};
pub use shell::runnable;
pub use text::{Pos, clamp, delete, enter, insert, join, line_len, lines_of, range_text, toggle_task};
pub use words::{word_at, word_left, word_right};
