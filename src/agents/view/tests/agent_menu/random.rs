//! Random clicks on the list: a menu only asks for what its row allows.

use super::*;

/// The xorshift of the random test.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

#[test]
fn random_clicks_only_ever_ask_what_the_rows_menu_allows() {
    const SEEDS: u64 = 12;
    const STEPS: usize = 40;
    let mut picks = 0;
    for seed in 1..=SEEDS {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut s = Stage::new();
        let mut here = vec![true; everyone().len()];
        for step in 0..STEPS {
            let at = format!("seed {seed}, step {step}");
            let rows = s.shown();
            let menu = s.menu();
            match rng.below(7) {
                // A right click on a row or its chevron.
                0 | 1 if !rows.is_empty() => {
                    let k = rows[rng.below(rows.len())];
                    let r = s.rect(k);
                    let spot = match rng.below(3) {
                        0 => s.chevron(k),
                        1 => r.left_top() + Vec2::new(30.0, 12.0),
                        _ => s.on(k),
                    };
                    if !menu.is_some_and(|m| m.contains(spot)) {
                        // A right click on the row whose menu is open closes it.
                        let again = menu.is_some_and(|m| s.owner(m) == k);
                        s.right_click(spot);
                        if let Some(m) = s.menu() {
                            assert_eq!(s.owner(m), k, "{at}");
                        }
                        assert_eq!(s.menu().is_some(), !again && (!s.items_of(k).is_empty() || s.is_note(k)), "{at}");
                    }
                    assert_eq!(s.pane.requests, vec![], "{at}: opening asks for nothing");
                }
                // A pick from the open menu.
                2 | 3 => {
                    if let Some(m) = menu.filter(|m| !s.is_note(s.owner(*m))) {
                        let owner = s.owner(m);
                        let allowed = s.items_of(owner);
                        let i = rng.below(allowed.len());
                        s.click(s.item_at(i, allowed.len()));
                        assert_eq!(s.pane.requests, vec![request(&allowed[i], owner)], "{at}");
                        assert!(s.menus().is_empty(), "{at}");
                        picks += 1;
                    }
                }
                4 => {
                    s.escape();
                    assert!(s.menus().is_empty(), "{at}");
                    assert_eq!(s.pane.requests, vec![], "{at}: dismissing asks for nothing");
                }
                // A left click on a row, or on its chevron (which folds).
                5 if !rows.is_empty() => {
                    let k = rows[rng.below(rows.len())];
                    let spot = if rng.below(2) == 0 { s.chevron(k) } else { s.on(k) };
                    if !menu.is_some_and(|m| m.contains(spot)) {
                        s.click(spot);
                        for r in &s.pane.requests {
                            let row_asks = matches!(r, Request::Focus(_) | Request::OpenNote { .. } | Request::NewNote { .. });
                            assert!(row_asks, "{at}: a click asked {r:?}");
                        }
                    }
                }
                // An agent comes or goes.
                _ => {
                    let i = rng.below(here.len());
                    here[i] = !here[i];
                    let agents = everyone().into_iter().zip(&here).filter(|(_, h)| **h).map(|(a, _)| a).collect();
                    s.agents = Agents::new(agents);
                    s.settle();
                    assert_eq!(s.pane.requests, vec![], "{at}");
                }
            }
            s.pane.requests.clear();
            assert!(s.menus().len() <= 1, "{at}");
            // An agent's menu only under a row with items; a note's has none of its words.
            if let Some(m) = s.menu() {
                let owner = s.owner(m);
                if s.is_note(owner) {
                    assert!(s.labels().is_empty(), "{at}");
                } else {
                    assert!(!s.items_of(owner).is_empty(), "{at}");
                }
            }
        }
    }
    assert!(picks > 20, "only {picks} picks");
}
