//! The highlight is the agent being viewed: clicks that fold leave it there, and the keyboard's
//! own shows only from an arrow key to the next click or jump.

use super::*;
use egui::{Key, Modifiers, PointerButton};

/// Agent 1 is viewed; 2 leads 3; 9 is alone.
fn list() -> Agents {
    let mut child = helper(3, "build", None, 3);
    child.team.parent = Some(key(2));
    Agents::new(vec![agent(1, None), agent(2, None), child, agent(9, None)])
}

fn on_1() -> Viewing {
    Viewing { panes: vec![1], primary: Some(1), pinned: vec![] }
}

/// The rows with glass on them, as last drawn.
fn glassed(pane: &AgentsPane) -> Vec<u64> {
    let mut on: Vec<u64> = pane.view.drawn_glass.iter().map(|(k, ..)| num(*k)).collect();
    on.sort();
    on.dedup();
    on
}

struct Shown {
    ctx: egui::Context,
    agents: Agents,
    pane: AgentsPane,
    time: f64,
}

impl Shown {
    fn new(animations: bool) -> Shown {
        let mut s = Shown { ctx: context(animations), agents: list(), pane: AgentsPane::new(), time: 0.0 };
        s.settle();
        s
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        frame_viewing(&self.ctx, &mut self.pane, &self.agents, &mut self.time, events, &on_1());
    }

    fn settle(&mut self) {
        for _ in 0..24 {
            self.frame(vec![]);
        }
    }

    /// A press held a few frames, then let go: the rows with glass after each frame.
    fn click(&mut self, at: Pos2) -> Vec<Vec<u64>> {
        let press = |pressed| egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let frames = [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![], vec![], vec![press(false)], vec![], vec![]];
        frames
            .into_iter()
            .map(|events| {
                self.frame(events);
                glassed(&self.pane)
            })
            .collect()
    }

    fn key(&mut self, key: Key) {
        assert!(self.pane.key(key, Modifiers::NONE));
        self.settle();
    }
}

#[test]
fn a_fresh_pane_highlights_only_the_viewed_agent() {
    let s = Shown::new(false);
    assert_eq!(s.pane.highlighted(), None);
    assert_eq!(glassed(&s.pane), [1]);
    // With no agent on screen, none is.
    let (ctx, mut pane, mut time) = (context(false), AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &list(), &mut time);
    assert!(glassed(&pane).is_empty());
}

#[test]
fn a_chevron_click_on_another_card_leaves_the_glass_on_the_viewed_agent() {
    for animations in [false, true] {
        let mut s = Shown::new(animations);
        for open in [true, false] {
            let at = chevron(&s.pane, 2);
            let seen = s.click(at);
            assert_eq!(s.pane.expanded.contains(&key(2)), open, "it folds");
            assert!(seen.iter().all(|on| on == &[1]), "not even while pressed: {seen:?}");
            s.settle();
            assert_eq!(glassed(&s.pane), [1]);
            assert_eq!(s.pane.highlighted(), None);
        }
    }
}

#[test]
fn an_arrow_key_shows_the_keyboards_highlight_and_a_click_puts_it_away() {
    let mut s = Shown::new(false);
    s.key(Key::Home);
    s.key(Key::ArrowDown);
    let second = s.pane.highlighted().expect("the keyboard's row");
    assert_eq!(glassed(&s.pane), [1, num(second)]);
    // Fold a card: the highlight goes, and the next arrow key starts from that card.
    let at = chevron(&s.pane, 2);
    s.click(at);
    assert_eq!(s.pane.highlighted(), None);
    assert_eq!(glassed(&s.pane), [1]);
    s.key(Key::ArrowDown);
    assert_eq!(s.pane.highlighted(), Some(key(3)), "down from the card clicked");
    // Space folds from the keyboard, and the highlight stays with it.
    s.key(Key::Space);
    assert_eq!(s.pane.highlighted(), Some(key(2)), "up to the card that closed");
    // A click clear of every row puts it away too.
    let bottom = s.pane.targets.last().expect("rows").1.bottom();
    s.click(Pos2::new(200.0, bottom + 40.0));
    assert_eq!(s.pane.highlighted(), None);
    assert!(s.pane.requests.is_empty());
}

