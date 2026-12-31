//! Random things done to a window with pinned panes: every tab keeps agreeing on them.

use crate::app::tests::input::pins::*;

/// The xorshift of the note editor's random rules.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

const MAX_TABS: usize = 5;
const MAX_OWN: usize = 6;

fn live(s: &TestApp) -> Vec<PaneId> {
    let mut ids: Vec<PaneId> = PaneKind::ALL.iter().flat_map(|&k| s.app.panes.ids(k)).collect();
    ids.sort_unstable();
    ids
}

/// How many panes of its own the tab with `uid` has.
fn own_panes(s: &TestApp, uid: u64) -> usize {
    s.app.tabs.all().find(|t| t.uid == uid).map_or(0, |t| t.root.iter().filter(|&p| !s.app.sticky.contains(p)).count())
}

/// The panes of the tab with tree `root` that share a pin's band.
fn company(s: &TestApp, root: &Node) -> Vec<PaneId> {
    let outside = s.app.sticky.outside(root).map_or_else(Vec::new, |n| n.panes());
    root.iter().filter(|&p| !s.app.sticky.contains(p) && !outside.contains(&p)).collect()
}

/// One random thing done to the window, within the caps: what it was.
fn step(s: &mut TestApp, rng: &mut Rng) -> String {
    let Some(shown) = s.app.cur_tab() else {
        s.act(Action::NewTab);
        return "NewTab, with nothing shown".into();
    };
    let (uid, here) = (shown.uid, shown.root.panes());
    let all = live(s);
    let tabs: Vec<u64> = s.app.tabs.iter().map(|t| t.uid).collect();
    let room = own_panes(s, uid) < MAX_OWN;
    let more_tabs = tabs.len() < MAX_TABS;
    let (any, a, b) = (rng.pick(&all), rng.pick(&here), rng.pick(&here));
    let dir = rng.pick(&SIDES);
    let axis = rng.pick(&[Axis::Horizontal, Axis::Vertical]);
    // A pin of the shown tab, an ordinary pane there or (with room) anywhere, and a pane
    // sharing a band there.
    let (pins, sharing) = (s.app.sticky.ids(), company(s, &shown.root));
    let own: Vec<PaneId> = here.iter().copied().filter(|p| !pins.contains(p)).collect();
    let anywhere: Vec<PaneId> = all.iter().copied().filter(|p| !pins.contains(p)).collect();
    let pin = (!pins.is_empty()).then(|| rng.pick(&pins));
    let beside = (!sharing.is_empty()).then(|| rng.pick(&sharing));
    let mine = (!own.is_empty()).then(|| rng.pick(&own));
    let brought = (room && !anywhere.is_empty()).then(|| rng.pick(&anywhere));
    let (name, action) = match rng.below(26) {
        0 if more_tabs => ("NewTab".to_string(), Action::NewTab),
        1 if !tabs.is_empty() => {
            let i = rng.below(tabs.len());
            (format!("GotoTab({i})"), Action::GotoTab(i))
        }
        2 if room => (format!("Split({axis:?})"), Action::Split(axis)),
        3 if room => (format!("SplitPane({a}, {axis:?})"), Action::SplitPane(a, axis)),
        4 | 5 => (format!("ToggleSticky({a})"), Action::ToggleSticky(a)),
        6 if room => (format!("MovePane({any}, {a}, {dir:?})"), Action::MovePane(any, a, dir)),
        7 => (format!("MovePane({a}, {b}, {dir:?})"), Action::MovePane(a, b, dir)),
        8 => (format!("SwapPanes({a}, {b})"), Action::SwapPanes(a, b)),
        9 => (format!("Swap({dir:?})"), Action::Swap(dir)),
        10 => (format!("ResizeSplit({dir:?})"), Action::ResizeSplit(dir)),
        11 => ("Equalize".to_string(), Action::Equalize),
        // Never down to nothing: the window would close.
        12 if all.len() > 2 && (tabs.len() > 1 || own_panes(s, uid) > 1) => (format!("ClosePane({a})"), Action::ClosePane(a)),
        13 => ("ToggleExplorer".to_string(), Action::ToggleExplorer),
        14 => ("ToggleAgentsTab".to_string(), Action::ToggleAgentsTab),
        15 if !tabs.is_empty() => {
            let to = rng.pick(&tabs);
            if own_panes(s, to) >= MAX_OWN {
                return "nothing".into();
            }
            (format!("PaneToTab({any}, {to})"), Action::PaneToTab(any, to))
        }
        16 if more_tabs => (format!("PaneToNewTab({any})"), Action::PaneToNewTab(any)),
        17 => (format!("ToggleZoomPane({a})"), Action::ToggleZoomPane(a)),
        18 => (format!("FocusPane({a})"), Action::FocusPane(a)),
        // A divider of the shown tab, dragged.
        19 => {
            let path: Vec<bool> = (0..rng.below(3)).map(|_| rng.below(2) == 1).collect();
            let ratio = 0.1 + rng.below(81) as f32 / 100.0;
            s.app.set_split_ratio(&path, ratio);
            s.frames(2);
            return format!("set_split_ratio({path:?}, {ratio})");
        }
        // An ordinary pane dropped on an edge of a pin, or of a pane sharing its band.
        n @ 20..=25 => {
            let (pane, target) = match n {
                20..=22 => (mine, pin),
                23 => (brought, pin),
                _ => (mine, beside),
            };
            let (Some(pane), Some(target)) = (pane, target) else { return "nothing".into() };
            (format!("MovePane({pane}, {target}, {dir:?})"), Action::MovePane(pane, target, dir))
        }
        _ => return "nothing".into(),
    };
    s.act(action);
    name
}

