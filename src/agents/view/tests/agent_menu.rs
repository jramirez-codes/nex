//! An agent's right-click menu: which items each row has, where it opens, what each item asks
//! for and what closes it. The screen here is tall, so every kind of row is on it at once.

use super::frame::{context, laid};
use super::project_notes::{DIR, library};
use super::*;
use crate::agents::model::{Agents, Traffic, Viewing, sub_key};
use crate::agents::view::list::agent_menu::{Item, items};
use crate::agents::view::rows::{Row, RowKind};
use crate::agents::{Request, Target};
use crate::project_notes::Folder;
use egui::{Event, Key, Modifiers, PointerButton, Rect, Vec2};
use std::path::PathBuf;

const LOCAL: u64 = 1;
const DAEMON: u64 = 2;
const HELPER: u64 = 3;
const REMOTE: u64 = 4;
const PIPE: u64 = 5;
const STAGE: u64 = 6;

fn sub_agent() -> AgentKey {
    sub_key(key(LOCAL), "s1")
}

fn daemon(a: Agent) -> Agent {
    Agent { source: Source::Daemon { session: format!("d{}", a.team.started), pane: None, asleep: false }, ..a }
}

/// One of every kind of agent; the Local and Daemon ones are in the folder with notes.
fn everyone() -> Vec<Agent> {
    let in_dir = |a: Agent| Agent { cwd: Some(PathBuf::from(DIR)), ..a };
    let target = crate::remote::SshTarget { opts: vec![], destination: "example-host".into() };
    let remote = Source::Remote { host: "example-host".into(), target, session: "s1".into(), pane: None, asleep: false };
    let lead = sub_agent();
    vec![
        in_dir(agent(LOCAL, None)),
        in_dir(daemon(agent(DAEMON, None))),
        daemon(agent(HELPER, Some(DAEMON))),
        Agent { source: remote, ..agent(REMOTE, None) },
        daemon(pipeline(PIPE, Status::Working)),
        daemon(agent(STAGE, Some(PIPE))),
        Agent { pane: lead, source: Source::Sub { lead: key(LOCAL), id: "s1".into(), pane: None }, ..sub(7, None, 7) },
    ]
}

struct Stage {
    ctx: egui::Context,
    pane: AgentsPane,
    agents: Agents,
    lib: Library,
    time: f64,
    viewing: Viewing,
    /// The modifier keys held down.
    held: Modifiers,
}

