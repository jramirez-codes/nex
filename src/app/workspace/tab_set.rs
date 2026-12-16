//! The window's tabs: the terminal tabs in strip order, the home tab beside them (the Files
//! or Agents tab the title bar's dog marks), and which of them is shown. [`TabSet`] keeps
//! the rule the rest of the app relies on: the home tab is shown only while there is one, a
//! shown terminal tab's index is in range, and something is shown whenever a tab is open.
//! Its fields are private, so no caller can break that rule; every change goes through a
//! method that keeps it.

use crate::app::workspace::history::Place;
use crate::app::workspace::tab::Tab;

/// Which tab the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Shown {
    /// The home tab (Files or Agents).
    Home,
    /// Terminal tab `i`, by its index in the strip.
    Tab(usize),
}

#[derive(Default)]
pub(in crate::app) struct TabSet {
    /// The terminal tabs, in strip order.
    tabs: Vec<Tab>,
    /// The home tab, outside the strip: the Files tab, or the Agents tab when it holds an
    /// Agents pane. Saved in the session as `explorer`.
    home: Option<Tab>,
    /// What is shown; `None` only when no tab at all is open (the connect screen, startup).
    shown: Option<Shown>,
    /// The terminal tab the window goes back to from the home tab: the one shown last. It
    /// equals the shown tab's index while a terminal tab is shown, and is saved in the session
    /// as `active` either way.
    last: usize,
}

impl TabSet {
    /// A set rebuilt from a saved session: `active` is the terminal tab to show (or go back
    /// to from home), and `home_shown` asks for the home tab. Out-of-range values are
    /// clamped, and the home tab is shown when it is the only tab.
    pub(in crate::app) fn restored(tabs: Vec<Tab>, home: Option<Tab>, active: usize, home_shown: bool) -> Self {
        let mut set = Self { tabs, home, shown: None, last: active };
        set.shown = Some(if home_shown && set.home.is_some() { Shown::Home } else { Shown::Tab(active) });
        set.fix();
        set
    }

    // ---- Reading ----

    /// The terminal tabs, in strip order.
    pub(in crate::app) fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The terminal tabs, to change in place (not to add or remove: see [`TabSet::push`],
    /// [`TabSet::insert`], [`TabSet::remove`]).
    pub(in crate::app) fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    /// The terminal tabs, in strip order.
    pub(in crate::app) fn iter(&self) -> std::slice::Iter<'_, Tab> {
        self.tabs.iter()
    }

    pub(in crate::app) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Tab> {
        self.tabs.iter_mut()
    }

    /// How many terminal tabs there are (the home tab isn't counted).
    pub(in crate::app) fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Whether there are no terminal tabs (there may still be a home tab).
    pub(in crate::app) fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Terminal tab `i`.
    pub(in crate::app) fn get(&self, i: usize) -> Option<&Tab> {
        self.tabs.get(i)
    }

    pub(in crate::app) fn get_mut(&mut self, i: usize) -> Option<&mut Tab> {
        self.tabs.get_mut(i)
    }

    /// The home tab, if open.
    pub(in crate::app) fn home(&self) -> Option<&Tab> {
        self.home.as_ref()
    }

    pub(in crate::app) fn home_mut(&mut self) -> Option<&mut Tab> {
        self.home.as_mut()
    }

    /// Every tab: the terminal tabs in strip order, then the home tab.
    pub(in crate::app) fn all(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().chain(self.home.iter())
    }

