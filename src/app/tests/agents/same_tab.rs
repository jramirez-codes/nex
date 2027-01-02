//! Opening what an Agents pane lists in the tab on screen (`agents-same-tab-key`, Shift by
//! default): beside the pane last worked in, moved there when it's open in another tab.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::epaint::Shape;
use egui::{Event, Modifiers, Pos2, Rect};

use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use super::probe;
use crate::agents::Request;
use crate::agents::model::{AgentKey, AgentKind, Source, Status, Team, sub_key};
use crate::app::PANE_GAP;
use crate::app::actions::Action;
use crate::app::tests::harness::{DESKTOP, TempDir, TestApp, btn};
use crate::app::workspace::panes::PaneRequest;
use crate::config::{Config, SameTabKey};
use crate::pane::{Axis, PaneId, PaneKind};
use crate::project_notes::Folder;

/// A window with a shell and an Agents pane beside it, the process poll held off: the window,
/// the shell and the Agents pane.
fn window() -> (TestApp, PaneId, PaneId) {
    let mut h = TestApp::new(Config::default(), DESKTOP);
    let agents = h.split_agents_beside_shell();
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    h.frames(2);
    let shell = h.app.tabs[0].root.iter().find(|&p| p != agents).unwrap();
    (h, shell, agents)
}

/// A shell in a tab of its own, which is left shown.
fn other_tab(h: &mut TestApp) -> PaneId {
    h.act(Action::NewTab);
    h.app.focused_pane().unwrap()
}

/// Ask for `request` in the tab on screen, as a Shift+click in Agents pane `agents` does.
fn here(h: &mut TestApp, agents: PaneId, request: Request) {
    h.app.pane_requests.push((agents, PaneRequest::Agents(Request::InThisTab(Box::new(request)))));
    h.frames(2);
}

fn jump(pane: PaneId) -> Request {
    Request::Focus(AgentKey::Pane(pane))
}

/// Where the shown tab's panes are, at rest.
fn rects(h: &TestApp) -> HashMap<PaneId, Rect> {
    let mut out = Vec::new();
    h.app.cur_tab().unwrap().root.layout(h.app.frame.content_area, PANE_GAP, &mut out, &mut Vec::new());
    out.into_iter().collect()
}

/// `new` was split off `old`, which filled `was`: to its right if that was wide, else below.
fn assert_split(h: &TestApp, was: Rect, old: PaneId, new: PaneId) {
    let now = rects(h);
    let (a, b) = (now[&old], now[&new]);
    let whole = a.union(b);
    assert!((whole.min - was.min).length() < 1.5 && (whole.max - was.max).length() < 1.5, "{old} and {new} fill {was:?}, not {whole:?}");
    if was.height() > was.width() {
        assert!(b.top() >= a.bottom(), "below a tall pane");
    } else {
        assert!(b.left() >= a.right(), "to the right of a wide pane");
    }
}

#[test]
fn an_agent_in_another_tab_moves_here_and_its_tab_closes() {
    let (mut h, shell, agents) = window();
    let agent = other_tab(&mut h);
    h.app.focus_pane(shell);
    h.frames(1);
    h.app.focus_pane(agents);
    h.frames(1);
    let (uid, was) = (h.app.cur_tab().unwrap().uid, rects(&h));
    here(&mut h, agents, jump(agent));
    assert_eq!((h.app.tabs.len(), h.app.cur_tab().unwrap().uid), (1, uid));
    assert_eq!(h.app.focused_pane(), Some(agent));
    assert!(h.app.panes.is_terminal(agent));
    assert_split(&h, was[&shell], shell, agent);
    assert_eq!(rects(&h)[&agents], was[&agents], "the Agents pane keeps its place");
}

#[test]
fn the_tab_it_leaves_keeps_its_other_panes() {
    let (mut h, shell, agents) = window();
    let agent = other_tab(&mut h);
    h.act(Action::Split(Axis::Horizontal));
    let stays = h.app.focused_pane().unwrap();
    h.app.focus_pane(shell);
    h.frames(1);
    here(&mut h, agents, jump(agent));
    assert_eq!(h.app.tabs.len(), 2);
    assert_eq!(h.app.tabs[1].root.panes(), [stays]);
    assert!(h.app.tabs[0].contains(agent));
}