fn check(s: &TestApp) {
    everywhere_the_same(s);
    assert!(s.app.sticky.sizes_hold(), "{:?}", s.app.sticky);
    let (mut listed, mut own) = (Vec::new(), Vec::new());
    for t in s.app.tabs.all() {
        let panes = t.root.panes();
        for pin in s.app.sticky.ids() {
            assert_eq!(panes.iter().filter(|&&p| p == pin).count(), 1, "pin {pin} in tab {}", t.uid);
        }
        let mut once = panes.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), panes.len(), "tab {} lists a pane twice: {panes:?}", t.uid);
        assert!(panes.contains(&t.focused), "tab {} has focus on {}, not in it", t.uid, t.focused);
        own.extend(panes.iter().copied().filter(|&p| !s.app.sticky.contains(p)));
        listed.extend(panes);
    }
    let count = own.len();
    own.sort_unstable();
    own.dedup();
    assert_eq!(own.len(), count, "a pane is in two tabs");
    for id in live(s) {
        assert!(listed.contains(&id), "pane {id} is in no tab");
    }
}

/// Says which run and step was going when a check failed.
struct Failing(u64, usize, String);

impl Drop for Failing {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("seed {}, step {}: {}", self.0, self.1, self.2);
        }
    }
}

#[test]
fn whatever_is_done_every_tab_agrees_on_the_pins() {
    let mut shared = 0;
    for seed in [1_u64, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233] {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut s = desktop();
        let mut at = Failing(seed, 0, String::new());
        for i in 0..60 {
            (at.1, at.2) = (i, "running".into());
            let before = live(&s);
            at.2 = step(&mut s, &mut rng);
            check(&s);
            let after = live(&s);
            for id in before {
                assert!(after.contains(&id) || at.2 == format!("ClosePane({id})"), "pane {id} is lost");
            }
            shared += usize::from(s.app.tabs.all().any(|t| s.app.sticky.shared(&t.root)));
        }
        at.2 = format!("restored after {}", at.2);
        everywhere_the_same(&reopened(&s));
    }
    assert!(shared > 150, "shared bands in only {shared} steps");
}