    /// Every tab, to change in place: the terminal tabs in strip order, then the home tab.
    pub(in crate::app) fn all_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().chain(self.home.iter_mut())
    }

    /// Index of the terminal tab with `uid`.
    pub(in crate::app) fn index_of_uid(&self, uid: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.uid == uid)
    }

    /// What is shown (`None` when no tab is open).
    pub(in crate::app) fn shown(&self) -> Option<Shown> {
        self.shown
    }

    /// Whether the home tab is shown.
    pub(in crate::app) fn home_shown(&self) -> bool {
        self.shown == Some(Shown::Home)
    }

    /// The index of the terminal tab shown, if one is (not while the home tab is).
    pub(in crate::app) fn shown_tab(&self) -> Option<usize> {
        match self.shown {
            Some(Shown::Tab(i)) => Some(i),
            _ => None,
        }
    }

    /// The terminal tab shown, or the one the home tab goes back to: what the session saves
    /// as `active`. `0` when there are no terminal tabs.
    pub(in crate::app) fn active(&self) -> usize {
        self.last
    }

    /// The tab shown, home or terminal.
    pub(in crate::app) fn current(&self) -> Option<&Tab> {
        match self.shown? {
            Shown::Home => self.home.as_ref(),
            Shown::Tab(i) => self.tabs.get(i),
        }
    }

    pub(in crate::app) fn current_mut(&mut self) -> Option<&mut Tab> {
        match self.shown? {
            Shown::Home => self.home.as_mut(),
            Shown::Tab(i) => self.tabs.get_mut(i),
        }
    }

    /// Where the window is, as Back's history records it (`None` with no tab open).
    pub(in crate::app) fn place(&self) -> Option<Place> {
        match self.shown? {
            Shown::Home => Some(Place::Home),
            Shown::Tab(i) => self.tabs.get(i).map(|t| Place::Tab(t.uid)),
        }
    }

    /// Whether `place` is still open.
    pub(in crate::app) fn has_place(&self, place: Place) -> bool {
        match place {
            Place::Home => self.home.is_some(),
            Place::Tab(uid) => self.index_of_uid(uid).is_some(),
        }
    }

    // ---- Showing ----

    /// Show terminal tab `i`. Does nothing if there is no such tab.
    pub(in crate::app) fn show(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.shown = Some(Shown::Tab(i));
            self.last = i;
        }
    }

    /// Show the home tab. Does nothing (and returns `false`) if there is none.
    pub(in crate::app) fn show_home(&mut self) -> bool {
        if self.home.is_some() {
            self.shown = Some(Shown::Home);
        }
        self.home.is_some()
    }

    /// From the home tab, show the terminal tab shown before it. Does nothing without one
    /// (the home tab then stays).
    pub(in crate::app) fn leave_home(&mut self) {
        if self.home_shown() && !self.tabs.is_empty() {
            self.shown = Some(Shown::Tab(self.last));
        }
    }

    /// Show the tab (home or terminal) with `uid`. Returns `false` if it isn't open.
    pub(in crate::app) fn show_uid(&mut self, uid: u64) -> bool {
        if self.home.as_ref().is_some_and(|t| t.uid == uid) {
            return self.show_home();
        }
        match self.index_of_uid(uid) {
            Some(i) => {
                self.show(i);
                true
            }
            None => false,
        }
    }

    /// Show `place`. Returns `false` if it isn't open.
    pub(in crate::app) fn show_place(&mut self, place: Place) -> bool {
        match place {
            Place::Home => self.show_home(),
            Place::Tab(uid) => self.index_of_uid(uid).is_some_and(|i| {
                self.show(i);
                true
            }),
        }
    }

    // ---- Adding and removing ----

    /// Add a terminal tab at the end of the strip, returning its index. The shown tab stays
    /// (the new one is shown only if nothing was).
    pub(in crate::app) fn push(&mut self, tab: Tab) -> usize {
        self.tabs.push(tab);
        self.fix();
        self.tabs.len() - 1
    }

    /// Put a terminal tab at index `i` (clamped to the end), keeping the same tab shown.
    pub(in crate::app) fn insert(&mut self, i: usize, tab: Tab) {
        let i = i.min(self.tabs.len());
        self.tabs.insert(i, tab);
        if self.tabs.len() > 1 && self.last >= i {
            self.last += 1;
            if let Some(Shown::Tab(s)) = &mut self.shown {
                *s += 1;
            }
        }
        self.fix();
    }

    /// Take terminal tab `i` out (`None` if there is no such tab). A tab after the shown one
    /// leaves it shown; the shown tab itself (or one before it) moves the shown tab one to
    /// the left, staying on the first. Removing the last terminal tab shows the home tab, if
    /// there is one, and else nothing.
    pub(in crate::app) fn remove(&mut self, i: usize) -> Option<Tab> {
        if i >= self.tabs.len() {
            return None;
        }
        let tab = self.tabs.remove(i);
        if self.last >= i && self.last > 0 {
            self.last -= 1;
        }
        if let Some(Shown::Tab(_)) = self.shown {
            self.shown = Some(Shown::Tab(self.last));
        }
        self.fix();
        Some(tab)
    }

    /// Move terminal tab `from` to index `to` (dragging it along the strip) and show it.
    pub(in crate::app) fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(from);
        let to = to.min(self.tabs.len());
        self.tabs.insert(to, tab);
        self.show(to);
    }

    /// Open `tab` as the home tab, replacing any there was (the caller has dealt with the old
    /// one). The shown tab stays, unless nothing was shown.
    pub(in crate::app) fn set_home(&mut self, tab: Tab) {
        self.home = Some(tab);
        self.fix();
    }

    /// Take the home tab out. While it was shown, the terminal tab it went back to is shown
    /// instead (nothing, without one).
    pub(in crate::app) fn take_home(&mut self) -> Option<Tab> {
        let home = self.home.take();
        self.fix();
        home
    }

    /// Restore the rule after a change: the home tab is shown only if there is one, a shown
    /// terminal tab is in range, and with any tab open something is shown (the home tab when
    /// it is the only one).
    fn fix(&mut self) {
        self.last = self.last.min(self.tabs.len().saturating_sub(1));
        self.shown = match self.shown {
            Some(Shown::Home) if self.home.is_some() => Some(Shown::Home),
            _ if !self.tabs.is_empty() => Some(Shown::Tab(self.last)),
            _ if self.home.is_some() => Some(Shown::Home),
            _ => None,
        };
    }
}