#[test]
fn delete_does_nothing_without_a_highlight() {
    let mut s = Shown::new(false);
    s.key(Key::Delete);
    let at = chevron(&s.pane, 2);
    s.click(at);
    s.key(Key::Delete);
    assert!(s.pane.requests.is_empty(), "{:?}", s.pane.requests);
    s.key(Key::ArrowDown);
    s.key(Key::Delete);
    assert_eq!(s.pane.requests, vec![Request::Dismiss(key(3))]);
}

#[test]
fn a_highlighted_row_that_goes_leaves_no_highlight_and_delete_does_nothing() {
    let mut s = Shown::new(false);
    s.key(Key::End);
    assert_eq!(s.pane.highlighted(), Some(key(9)));
    s.agents = Agents::new(vec![agent(1, None), agent(2, None)]);
    s.settle();
    assert_eq!((s.pane.selected, s.pane.highlighted()), (Some(key(1)), None), "no key moved it to the first row");
    s.key(Key::Delete);
    assert!(s.pane.requests.is_empty(), "{:?}", s.pane.requests);
}

#[test]
fn delete_on_a_highlighted_row_scrolled_out_of_view_only_scrolls_it_back() {
    let mut s = Shown::new(false);
    s.agents = Agents::new((1..60).map(|n| agent(n, None)).collect());
    s.settle();
    for (key_to, wheel) in [(Key::Home, -1200.0), (Key::End, 1200.0)] {
        s.key(key_to);
        let row = s.pane.highlighted().expect("the keyboard's row");
        let in_view = |pane: &AgentsPane| {
            let r = row_rect(pane, num(row));
            r.top() >= 0.0 && r.bottom() <= 600.0
        };
        assert!(in_view(&s.pane));
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, wheel), modifiers: Modifiers::NONE };
        s.frame(vec![egui::Event::PointerMoved(Pos2::new(300.0, 300.0)), wheel]);
        s.settle();
        assert!(!in_view(&s.pane), "scrolled away");
        s.key(Key::Delete);
        assert!(s.pane.requests.is_empty(), "{:?}", s.pane.requests);
        assert!(in_view(&s.pane), "back in view");
        assert_eq!(s.pane.highlighted(), Some(row));
        s.key(Key::Delete);
        assert_eq!(std::mem::take(&mut s.pane.requests), vec![Request::Dismiss(row)]);
    }
}

/// Renamed, the viewed agent's card glides to its new place, and the highlight goes with it.
#[test]
fn the_highlight_stays_on_the_viewed_agent_as_a_rename_moves_its_card() {
    let mut s = Shown::new(true);
    let was = drawn_y(&s.pane, s.time, 1);
    s.agents = Agents::new(vec![Agent { name: "zebra".into(), ..agent(1, None) }, agent(2, None), agent(9, None)]);
    s.frame(vec![]);
    let to = s.pane.view.motion.rows.get(&key(1)).unwrap().target_y();
    s.frame(vec![]);
    let mid = drawn_y(&s.pane, s.time, 1);
    assert!(was < mid && mid < to, "gliding: {was} < {mid} < {to}");
    assert_eq!(glassed(&s.pane), [1]);
    s.settle();
    assert_eq!(drawn_y(&s.pane, s.time, 1), to);
    assert_eq!(glassed(&s.pane), [1]);
    assert!(close(glasses_on(&s.pane, key(1)).last().expect("glass").0, row_rect(&s.pane, 1)), "on its card");
}

#[test]
fn clicking_a_card_still_glides_the_glass_to_it() {
    let mut s = Shown::new(true);
    s.key(Key::Home);
    let (from, to) = (row_rect(&s.pane, 1), row_rect(&s.pane, 9));
    let at = on_row(&s.pane, 9);
    s.click(at);
    assert_eq!(s.pane.requests, vec![Request::Focus(key(9))]);
    assert_eq!((s.pane.highlighted(), s.pane.jumping()), (None, Some(key(9))));
    let glass = s.pane.view.glass.as_ref().expect("glass");
    assert_eq!(glass.key, key(9));
    assert!(glass.drawn.0.top() > from.top(), "on its way: {:?}", glass.drawn);
    s.settle();
    assert!(close(glasses_on(&s.pane, key(9)).last().expect("glass").0, to), "and there");
}