#[test]
fn a_plain_click_still_goes_to_its_tab() {
    let (mut h, shell, agents) = window();
    let agent = other_tab(&mut h);
    h.app.focus_pane(shell);
    h.frames(1);
    h.app.pane_requests.push((agents, PaneRequest::Agents(jump(agent))));
    h.frames(2);
    assert_eq!((h.app.tabs.len(), h.app.tabs.shown_tab()), (2, Some(1)));
    assert_eq!(h.app.focused_pane(), Some(agent));
}

#[test]
fn one_here_already_or_pinned_is_only_focused() {
    let (mut h, shell, agents) = window();
    let was = rects(&h);
    h.app.focus_pane(agents);
    h.frames(1);
    here(&mut h, agents, jump(shell));
    assert_eq!((h.app.focused_pane(), rects(&h)), (Some(shell), was));

    h.act(Action::ToggleSticky(shell));
    let other = other_tab(&mut h);
    let was = rects(&h);
    here(&mut h, agents, jump(shell));
    assert_eq!((h.app.focused_pane(), rects(&h)), (Some(shell), was));
    assert!(h.app.is_sticky(shell) && h.app.cur_tab().unwrap().contains(other));
    assert_eq!(h.app.tabs.len(), 2);
}

#[test]
fn it_lands_beside_the_pane_last_worked_in_of_any_kind() {
    let (mut h, shell, agents) = window();
    let agent = other_tab(&mut h);
    h.app.focus_pane(shell);
    h.frames(1);
    h.app.split_explorer(&h.ctx.clone(), shell, Axis::Vertical);
    h.frames(2);
    let files = h.app.focused_pane().unwrap();
    assert_ne!(files, shell);
    h.app.focus_pane(agents);
    h.frames(1);
    let was = rects(&h);
    here(&mut h, agents, jump(agent));
    assert_split(&h, was[&files], files, agent);
}

#[test]
fn a_pinned_agents_pane_is_never_split_and_the_tabs_own_pane_is() {
    let (mut h, _, agents) = window();
    h.act(Action::ToggleSticky(agents));
    let agent = other_tab(&mut h);
    let own = other_tab(&mut h);
    h.app.focus_pane(agents);
    h.frames(1);
    let was = rects(&h);
    here(&mut h, agents, jump(agent));
    assert_eq!(h.app.tabs.len(), 2);
    assert_split(&h, was[&own], own, agent);
    assert_eq!(rects(&h)[&agents], was[&agents]);
}

#[test]
fn it_moves_into_and_out_of_the_agents_tab() {
    let mut h = TestApp::with_tabs(Config::default(), DESKTOP, 2);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let agent = h.app.tabs[1].focused;
    h.act(Action::ToggleAgentsTab);
    let agents = h.app.focused_pane().unwrap();
    here(&mut h, agents, jump(agent));
    assert!(h.app.tabs.home_shown());
    assert_eq!(h.app.tabs.len(), 1);
    assert_eq!(h.app.tabs.home().unwrap().root.panes(), [agents, agent]);

    // And back, into a terminal tab.
    h.act(Action::GotoTab(0));
    here(&mut h, agents, jump(agent));
    assert!(!h.app.tabs.home_shown());
    assert_eq!(h.app.tabs.home().unwrap().root.panes(), [agents]);
    assert!(h.app.tabs[0].contains(agent));
    assert_eq!(h.app.focused_pane(), Some(agent));
}

#[test]
fn a_sub_agent_opens_as_a_split_and_moves_here_the_next_time() {
    let (mut h, shell, agents) = window();
    let lead = probe(shell, Some(0), AgentKind::CLAUDE, "busy");
    let card = sub_key(lead.pane, "s1");
    let sub = crate::agents::model::Probe {
        pane: card,
        source: Source::Sub { lead: lead.pane, id: "s1".into(), pane: None },
        reported: Some(Status::Working),
        team: Team { parent: Some(lead.pane), role: Some("Explore".into()), started: 1, sub: true },
        ..lead.clone()
    };
    let poll = |h: &mut TestApp| h.app.agents.tracker.update(vec![lead.clone(), sub.clone()], Instant::now());
    poll(&mut h);
    let was = rects(&h);
    here(&mut h, agents, Request::Focus(card));
    assert_eq!(h.app.tabs.len(), 1, "no tab of its own");
    let view = h.app.agents.sub_views[&card];
    assert_eq!(h.app.focused_pane(), Some(view));
    assert_split(&h, was[&shell], shell, view);

    let own = other_tab(&mut h);
    poll(&mut h);
    here(&mut h, agents, Request::Focus(card));
    assert_eq!(h.app.tabs.len(), 2);
    assert!(h.app.tabs[1].contains(own) && h.app.tabs[1].contains(view));
    assert!(!h.app.tabs[0].contains(view));
}