/// Terminal tab `i` (panics if there is none, as a slice does).
impl std::ops::Index<usize> for TabSet {
    type Output = Tab;
    fn index(&self, i: usize) -> &Tab {
        &self.tabs[i]
    }
}

impl std::ops::IndexMut<usize> for TabSet {
    fn index_mut(&mut self, i: usize) -> &mut Tab {
        &mut self.tabs[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(uid: u64) -> Tab {
        Tab::new(uid, uid)
    }

    /// Terminal tabs with uids 1..=n, and a home tab with uid 100 when `home`.
    fn set(n: u64, home: bool) -> TabSet {
        let mut s = TabSet::default();
        for uid in 1..=n {
            s.push(tab(uid));
        }
        if home {
            s.set_home(tab(100));
        }
        s
    }

    fn uids(s: &TabSet) -> Vec<u64> {
        s.iter().map(|t| t.uid).collect()
    }

    fn current_uid(s: &TabSet) -> Option<u64> {
        s.current().map(|t| t.uid)
    }

    /// The rule every method keeps.
    fn assert_valid(s: &TabSet) {
        match s.shown() {
            Some(Shown::Home) => assert!(s.home().is_some(), "home shown without a home tab"),
            Some(Shown::Tab(i)) => {
                assert!(i < s.len(), "shown tab {i} out of range ({})", s.len());
                assert_eq!(i, s.active(), "the shown tab is the one home goes back to");
            }
            None => assert!(s.is_empty() && s.home().is_none(), "nothing shown with a tab open"),
        }
        assert!(s.is_empty() || s.active() < s.len());
        assert_eq!(s.current().is_some(), s.shown().is_some());
    }

    #[test]
    fn empty_shows_nothing() {
        let s = TabSet::default();
        assert_valid(&s);
        assert_eq!(s.shown(), None);
        assert_eq!(s.place(), None);
        assert_eq!(s.active(), 0);
    }

    #[test]
    fn the_first_tab_pushed_is_shown_and_later_ones_are_not() {
        let mut s = TabSet::default();
        assert_eq!(s.push(tab(1)), 0);
        assert_eq!(s.shown(), Some(Shown::Tab(0)));
        assert_eq!(s.push(tab(2)), 1);
        assert_eq!(s.shown(), Some(Shown::Tab(0)));
        assert_valid(&s);
    }

    #[test]
    fn show_out_of_range_does_nothing() {
        let mut s = set(2, false);
        s.show(1);
        s.show(5);
        assert_eq!(s.shown(), Some(Shown::Tab(1)));
        assert_valid(&s);
    }

    #[test]
    fn closing_the_active_tab_shows_the_one_before() {
        let mut s = set(3, false);
        s.show(2);
        assert_eq!(s.remove(2).map(|t| t.uid), Some(3));
        assert_eq!(s.shown(), Some(Shown::Tab(1)));
        assert_eq!(current_uid(&s), Some(2));
        assert_valid(&s);
    }

    #[test]
    fn closing_the_active_first_tab_shows_the_next() {
        let mut s = set(3, false);
        s.remove(0);
        assert_eq!(s.shown(), Some(Shown::Tab(0)));
        assert_eq!(current_uid(&s), Some(2));
        assert_valid(&s);
    }

    #[test]
    fn closing_another_tab_keeps_the_shown_one() {
        let mut s = set(4, false);
        s.show(2);
        s.remove(0);
        assert_eq!(current_uid(&s), Some(3));
        s.remove(2);
        assert_eq!(current_uid(&s), Some(3));
        assert_eq!(uids(&s), [2, 3]);
        assert_valid(&s);
    }

    #[test]
    fn closing_the_last_tab_shows_home_or_nothing() {
        let mut s = set(1, true);
        s.remove(0);
        assert_eq!(s.shown(), Some(Shown::Home));
        assert_eq!(s.active(), 0);
        assert_valid(&s);

        let mut s = set(1, false);
        s.remove(0);
        assert_eq!(s.shown(), None);
        assert_eq!(s.remove(0).map(|t| t.uid), None);
        assert_valid(&s);
    }

    #[test]
    fn removing_home_while_shown_goes_back_to_the_last_tab() {
        let mut s = set(3, true);
        s.show(1);
        assert!(s.show_home());
        assert_eq!(s.take_home().map(|t| t.uid), Some(100));
        assert_eq!(s.shown(), Some(Shown::Tab(1)));
        assert!(!s.show_home(), "no home tab to show any more");
        assert_valid(&s);

        let mut s = set(0, true);
        s.take_home();
        assert_eq!(s.shown(), None);
        assert_valid(&s);
    }

    #[test]
    fn closing_tabs_while_home_is_shown_keeps_home_and_the_tab_to_go_back_to() {
        let mut s = set(3, true);
        s.show(2);
        s.show_home();
        s.remove(0);
        assert!(s.home_shown());
        assert_eq!(s.active(), 1);
        s.leave_home();
        assert_eq!(current_uid(&s), Some(3));
        assert_valid(&s);
    }

    #[test]
    fn leaving_home_without_tabs_stays_home() {
        let mut s = set(0, true);
        assert!(s.home_shown(), "the only tab is shown");
        s.leave_home();
        assert!(s.home_shown());
        assert_valid(&s);
    }

    #[test]
    fn insert_keeps_the_shown_tab() {
        let mut s = set(2, false);
        s.show(1);
        s.insert(0, tab(9));
        assert_eq!(current_uid(&s), Some(2));
        s.insert(99, tab(10));
        assert_eq!(uids(&s), [9, 1, 2, 10]);
        assert_eq!(current_uid(&s), Some(2));
        assert_valid(&s);
    }

    #[test]
    fn move_tab_reorders_and_shows_it() {
        let mut s = set(3, false);
        s.move_tab(0, 2);
        assert_eq!(uids(&s), [2, 3, 1]);
        assert_eq!(s.shown(), Some(Shown::Tab(2)));
        assert_valid(&s);
    }

    #[test]
    fn places_and_uids() {
        let mut s = set(2, true);
        assert_eq!(s.place(), Some(Place::Tab(1)));
        assert!(s.show_place(Place::Home));
        assert_eq!(s.place(), Some(Place::Home));
        assert!(s.show_uid(2));
        assert_eq!(s.place(), Some(Place::Tab(2)));
        assert!(!s.show_uid(42));
        assert!(!s.show_place(Place::Tab(42)));
        assert!(s.has_place(Place::Home) && s.has_place(Place::Tab(1)) && !s.has_place(Place::Tab(42)));
        assert_valid(&s);
    }

    #[test]
    fn restored_clamps_and_shows_home_only_if_there_is_one() {
        let s = TabSet::restored(vec![tab(1), tab(2)], None, 7, true);
        assert_eq!(s.shown(), Some(Shown::Tab(1)));
        assert_valid(&s);
        let s = TabSet::restored(vec![tab(1), tab(2)], Some(tab(100)), 1, true);
        assert!(s.home_shown());
        assert_eq!(s.active(), 1);
        assert_valid(&s);
        let s = TabSet::restored(Vec::new(), Some(tab(100)), 0, false);
        assert!(s.home_shown(), "the home tab alone is shown");
        assert_valid(&s);
    }
}
