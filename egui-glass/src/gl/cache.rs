//! The renderer's cross-frame capture cache: one blurred chain per glass region, kept while
//! the backdrop snapshot it was captured for stays equal, so an unchanged backdrop isn't
//! blitted and blurred again.
//!
//! It is generic over the chain `C` and the snapshot `S` so the bookkeeping (what is a hit,
//! what is stale, what is evicted) is unit-tested without GL.

use crate::geometry::PxRect;

/// What a cached capture was taken for: the same key and an equal snapshot mean the same pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Key {
    pub(super) region: PxRect,
    pub(super) screen: [u32; 2],
    pub(super) ppp: f32,
    pub(super) levels: usize,
}

/// The most chains kept at once.
pub(super) const MAX_ENTRIES: usize = 12;

pub(super) struct Entry<C, S> {
    pub(super) key: Key,
    pub(super) snapshot: S,
    pub(super) chain: C,
    /// Unique per capture (from [`Cache::next_version`]); 0 is never used.
    pub(super) version: u64,
    /// The frame (`Tracker::frame`) it was last drawn from.
    pub(super) used: u64,
    /// The Mobile run (pass, first glass) it was captured or checked for this frame, if any.
    pub(super) run: Option<(u64, usize)>,
}

pub(super) enum Lookup {
    /// Entry `i` holds this backdrop: draw from it without capturing.
    Hit(usize),
    /// Entry `i` is this region's, but its backdrop changed: capture into it.
    Stale(usize),
    /// No entry for this region: make one (there is room).
    Miss,
    /// No entry may be used (full, or the region's entry was already used this frame): use the scratch chain.
    Scratch,
}

pub(super) struct Cache<C, S> {
    pub(super) entries: Vec<Entry<C, S>>,
    next_version: u64,
}

impl<C, S: PartialEq> Cache<C, S> {
    pub(super) fn new() -> Self {
        Self { entries: Vec::new(), next_version: 1 }
    }

    /// A capture version no other has had: 1, 2, 3, ...
    pub(super) fn next_version(&mut self) -> u64 {
        let version = self.next_version;
        self.next_version += 1;
        version
    }

    pub(super) fn lookup(&self, key: &Key, snapshot: &S, frame: u64) -> Lookup {
        match self.entries.iter().position(|e| e.key == *key) {
            Some(i) if self.entries[i].used == frame => Lookup::Scratch,
            Some(i) if self.entries[i].snapshot == *snapshot => Lookup::Hit(i),
            Some(i) => Lookup::Stale(i),
            None if self.entries.len() < MAX_ENTRIES => Lookup::Miss,
            None => Lookup::Scratch,
        }
    }

    /// The entry captured or checked for Mobile run `run` this frame.
    pub(super) fn run_entry(&self, run: (u64, usize), frame: u64) -> Option<usize> {
        self.entries.iter().position(|e| e.used == frame && e.run == Some(run))
    }

    /// Removes and returns the chains of entries not used in `frame` or the frame before.
    pub(super) fn evict(&mut self, frame: u64) -> Vec<C> {
        let mut gone = Vec::new();
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].used.saturating_add(1) < frame {
                gone.push(self.entries.remove(i).chain);
            } else {
                i += 1;
            }
        }
        gone
    }

    /// Removes and returns every chain (context lost: drop them without deleting; or teardown).
    pub(super) fn clear(&mut self) -> Vec<C> {
        self.entries.drain(..).map(|e| e.chain).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(x: i32) -> Key {
        Key { region: PxRect { x, y: 0, w: 100, h: 50 }, screen: [800, 600], ppp: 2.0, levels: 4 }
    }

    fn entry(x: i32, snapshot: u32, used: u64, cache: &mut Cache<(), u32>) -> Entry<(), u32> {
        Entry { key: key(x), snapshot, chain: (), version: cache.next_version(), used, run: None }
    }

    fn cache_with(entries: &[(i32, u32, u64)]) -> Cache<(), u32> {
        let mut cache = Cache::new();
        for &(x, snapshot, used) in entries {
            let e = entry(x, snapshot, used, &mut cache);
            cache.entries.push(e);
        }
        cache
    }

    #[test]
    fn equal_snapshot_is_a_hit() {
        let cache = cache_with(&[(0, 7, 3)]);
        assert!(matches!(cache.lookup(&key(0), &7, 4), Lookup::Hit(0)));
    }

    #[test]
    fn changed_snapshot_is_stale() {
        let cache = cache_with(&[(0, 7, 3)]);
        assert!(matches!(cache.lookup(&key(0), &8, 4), Lookup::Stale(0)));
    }

    #[test]
    fn other_region_is_a_miss() {
        let cache = cache_with(&[(0, 7, 3)]);
        assert!(matches!(cache.lookup(&key(10), &7, 4), Lookup::Miss));
    }

    #[test]
    fn an_entry_serves_one_glass_per_frame() {
        let mut cache = cache_with(&[(0, 7, 3)]);
        cache.entries[0].used = 4;
        assert!(matches!(cache.lookup(&key(0), &7, 4), Lookup::Scratch));
        assert!(matches!(cache.lookup(&key(0), &8, 4), Lookup::Scratch));
        assert!(matches!(cache.lookup(&key(0), &7, 5), Lookup::Hit(0)));
    }

    #[test]
    fn full_cache_falls_back_to_scratch() {
        let all: Vec<_> = (0..MAX_ENTRIES as i32).map(|x| (x, 1, 3)).collect();
        let cache = cache_with(&all);
        assert!(matches!(cache.lookup(&key(1000), &1, 4), Lookup::Scratch));
        assert!(matches!(cache.lookup(&key(0), &1, 4), Lookup::Hit(0)));
    }

    #[test]
    fn entries_unused_for_a_frame_are_evicted() {
        let mut cache = cache_with(&[(0, 1, 5), (10, 1, 6)]);
        assert!(cache.evict(6).is_empty());
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.evict(7).len(), 1);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.entries[0].key, key(10));
        assert_eq!(cache.evict(8).len(), 1);
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn versions_are_unique_and_never_0() {
        let mut cache: Cache<(), u32> = Cache::new();
        let versions: Vec<u64> = (0..5).map(|_| cache.next_version()).collect();
        assert_eq!(versions, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn run_entry_matches_pass_and_first_glass_this_frame_only() {
        let mut cache = cache_with(&[(0, 1, 4), (10, 1, 3)]);
        cache.entries[0].run = Some((9, 2));
        cache.entries[1].run = Some((9, 5));
        assert_eq!(cache.run_entry((9, 2), 4), Some(0));
        assert_eq!(cache.run_entry((9, 3), 4), None);
        assert_eq!(cache.run_entry((8, 2), 4), None);
        // The second entry was used in an earlier frame.
        assert_eq!(cache.run_entry((9, 5), 4), None);
        assert_eq!(cache.run_entry((9, 2), 5), None);
    }

    #[test]
    fn clear_returns_every_chain() {
        let mut cache = cache_with(&[(0, 1, 4), (10, 1, 3)]);
        assert_eq!(cache.clear().len(), 2);
        assert!(cache.entries.is_empty());
    }
}
