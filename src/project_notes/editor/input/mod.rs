//! What the user does to the note, besides typing text (`editing`): `keyboard` (which keys the editor
//! takes, and the caret moves), `mouse` (a frame's pointer: placing the caret, dragging, ticking and
//! folding; start here), `links` (opening them) and `touch` (selecting by a held finger, runs of clicks, and when the edit
//! menu is asked for).

mod keyboard;
pub mod links;
pub mod mouse;
pub mod touch;
