//! Press and hold a row to read what's cut off: while the finger stays down, each of its
//! lines too long for its room scrolls along, marquee-style, to its end and back again
//! (pausing at each end), from a third of a second into the hold (`ui::motion::hold`), and lifting
//! the finger snaps it back to the faded, cut-off line. The hold never opens the agent, and the list doesn't scroll under it. A
//! right click does the same on a desktop, until the next press or the pointer leaves.
//! Lines that fit don't move. With animations off a held line shows its end, still.
//!
//! The state is here ([`Reveal`]) with the scrolling's timing ([`offset`], shared with pane headers' titles
//! from `ui::motion::glide`); the painters
//! (`paint`) draw each line [`offset`] along.

use crate::agents::AgentsPane;
use crate::agents::model::AgentKey;

/// What's held: a row, by its agent's key (a team's top row, or one of its members).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agents::view) enum Held {
    Row(AgentKey),
}

/// A press and hold under way (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::agents::view) struct Reveal {
    pub(in crate::agents::view) held: Held,
    /// When it started.
    pub(in crate::agents::view) since: f64,
    /// Held by a finger (it lasts until it lifts), or a right click's (until the next press,
    /// or the pointer leaving it).
    pub(in crate::agents::view) touch: bool,
    /// How far along its lines were drawn last frame (the most of them), in points: 0 while
    /// they all fit.
    pub(in crate::agents::view) shifted: f32,
    /// Whether what it holds was drawn this frame (and, a right click's, under the pointer):
    /// once it isn't, it's over.
    pub(in crate::agents::view) drawn: bool,
}

impl Reveal {
    pub(in crate::agents::view) fn new(held: Held, since: f64, touch: bool) -> Reveal {
        Reveal { held, since, touch, shifted: 0.0, drawn: false }
    }

    /// Whether it's over as a frame begins: a finger's once no button is `down` any more, a
    /// right click's at the next press (`pressed`). (Either is also over once what it holds
    /// isn't drawn, and a right click's once the pointer is off it: see `drawn`.)
    pub(in crate::agents::view) fn ended(&self, down: bool, pressed: bool) -> bool {
        if self.touch { !down } else { pressed }
    }
}

/// How far along to draw a line `overflow` points too long for its room, `held` seconds into
/// a hold: the marquee timing pane headers' titles share (see [`marquee`](crate::ui::motion::glide::marquee)).
pub(in crate::agents::view) use crate::ui::motion::glide::marquee as offset;

impl AgentsPane {
    /// A press and hold (or right click) on `hit`, what's `held`, starts its reveal. Returns
    /// how long it has been held at `now`, while it is. `hovered`: the pointer is on it.
    pub(in crate::agents::view) fn hold(&mut self, hit: Option<&egui::Response>, hovered: bool, held: Held, now: f64) -> Option<f64> {
        if let Some(h) = hit {
            // A finger's or the mouse's hold starts once: `pressed_and_held` lasts many frames,
            // and egui's own long press (which it also counts as a right click) comes later.
            // Either lasts until it lets go. A right click starts over.
            if crate::ui::motion::hold::pressed_and_held(h) || h.long_touched() {
                if self.view.reveal.is_none_or(|r| r.held != held || !r.touch) {
                    self.view.reveal = Some(Reveal::new(held, now, true));
                }
            } else if h.secondary_clicked() {
                self.view.reveal = Some(Reveal::new(held, now, false));
            }
        }
        let r = self.view.reveal.as_mut().filter(|r| r.held == held)?;
        // A finger holds it wherever it goes; a right click's lasts while the pointer's on it.
        r.drawn |= r.touch || hovered;
        Some(now - r.since)
    }

    /// How far along the lines of what's `held` were drawn (see [`Reveal::shifted`]).
    pub(in crate::agents::view) fn shifted(&mut self, held: Held, shifted: f32) {
        if let Some(r) = self.view.reveal.as_mut().filter(|r| r.held == held) {
            r.shifted = shifted;
        }
    }
}