impl Stage {
    /// Every card open, settled. No agent is on screen, so the Notes groups are folded.
    fn new() -> Stage {
        let viewing = Viewing { panes: vec![], primary: None, pinned: vec![] };
        let agents = Agents::new(everyone());
        let mut s = Stage { ctx: context(false), pane: AgentsPane::new(), agents, lib: library(), time: 0.0, viewing, held: Modifiers::NONE };
        s.pane.expanded.extend([LOCAL, DAEMON, PIPE].map(key));
        s.settle();
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.05;
        let theme = Theme::from_config(&crate::config::Config::default());
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 1600.0));
        let input = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), events, modifiers: self.held, ..Default::default() };
        let Stage { ctx, pane, agents, lib, viewing, .. } = self;
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                let args = PaintArgs {
                    pane: 1,
                    focused: true,
                    c: &theme,
                    agents,
                    traffic: &Traffic::default(),
                    notes: &[],
                    viewing,
                    project_notes: lib,
                    open_note: None,
                };
                pane.paint(ui, ui.painter(), rect, args);
            });
        })
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.frame(vec![]);
        }
    }

    fn press(&mut self, at: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            self.frame(events);
        }
        self.settle();
    }

    fn click(&mut self, at: Pos2) {
        self.press(at, PointerButton::Primary);
    }

    fn right_click(&mut self, at: Pos2) {
        self.press(at, PointerButton::Secondary);
    }

    fn escape(&mut self) {
        let key = |pressed| Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        self.frame(vec![key(true)]);
        self.frame(vec![key(false)]);
        self.settle();
    }

    /// A finger held at `at` for a second and lifted.
    fn long_touch(&mut self, at: Pos2) {
        let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None };
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![touch(egui::TouchPhase::Start), Event::PointerMoved(at), button(true)]);
        for _ in 0..20 {
            self.frame(vec![touch(egui::TouchPhase::Move), Event::PointerMoved(at)]);
        }
        self.frame(vec![touch(egui::TouchPhase::End), button(false)]);
        self.settle();
    }

    /// Where the open menus are: the popups' layer.
    fn menus(&self) -> Vec<Rect> {
        self.ctx.memory(|m| {
            let layers = m.areas().visible_layer_ids();
            layers.iter().filter(|l| l.order == egui::Order::Foreground).filter_map(|l| m.area_rect(l.id)).collect()
        })
    }

    fn menu(&self) -> Option<Rect> {
        self.menus().first().copied()
    }

    /// The menu's words, top to bottom.
    fn labels(&mut self) -> Vec<String> {
        let Some(menu) = self.menu() else { return Vec::new() };
        let out = self.frame(vec![]);
        let mut found: Vec<(f32, String)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if menu.contains(t.pos) && s.clip_rect.intersects(menu) => Some((t.pos.y, t.galley.text().to_string())),
                _ => None,
            })
            .filter(|(_, t)| t == "Spawn sub-agent" || t == "New note" || t.starts_with("Delete "))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, t)| t).collect()
    }

    /// The middle of item `i` of `n` in the open menu.
    fn item_at(&self, i: usize, n: usize) -> Pos2 {
        let menu = self.menu().expect("a menu");
        Pos2::new(menu.center().x, menu.top() + menu.height() * (i as f32 + 0.5) / n as f32)
    }

    /// The keys of the rows drawn, on screen.
    fn shown(&self) -> Vec<AgentKey> {
        self.pane.targets.iter().map(|(Target::Row(k), _)| *k).collect()
    }

    fn rect(&self, k: AgentKey) -> Rect {
        let r = self.pane.targets.iter().find(|(t, _)| *t == Target::Row(k)).expect("a stop").1;
        r.translate(Vec2::new(0.0, self.pane.view.inset - self.pane.scroll.pos))
    }

    /// A spot on the row of `k` that is no chevron's.
    fn on(&self, k: AgentKey) -> Pos2 {
        self.rect(k).left_top() + Vec2::new(150.0, 15.0)
    }

    /// Where the row of `k` has its chevron, or a note its ⋮.
    fn chevron(&self, k: AgentKey) -> Pos2 {
        let l = laid(&self.pane);
        let at = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == k).expect("placed");
        let r = self.rect(k);
        Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
    }

    /// Whose menu `menu` is: the row whose anchor it hangs under, right edges together.
    fn owner(&self, menu: Rect) -> AgentKey {
        let under = |k: &AgentKey| {
            let at = self.chevron(*k);
            (menu.right() - (at.x + 16.0)).abs() < 1.0 && (menu.top() - (at.y + 20.0)).abs() < 1.0
        };
        self.shown().into_iter().find(under).expect("a menu under a row")
    }

    /// Whether the row of `k` is a note's, whose own ⋮ menu a right click opens.
    fn is_note(&self, k: AgentKey) -> bool {
        laid(&self.pane).rows.rows.iter().any(|r| r.key() == k && r.kind == RowKind::Note)
    }

    /// The items the row of `k` has.
    fn items_of(&self, k: AgentKey) -> Vec<Item> {
        let l = laid(&self.pane);
        let i = l.rows.rows.iter().position(|r| r.key() == k).expect("a row");
        items(&l.rows.rows[i], l.rows.new_note_folder(i))
    }
}

fn folder() -> Folder {
    Folder::local(PathBuf::from(DIR))
}

fn request(item: &Item, key: AgentKey) -> Request {
    match item {
        Item::SpawnSub => Request::SpawnSub(key),
        Item::NewNote(folder) => Request::NewNote { folder: folder.clone() },
        Item::Delete => Request::Dismiss(key),
    }
}

