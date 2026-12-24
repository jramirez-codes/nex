//! Drawing the lines, with the sizes of Obsidian's live preview. Each line's text becomes a galley
//! in its look, its syntax hidden but where the caret shows it (an open code block or table and a
//! rule's source are shown raw), stacked down one centred column. A shown marker hangs left of the
//! text, so showing syntax never moves where text starts.
//!
//! Start with `layout` (the lines stacked into a [`Layout`]). It is made of `line` (one line laid
//! out), `table` (a table's lines, laid out cell by cell) and `text` (a line's text as a galley), in
//! the `sizes`. `places` answers where a char is in it, what is at a point and how the caret moves
//! by rows; `paint` draws it. `highlight` has the code blocks' syntax colours and `buttons` their
//! Run and Copy buttons.

pub mod buttons;
pub mod highlight;
mod layout;
mod line;
mod paint;
mod places;
mod sizes;
mod table;
mod text;

pub use layout::{Layout, LayoutKey, layout};
pub use paint::{Arrows, paint};
pub use places::Hit;
#[cfg(test)]
pub use sizes::heading_weight;
