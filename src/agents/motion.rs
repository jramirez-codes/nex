//! How the Agents list moves. Each row, section header and team's connectors remembers where
//! it was drawn and eases toward where the layout wants it now ([`Glide`], generic over what
//! it's keyed by, so the view can key rows by agent and headers by section):
//!
//! - one that the list moved glides to its new y (ease in-out, [`MOVE`]);
//! - a new one fades in where it lands ([`FADE`]), a team's members starting under the
//!   team's top row (their `anchor`), so an opening team's rows slide down out of it, and the
//!   rows below glide down with them;
//! - one that goes away fades out where it was, from the data it was last given (the view
//!   keeps whatever it needs to draw it), or, when its team closed, slides back up under the
//!   team's top row as it fades;
//! - a team's chevron turns with it ([`Openness`]);
//! - a link that was followed flashes its pipeline's row ([`flash`]).
//!
//! With animations off everything is in place at once. The first list drawn isn't animated
//! either: it was there already.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::ui::glide::{Tween, ease_in_out, ease_out};

/// A row or header moving to its new place.
pub const MOVE: f64 = 0.3;
/// Appearing or going away.
pub const FADE: f64 = 0.2;
/// A team opening or closing: its chevron turning.
pub const OPEN: f64 = 0.3;
/// A followed link's flash fading out.
pub const FLASH: f64 = 1.1;

/// Where something is headed, as the layout has it now.
pub struct Slot<K, D> {
    pub key: K,
    /// Its top, and its height, in content coordinates.
    pub y: f32,
    pub h: f32,
    /// What it hangs off (a team member's top row): where it starts when it's new, and
    /// where it goes when it leaves because that closed.
    pub anchor: Option<K>,
    /// What's needed to draw it, kept while it fades out.
    pub data: D,
}

/// One thing's place and opacity, with the data it was last drawn from.
pub struct Item<K, D> {
    y: Tween<f32>,
    h: Tween<f32>,
    opacity: Tween<f32>,
    anchor: Option<K>,
    /// Going away: it fades out, then is forgotten.
    pub leaving: bool,
    pub data: D,
}

impl<K, D> Item<K, D> {
    pub fn y(&self, now: f64) -> f32 {
        self.y.get(now)
    }

    pub fn h(&self, now: f64) -> f32 {
        self.h.get(now)
    }

    pub fn opacity(&self, now: f64) -> f32 {
        self.opacity.get(now)
    }

    /// Where it is headed.
    #[cfg(test)]
    pub fn target_y(&self) -> f32 {
        self.y.target()
    }

    pub fn busy(&self, now: f64) -> bool {
        self.y.moving(now) || self.h.moving(now) || self.opacity.moving(now)
    }
}

/// Everything of one kind that moves: its [`Item`]s by key.
pub struct Glide<K, D> {
    items: HashMap<K, Item<K, D>>,
    /// Something has been listed: from then on changes animate.
    primed: bool,
}

impl<K, D> Default for Glide<K, D> {
    fn default() -> Self {
        Glide { items: HashMap::new(), primed: false }
    }
}

impl<K: Hash + Eq + Copy, D> Glide<K, D> {
    /// Head for `slots` (everything there is now, with anchors before what hangs off
    /// them); whatever isn't among them leaves. `closed` holds the anchors that closed:
    /// what hung off one slides back under it as it leaves. `animate` false puts it all in
    /// place at once.
    pub fn update(&mut self, now: f64, animate: bool, slots: Vec<Slot<K, D>>, closed: &HashSet<K>) {
        let animate = animate && self.primed;
        self.primed |= !slots.is_empty();
        let mut listed: HashSet<K> = HashSet::with_capacity(slots.len());
        for s in slots {
            listed.insert(s.key);
            if let Some(it) = self.items.get_mut(&s.key) {
                it.leaving = false;
                it.anchor = s.anchor;
                it.data = s.data;
                it.y.set(now, s.y, animate);
                it.h.set(now, s.h, animate);
                it.opacity.set(now, 1.0, animate);
                continue;
            }
            let from = if animate { s.anchor.and_then(|a| self.items.get(&a)).map_or(s.y, |a| a.y.get(now)) } else { s.y };
            let mut it = Item {
                y: Tween::new(from, MOVE, ease_in_out),
                h: Tween::new(s.h, MOVE, ease_in_out),
                opacity: Tween::new(if animate { 0.0 } else { 1.0 }, FADE, ease_out),
                anchor: s.anchor,
                leaving: false,
                data: s.data,
            };
            it.y.set(now, s.y, animate);
            it.opacity.set(now, 1.0, animate);
            self.items.insert(s.key, it);
        }
        let gone: Vec<K> = self.items.keys().filter(|k| !listed.contains(*k)).copied().collect();
        for key in gone {
            if !animate {
                self.items.remove(&key);
                continue;
            }
            // Under its team's top row, if that's what it left for.
            let under =
                self.items[&key].anchor.filter(|a| closed.contains(a)).and_then(|a| self.items.get(&a)).filter(|a| !a.leaving).map(|a| a.y.target());
            let it = self.items.get_mut(&key).expect("listed above");
            it.leaving = true;
            it.opacity.set(now, 0.0, true);
            if let Some(y) = under {
                it.y.set(now, y, true);
            }
        }
    }