#[test]
fn a_note_and_a_new_note_open_as_splits_and_an_open_note_moves_here() {
    let (mut h, shell, agents) = window();
    let dir = TempDir::new("same-tab-note");
    let file = notes::create(dir.path(), "Plan", "first words\n", &Author::You, now_ms()).expect("a note").file;
    let folder = Folder::local(dir.path().to_path_buf());
    let open = || Request::OpenNote { folder: folder.clone(), file: file.clone() };
    let was = rects(&h);
    here(&mut h, agents, open());
    let note = h.app.focused_pane().unwrap();
    assert_eq!((h.app.pane_kind(note), h.app.tabs.len()), (Some(PaneKind::Note), 1));
    assert_split(&h, was[&shell], shell, note);

    let own = other_tab(&mut h);
    here(&mut h, agents, open());
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1, "the same pane");
    assert!(h.app.tabs[1].contains(note) && h.app.tabs[1].contains(own));
    assert!(!h.app.tabs[0].contains(note));

    // The note is the pane last worked in, so the new one goes beside it.
    let was = rects(&h);
    here(&mut h, agents, Request::NewNote { folder: folder.clone() });
    let new = h.app.focused_pane().unwrap();
    assert_eq!((h.app.pane_kind(new), h.app.tabs.len()), (Some(PaneKind::Note), 2));
    assert_split(&h, was[&note], note, new);
}

#[test]
fn the_last_tabs_note_moved_into_the_agents_tab_keeps_the_window_open() {
    let (mut h, shell, _) = window();
    h.act(Action::ToggleAgentsTab);
    let agents = h.app.focused_pane().unwrap();
    let dir = TempDir::new("same-tab-last");
    let file = notes::create(dir.path(), "Plan", "first words\n", &Author::You, now_ms()).expect("a note").file;
    let note = h.open_note(agents, dir.path(), file.clone());
    let with_shell = h.app.tabs.iter().position(|t| t.contains(shell)).unwrap();
    h.app.close_tab(with_shell);
    h.act(Action::ToggleAgentsTab);
    assert!(h.app.tabs.home_shown());
    assert_eq!(h.app.tabs.len(), 1, "only the note's tab is left");

    let open = Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file };
    h.app.pane_requests.push((agents, PaneRequest::Agents(Request::InThisTab(Box::new(open)))));
    for _ in 0..3 {
        let out = h.frame(vec![]);
        let closes = out.viewport_output.values().flat_map(|v| &v.commands).any(|c| *c == egui::ViewportCommand::Close);
        assert!(!closes, "the window stays open");
    }
    assert!(h.app.tabs.is_empty() && h.app.tabs.home_shown());
    assert_eq!(h.app.focused_pane(), Some(note));
}