#[test]
fn each_kind_of_row_has_its_items() {
    let s = Stage::new();
    let l = laid(&s.pane);
    let row = |k: AgentKey| -> &Row { l.rows.rows.iter().find(|r| r.key() == k).expect("a row") };
    let (note, spawn, delete) = (Item::NewNote(folder()), Item::SpawnSub, Item::Delete);
    let cases: [(AgentKey, Vec<Item>, Vec<Item>); 7] = [
        (key(LOCAL), vec![delete.clone()], vec![note.clone(), delete.clone()]),
        (key(DAEMON), vec![spawn.clone(), delete.clone()], vec![spawn.clone(), note.clone(), delete.clone()]),
        (key(HELPER), vec![spawn.clone(), delete.clone()], vec![spawn.clone(), note.clone(), delete.clone()]),
        (key(REMOTE), vec![spawn.clone(), delete.clone()], vec![spawn.clone(), note.clone(), delete.clone()]),
        (key(PIPE), vec![delete.clone()], vec![note.clone(), delete.clone()]),
        (key(STAGE), vec![spawn.clone(), delete.clone()], vec![spawn, note, delete]),
        (sub_agent(), vec![], vec![]),
    ];
    for (k, without, with) in cases {
        assert_eq!(items(row(k), None), without, "{k:?}");
        assert_eq!(items(row(k), Some(folder())), with, "{k:?} with a folder");
    }
    let notes: Vec<_> = l.rows.rows.iter().filter(|r| r.note.is_some()).collect();
    assert!(notes.iter().any(|r| r.kind == RowKind::NotesGroup), "there are notes rows");
    for r in notes {
        assert!(items(r, None).is_empty() && items(r, Some(folder())).is_empty());
    }
}

#[test]
fn a_right_click_opens_the_rows_menu_and_rows_with_no_items_have_none() {
    let mut s = Stage::new();
    for k in s.shown() {
        let expected = s.items_of(k);
        s.right_click(s.on(k));
        assert_eq!(s.menus().len(), usize::from(!expected.is_empty()), "{k:?}");
        let labels: Vec<&str> = expected
            .iter()
            .map(|i| match i {
                Item::SpawnSub => "Spawn sub-agent",
                Item::NewNote(_) => "New note",
                Item::Delete if k == key(PIPE) => "Delete pipeline…",
                Item::Delete => "Delete agent…",
            })
            .collect();
        assert_eq!(s.labels(), labels, "{k:?}");
        if let Some(menu) = s.menu() {
            assert_eq!(s.owner(menu), k);
            assert_eq!(s.pane.selected, Some(k), "the keyboard follows");
        }
        assert!(s.pane.requests.is_empty(), "opening it asks for nothing");
        s.escape();
        assert!(s.menus().is_empty());
    }
}

#[test]
fn a_second_right_click_leaves_only_that_rows_menu() {
    let mut s = Stage::new();
    for (first, second) in [(LOCAL, REMOTE), (REMOTE, LOCAL), (PIPE, STAGE), (STAGE, DAEMON)] {
        s.right_click(s.on(key(first)));
        let open = s.menu().expect("a menu");
        // A spot on the second row that the first's menu doesn't cover.
        let at = s.rect(key(second)).left_top() + Vec2::new(30.0, 15.0);
        assert!(!open.contains(at));
        s.right_click(at);
        assert_eq!(s.menus().len(), 1);
        assert_eq!(s.owner(s.menu().expect("a menu")), key(second));
        s.escape();
    }
}

#[test]
fn a_right_click_on_the_same_row_again_closes_its_menu() {
    let mut s = Stage::new();
    s.right_click(s.on(key(LOCAL)));
    s.right_click(s.chevron(key(LOCAL)));
    assert!(s.menus().is_empty());
    assert!(s.pane.requests.is_empty());
}

#[test]
fn the_menu_opens_where_a_notes_menu_does_wherever_the_row_was_clicked() {
    let mut s = Stage::new();
    // Where a note's menu hangs, from its row's ⋮.
    s.pane.notes_open.insert(folder(), true);
    s.settle();
    let note = s.shown().into_iter().find(|k| laid(&s.pane).rows.rows.iter().any(|r| r.key() == *k && r.kind == RowKind::Note)).expect("a note");
    s.right_click(s.on(note));
    let menu = s.menu().expect("the note's menu");
    let more = s.chevron(note);
    let from_note = Vec2::new(menu.right() - more.x, menu.top() - more.y);
    s.escape();
    for k in [key(LOCAL), key(DAEMON), key(PIPE)] {
        let r = s.rect(k);
        for at in [r.left_top() + Vec2::new(8.0, 6.0), r.center(), r.right_bottom() - Vec2::new(8.0, 6.0)] {
            s.right_click(at);
            let menu = s.menu().expect("a menu");
            let anchor = s.chevron(k);
            let off = Vec2::new(menu.right() - anchor.x, menu.top() - anchor.y) - from_note;
            assert!(off.length() < 0.6, "{k:?} at {at:?}: {off:?}");
            s.escape();
        }
    }
}

