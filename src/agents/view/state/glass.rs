//! The selection's glass between frames: where it goes, how it glides there ([`Glass`]),
//! and the jump it is held on until the jumped-to agent's pane is there ([`Jump`]).

use egui::{Rect, Vec2};

use crate::agents::AgentsPane;
use crate::agents::model::AgentKey;
use crate::agents::motion;
use crate::agents::view::paint;
use crate::agents::view::state::motion_state::Motion;
use crate::ui::motion::glide::{Lerp, ease_in_out};

/// A row jumped to its agent, while the selection's glass is held on it (see
/// [`ViewState::jumping`](crate::agents::view::state::ViewState)).
#[derive(Clone, Copy, Debug)]
pub(in crate::agents) struct Jump {
    /// The row jumped to.
    pub(in crate::agents) to: AgentKey,
    /// The focused pane's row when it jumped.
    pub(in crate::agents::view) from: Option<AgentKey>,
    /// The focus has been somewhere other than `from` since.
    pub(in crate::agents::view) left: bool,
    /// The Agents pane has been drawn without the focus since.
    pub(in crate::agents::view) away: bool,
}

/// The selection's glass between frames. It's drawn on its card's rect as the card is
/// drawn that frame (so it opens and closes with the card, on the same motion), blended from
/// where it was when the selection moved there, over [`motion::MOVE`]: the glide is only
/// between cards.
pub(in crate::agents::view) struct Glass {
    /// The row it's on.
    pub(in crate::agents::view) key: AgentKey,
    /// Where it was (in the list, unscrolled) and how round, when it set off for `key`.
    pub(in crate::agents::view) from: (Rect, f32),
    /// When it set off; minus infinity when it's simply there.
    pub(in crate::agents::view) start: f64,
    /// Where it was drawn last, and where it was heading.
    pub(in crate::agents::view) drawn: (Rect, f32),
    pub(in crate::agents::view) target: Rect,
}

impl Glass {
    /// How far it is from `from` to its card, 0 to 1, eased.
    pub(in crate::agents::view) fn t(&self, now: f64) -> f32 {
        ease_in_out(((now - self.start) / motion::GLASS_GLIDE).clamp(0.0, 1.0) as f32)
    }
}

impl AgentsPane {
    /// Where the selection's glass goes this frame (on screen) and how round: on the row held
    /// down, else the one [`AgentsPane::glass_key`] says; on its own row, as round as its card,
    /// if it's a team's top row, else inset round the member's row. `None` with no such row.
    pub(in crate::agents::view) fn glass_target(&self, motion: &Motion, origin: Vec2, now: f64) -> Option<(AgentKey, Rect, f32)> {
        let key = self.glass_key()?;
        let item = motion.rows.get(&key)?;
        let placed = item.data.placed();
        let r = placed.rect.translate(origin + Vec2::new(0.0, item.y(now) - placed.rect.top()));
        let top = item.data.rows.teams[item.data.row().team].key == key;
        let (r, radius) = paint::row_glass(r, top, placed.last);
        Some((key, r, radius))
    }

    /// Whether the jump the glass is held on is over, this frame: its row is gone (or
    /// going); an agent's pane has the focus, its own or another's than the one it jumped
    /// from; the focus came back to the one it jumped from; or the Agents pane is back,
    /// drawn again after a pass without it (a tab of its own, hidden) or focused again after
    /// a frame without the focus. Then the glass goes back to the focused pane's agent.
    pub(in crate::agents::view) fn end_jump(&mut self, focus: Option<AgentKey>, focused: bool, pass: u64, motion: &Motion) {
        let hidden = self.view.painted.is_some_and(|p| pass > p + 1);
        self.view.painted = Some(pass);
        let Some(j) = self.view.jumping.as_mut() else { return };
        let gone = motion.rows.get(&j.to).is_none_or(|item| item.leaving);
        let landed = focus.is_some_and(|k| k == j.to || Some(k) != j.from);
        let back = j.left && focus.is_some() && focus == j.from;
        let returned = hidden || (j.away && focused);
        if gone || landed || back || returned {
            self.view.jumping = None;
            return;
        }
        j.left |= focus != j.from;
        j.away |= !focused;
    }

    /// The row the selection's glass is on: the agent held down, else the keyboard's highlight,
    /// else the one jumped to until an agent's pane takes the focus, else the focused pane's.
    pub(in crate::agents::view) fn glass_key(&self) -> Option<AgentKey> {
        self.view.pressed.or_else(|| self.highlighted()).or(self.view.jumping.map(|j| j.to)).or(self.view.focus)
    }

    /// The selection's glass on `target` (its row's key, its rect as drawn this frame in
    /// the list, unscrolled, and how round): exactly there while it stays on that row, so it
    /// moves with its row; blended to it from where it was when the selection
    /// moved there; there at once when nothing was selected. Returns where it is now.
    pub(in crate::agents::view) fn glide_glass(&mut self, target: Option<(AgentKey, Rect, f32)>, now: f64, animate: bool) -> Option<(Rect, f32)> {
        let Some((key, r, radius)) = target else {
            // Nothing to glide to: it stays where it was, fading out (see `paint_list`).
            return self.view.glass.as_ref().map(|g| g.drawn);
        };
        let g = self.view.glass.get_or_insert(Glass { key, from: (r, radius), start: f64::NEG_INFINITY, drawn: (r, radius), target: r });
        if g.key != key {
            *g = Glass { key, from: g.drawn, start: if animate { now } else { f64::NEG_INFINITY }, drawn: g.drawn, target: r };
        }
        let t = g.t(now);
        g.drawn = (Rect::lerp(g.from.0, r, t), f32::lerp(g.from.1, radius, t));
        g.target = r;
        Some(g.drawn)
    }

    /// Where the selection's glass is heading, in the list (unscrolled), for tests.
    #[cfg(test)]
    pub(in crate::agents) fn glass_heading(&self) -> Option<Rect> {
        self.view.glass.as_ref().map(|g| g.target)
    }
}