/// Where `text` is painted.
fn text_at(h: &mut TestApp, text: &str) -> Pos2 {
    fn find(shape: &Shape, text: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text().contains(text) => Some(t.visual_bounding_rect().center()),
            Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    h.frame(vec![]).shapes.iter().find_map(|s| find(&s.shape, text)).unwrap_or_else(|| panic!("{text} isn't painted"))
}

/// A click on the card of an agent in another tab, with `held` down and the key set to `key`:
/// whether the agent is in the first tab then.
fn clicked_here(key: SameTabKey, held: Modifiers) -> bool {
    let (mut h, shell, _) = window();
    h.app.cfg.agents_same_tab_key = key;
    let agent = other_tab(&mut h);
    h.app.focus_pane(shell);
    h.app.agents.tracker.update(vec![probe(agent, Some(1), AgentKind::CLAUDE, "busy")], Instant::now());
    h.frames(30);
    let at = text_at(&mut h, "Refactor the session reader");
    for events in [vec![Event::PointerMoved(at)], vec![btn(at, true)], vec![btn(at, false)], vec![]] {
        let mut input = h.input(events);
        input.modifiers = held;
        h.frame_with(input);
    }
    h.frames(2);
    assert_eq!(h.app.focused_pane(), Some(agent), "either way it has the focus");
    h.app.tabs[0].contains(agent)
}

#[test]
fn the_configured_key_held_while_clicking_a_card_brings_it_here() {
    assert!(clicked_here(SameTabKey::Shift, Modifiers::SHIFT));
    assert!(!clicked_here(SameTabKey::Shift, Modifiers::NONE));
    assert!(clicked_here(SameTabKey::Alt, Modifiers::ALT));
    assert!(!clicked_here(SameTabKey::Alt, Modifiers::SHIFT));
    assert!(!clicked_here(SameTabKey::None, Modifiers::SHIFT));
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

/// Whatever was split, pinned, zoomed and shown before: what is asked for here ends up in the
/// tab on screen, focused, in one tab only (or still pinned); no pane is lost, no other pane
/// changes tabs, the tab it left closes only when empty, and the Agents pane isn't split while
/// the tab has another pane of its own.
#[test]
fn whatever_is_done_first_it_ends_up_here_and_nothing_else_moves() {
    for seed in 1..=12_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut h, _, agents) = window();
        other_tab(&mut h);
        other_tab(&mut h);
        let mut moved = 0;
        for i in 0..40 {
            let Some(shown) = h.app.cur_tab() else { panic!("seed {seed}, step {i}: no tab") };
            let panes = shown.root.panes();
            let any = panes[rng.below(panes.len())];
            let total = h.app.tabs.all().map(|t| t.root.panes().len()).sum::<usize>();
            match rng.below(9) {
                0 if h.app.tabs.len() < 4 => h.act(Action::NewTab),
                1 if total < 14 => h.act(Action::Split(if rng.below(2) == 0 { Axis::Horizontal } else { Axis::Vertical })),
                2 => h.act(Action::ToggleSticky(any)),
                3 => h.act(Action::ToggleZoomPane(any)),
                4 => h.act(Action::ToggleAgentsTab),
                5 | 6 => {
                    let tab = rng.below(h.app.tabs.len().max(1));
                    h.act(Action::GotoTab(tab));
                }
                _ => h.act(Action::FocusPane(any)),
            }
            let agents = h.app.cur_tab().unwrap().root.iter().find(|p| h.app.pane_kind(*p) == Some(PaneKind::Agents)).unwrap_or(agents);
            let terminals: Vec<PaneId> = {
                let mut all: Vec<PaneId> = h.app.panes.terminals().map(|(id, _)| id).collect();
                all.sort_unstable();
                all
            };
            let item = terminals[rng.below(terminals.len())];
            let said = format!("seed {seed}, step {i}, pane {item}");

            let (uid, was_here) = (h.app.cur_tab().unwrap().uid, h.app.cur_tab().unwrap().contains(item));
            let pinned = h.app.is_sticky(item);
            let before: Vec<(u64, Vec<PaneId>)> = h.app.tabs.all().map(|t| (t.uid, t.root.panes())).collect();
            let was = rects(&h);
            here(&mut h, agents, jump(item));

            let tab = h.app.cur_tab().unwrap();
            assert_eq!((tab.uid, tab.focused, tab.zoomed), (uid, item, false), "{said}");
            let now = rects(&h);
            if was_here {
                assert_eq!(now, was, "{said}: only focused");
            } else {
                moved += 1;
                let own = |p: &PaneId| !h.app.is_sticky(*p) && h.app.pane_kind(*p) != Some(PaneKind::Agents);
                if let (Some(a), Some(b)) = (was.get(&agents), now.get(&agents))
                    && was.keys().any(own)
                {
                    assert_eq!(a, b, "{said}: the Agents pane was split");
                }
            }
            if !pinned {
                assert_eq!(h.app.tabs.all().filter(|t| t.contains(item)).count(), 1, "{said}: in one tab");
            }
            for (tab_uid, mut panes) in before {
                if tab_uid != uid {
                    panes.retain(|p| *p != item || pinned);
                }
                let left = h.app.tabs.all().find(|t| t.uid == tab_uid);
                if panes.iter().all(|p| h.app.is_sticky(*p)) {
                    assert!(left.is_none() || tab_uid == uid, "{said}: an empty tab stayed");
                    continue;
                }
                let left = left.unwrap_or_else(|| panic!("{said}: tab {tab_uid} is gone"));
                assert!(panes.iter().all(|p| left.contains(*p)), "{said}: tab {tab_uid} lost a pane");
            }
        }
        assert!(moved > 3, "seed {seed} moved only {moved}");
    }
}