#[test]
fn a_right_click_on_the_chevron_opens_the_menu_and_folds_nothing() {
    let mut s = Stage::new();
    for k in [key(LOCAL), key(DAEMON), key(PIPE)] {
        let open = s.pane.expanded.clone();
        s.right_click(s.chevron(k));
        assert_eq!(s.owner(s.menu().expect("a menu")), k);
        assert_eq!(s.pane.expanded, open);
        assert!(s.pane.requests.is_empty());
        s.escape();
    }
}

#[test]
fn each_item_pushes_exactly_its_request() {
    let rows = [key(LOCAL), key(DAEMON), key(HELPER), key(REMOTE), key(PIPE), key(STAGE)];
    let mut picked = Vec::new();
    for k in rows {
        let n = Stage::new().items_of(k).len();
        for i in 0..n {
            let mut s = Stage::new();
            let item = s.items_of(k)[i].clone();
            s.right_click(s.on(k));
            s.click(s.item_at(i, n));
            assert_eq!(s.pane.requests, vec![request(&item, k)], "{k:?} {item:?}");
            assert!(s.menus().is_empty(), "a pick closes it");
            picked.push(item);
        }
    }
    for item in [Item::SpawnSub, Item::NewNote(folder()), Item::Delete] {
        assert!(picked.contains(&item), "{item:?} was tried");
    }
}

#[test]
fn new_note_opens_the_card_and_its_notes() {
    let mut s = Stage::new();
    s.pane.expanded.clear();
    s.settle();
    s.right_click(s.on(key(LOCAL)));
    let n = s.items_of(key(LOCAL)).len();
    s.click(s.item_at(0, n));
    assert_eq!(s.pane.requests, vec![Request::NewNote { folder: folder() }]);
    assert!(s.pane.expanded.contains(&key(LOCAL)));
    assert_eq!(s.pane.notes_open.get(&folder()), Some(&true));
}

#[test]
fn new_note_with_shift_held_asks_for_this_tab_and_the_other_items_dont() {
    for (i, item) in Stage::new().items_of(key(LOCAL)).iter().enumerate() {
        let mut s = Stage::new();
        s.right_click(s.on(key(LOCAL)));
        s.held = Modifiers::SHIFT;
        let n = s.items_of(key(LOCAL)).len();
        s.click(s.item_at(i, n));
        let plain = request(item, key(LOCAL));
        let want = if matches!(item, Item::NewNote(_)) { Request::InThisTab(Box::new(plain)) } else { plain };
        assert_eq!(s.pane.requests, vec![want]);
    }
}

#[test]
fn a_long_touch_opens_nothing() {
    let mut s = Stage::new();
    for k in [key(LOCAL), key(DAEMON)] {
        s.long_touch(s.on(k));
        assert!(s.menus().is_empty());
        s.long_touch(s.chevron(k));
        assert!(s.menus().is_empty());
    }
}

#[test]
fn a_left_click_jumps_and_a_click_elsewhere_or_escape_closes_with_no_request() {
    let mut s = Stage::new();
    s.click(s.on(key(REMOTE)));
    assert!(s.menus().is_empty());
    assert_eq!(std::mem::take(&mut s.pane.requests), vec![Request::Focus(key(REMOTE))]);
    // A left click where the menu's anchor is toggles nothing either.
    s.click(s.chevron(key(REMOTE)));
    assert!(s.menus().is_empty());
    s.pane.requests.clear();
    s.right_click(s.on(key(LOCAL)));
    s.click(Pos2::new(5.0, 1590.0));
    assert!(s.menus().is_empty());
    s.right_click(s.on(key(LOCAL)));
    s.escape();
    assert!(s.menus().is_empty());
    assert!(s.pane.requests.is_empty());
}

#[test]
fn unfold_opens_the_card_a_row_is_in() {
    let mut s = Stage::new();
    for (k, card) in [(key(HELPER), key(DAEMON)), (key(REMOTE), key(REMOTE)), (sub_agent(), key(LOCAL))] {
        s.pane.expanded.clear();
        s.settle();
        s.pane.unfold(k);
        assert_eq!(s.pane.expanded.iter().copied().collect::<Vec<_>>(), vec![card], "{k:?}");
    }
}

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
