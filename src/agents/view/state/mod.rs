//! What the Agents view keeps between frames, and what each piece of it does. Start with
//! `motion_state`, then follow what the view's root uses.
//!
//! - `motion_state`: where every row, header and connector is on its way to, and the
//!   selection's glass.
//! - `notes`: the host notices over the list: swipes, closes, drawing.
//! - `pulse`: the breathing badges' clock and the repaints it asks for.
//! - `reveal`: a press and hold scrolling cut-off lines.
//! - `viewing`: what's on screen, and the teams that opens.

pub(in crate::agents::view) mod motion_state;
pub(in crate::agents::view) mod notes;
pub(in crate::agents::view) mod pulse;
pub(in crate::agents::view) mod reveal;
pub(in crate::agents::view) mod viewing;
