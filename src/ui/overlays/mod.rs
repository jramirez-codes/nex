//! What floats above the panes: dialogs, menus and messages.
//!
//! - `sheet`: a dialog's glass card. Start here; `alert` is the ready-made one.
//! - `alert`: `Alert`, a question or progress with an icon, text and buttons.
//! - `dropdown`: a list of choices opened from a button.
//! - `edit_menu`: the Cut / Copy / Paste bar over a selection.
//! - `callout`: a small tappable bubble pointing at something.
//! - `notice`: `Notices`, status cards that stay while they apply, or until dismissed.
//! - `toast`: `Toast`, a line of text that leaves by itself.

pub mod alert;
pub mod callout;
pub mod dropdown;
pub mod edit_menu;
pub mod notice;
pub mod painted;
pub mod sheet;
#[cfg(test)]
mod test_support;
pub mod toast;