    pub fn get(&self, key: &K) -> Option<&Item<K, D>> {
        self.items.get(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &Item<K, D>)> {
        self.items.iter()
    }

    /// Whether nothing is drawn: no item is listed, none still fading out.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Anything still moving or fading.
    pub fn busy(&self, now: f64) -> bool {
        self.items.values().any(|it| it.busy(now))
    }

    /// Forgets what has faded out.
    pub fn forget_gone(&mut self, now: f64) {
        self.items.retain(|_, it| !it.leaving || it.opacity.moving(now));
    }
}

/// How open each team is, 0 (closed) to 1: its chevron's turn. One seen for the first time
/// starts where it is.
pub struct Openness<K> {
    teams: HashMap<K, Tween<f32>>,
}

impl<K> Default for Openness<K> {
    fn default() -> Self {
        Openness { teams: HashMap::new() }
    }
}

impl<K: Hash + Eq + Copy> Openness<K> {
    /// Head for `team` being `open` or not.
    pub fn set(&mut self, now: f64, team: K, open: bool, animate: bool) {
        let to = f32::from(u8::from(open));
        self.teams.entry(team).or_insert_with(|| Tween::new(to, OPEN, ease_in_out)).set(now, to, animate);
    }

    /// How open `team` is now.
    pub fn get(&self, now: f64, team: &K) -> f32 {
        self.teams.get(team).map_or(0.0, |t| t.get(now))
    }

    /// Forgets the teams that aren't among `teams`.
    pub fn keep(&mut self, teams: &HashSet<K>) {
        self.teams.retain(|k, _| teams.contains(k));
    }

    pub fn busy(&self, now: f64) -> bool {
        self.teams.values().any(|t| t.moving(now))
    }
}

/// How strong a followed link's flash is, 1 as it starts to 0 after [`FLASH`] seconds,
/// `now` being `since` seconds after it started.
pub fn flash(since: f64, now: f64) -> f32 {
    (1.0 - (now - since) / FLASH).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(key: u8, y: f32, anchor: Option<u8>) -> Slot<u8, ()> {
        Slot { key, y, h: 40.0, anchor, data: () }
    }

    #[test]
    fn the_first_list_is_in_place_and_a_change_glides() {
        let mut g: Glide<u8, ()> = Glide::default();
        let none = HashSet::new();
        g.update(0.0, true, vec![slot(1, 0.0, None), slot(2, 40.0, None)], &none);
        assert_eq!(g.get(&2).unwrap().y(0.0), 40.0);
        assert!(!g.busy(0.0));
        g.update(1.0, true, vec![slot(2, 0.0, None), slot(1, 40.0, None)], &none);
        let mid = g.get(&2).unwrap().y(1.15);
        assert!(mid > 0.0 && mid < 40.0, "{mid}");
        assert_eq!(g.get(&2).unwrap().y(1.5), 0.0);
    }

    #[test]
    fn a_new_one_fades_in_from_its_anchor_and_a_gone_one_fades_out() {
        let mut g: Glide<u8, ()> = Glide::default();
        let none = HashSet::new();
        g.update(0.0, true, vec![slot(1, 0.0, None)], &none);
        g.update(1.0, true, vec![slot(1, 0.0, None), slot(2, 40.0, Some(1))], &none);
        let it = g.get(&2).unwrap();
        assert_eq!((it.y(1.0), it.opacity(1.0)), (0.0, 0.0), "starts under its anchor, unseen");
        assert_eq!((it.y(2.0), it.opacity(2.0)), (40.0, 1.0));
        // Gone while its team is still open: it fades where it was.
        g.update(3.0, true, vec![slot(1, 0.0, None)], &none);
        let it = g.get(&2).unwrap();
        assert!(it.leaving && it.opacity(3.1) < 1.0 && it.y(3.5) == 40.0);
        g.forget_gone(4.0);
        assert!(g.get(&2).is_none());
        // Gone because its team closed: it slides back under the top row.
        g.update(5.0, true, vec![slot(1, 0.0, None), slot(3, 40.0, Some(1))], &none);
        g.update(6.0, true, vec![slot(1, 0.0, None)], &HashSet::from([1]));
        assert_eq!(g.get(&3).unwrap().y(7.0), 0.0);
    }

    #[test]
    fn with_animations_off_everything_is_in_place_at_once() {
        let mut g: Glide<u8, ()> = Glide::default();
        let none = HashSet::new();
        g.update(0.0, false, vec![slot(1, 0.0, None), slot(2, 40.0, None)], &none);
        g.update(1.0, false, vec![slot(2, 0.0, None), slot(3, 40.0, None)], &none);
        assert_eq!(g.get(&2).unwrap().y(1.0), 0.0);
        assert_eq!(g.get(&3).unwrap().opacity(1.0), 1.0);
        assert!(g.get(&1).is_none() && !g.busy(1.0));
    }

    #[test]
    fn a_team_turns_open_and_a_flash_fades() {
        let mut o: Openness<u8> = Openness::default();
        o.set(0.0, 1, false, true);
        assert_eq!(o.get(0.0, &1), 0.0);
        o.set(1.0, 1, true, true);
        let mid = o.get(1.15, &1);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(o.get(2.0, &1), 1.0);
        o.set(3.0, 1, false, false);
        assert_eq!(o.get(3.0, &1), 0.0);
        assert_eq!(flash(0.0, 0.0), 1.0);
        assert!(flash(0.0, 0.5) < 1.0 && flash(0.0, 0.5) > 0.0);
        assert_eq!(flash(0.0, 2.0), 0.0);
    }
}
