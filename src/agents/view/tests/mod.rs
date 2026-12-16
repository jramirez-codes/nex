//! The Agents view's tests: layout and text checked directly, and whole frames run
//! through egui to check what's drawn, where clicks go and how things move. Shared helpers
//! are here; a file for each of the view's:
//!
//! - `card`: what a card works out once per list, and regrouping.
//! - `frame` (`view/mod.rs`): the keys' order, layout caching, clicks, notices, gliding and
//!   fading rows, scrolling.
//! - `layout`: connectors and lines, grid cells, capsules, rows and levels.
//! - `paint`: tiles moving and breathing, their rings, painted connectors.
//! - `reveal`: holding or right-clicking to scroll cut-off lines.
//! - `text`: tags, details and headers.
//! - `viewing`: the "Viewing" mark and its rings.

use super::*;
use crate::agents::group::{Group, Step, groups};
use crate::agents::model::{AgentKey, AgentKind, Source, Team};
use crate::agents::view::layout::{
    CapsuleLayout, Layout, branch_slots, capsule_layout, chevron_center, chevron_hit, indent_cap, layout, pill_rect, row_indent, row_level, row_rect,
    row_text_x, shown_members,
};
use crate::agents::view::paint::{border_for, pipeline_state, team_breathes};
use crate::agents::view::reveal::Held;
use crate::agents::view::text::{card_detail, header_text, member_detail, member_tag, member_tags, member_task, member_word, numbered};
use crate::ui;
use crate::ui::icons;
use crate::ui::theme::white_alpha;
use egui::Pos2;

mod card;
mod frame;
mod layout;
mod paint;
mod reveal;
mod text;
mod viewing;

fn key(n: u64) -> AgentKey {
    AgentKey::Pane(n)
}

fn num(k: AgentKey) -> u64 {
    k.pane().expect("a pane's key")
}

fn agent(pane: u64, parent: Option<u64>) -> Agent {
    Agent {
        pane: key(pane),
        tab: None,
        kind: AgentKind::CLAUDE,
        name: format!("a{pane}"),
        task: None,
        session: None,
        mark: None,
        cwd: None,
        status: Status::Idle,
        since: Instant::now(),
        source: Source::Local,
        team: Team { parent: parent.map(key), role: None, started: pane, sub: false },
    }
}

/// Each row's connector pieces in `list` (its first `shown` rows), as outline text: per row,
/// each piece's level and `├`/`└` for its own connector, `│` for a line running through,
/// `╷` for one leaving from under its tile.
fn outline(list: Rect, g: &Group, shown: usize) -> Vec<String> {
    let column = |x: f32| (0..8).find(|&l| (list.left() + 12.0 + row_indent(l) + 13.0 - x).abs() < 0.01).unwrap();
    let mut rows = vec![String::new(); shown];
    for (r, last) in branch_slots(list, &g.branches(), shown) {
        let i = ((r.top() - list.top()) / ROW_H).floor() as usize;
        let glyph = match (r.width() > 0.0, last, r.top() > list.top() + i as f32 * ROW_H) {
            (true, true, _) => '└',
            (true, false, _) => '├',
            (false, _, true) => '╷',
            (false, _, false) => '│',
        };
        rows[i].push_str(&format!("{}{glyph} ", column(r.left())));
    }
    rows
}

fn pipeline(pane: u64, status: Status) -> Agent {
    Agent { kind: AgentKind::Pipeline, status, ..agent(pane, None) }
}

/// Paints `pane` showing `agents` in an 800×600 window, with `events`.
fn frame(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, events: Vec<egui::Event>) {
    frame_viewing(ctx, pane, agents, time, events, &Viewing::default());
}

/// [`frame`], with `viewing` on screen.
fn frame_viewing(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, events: Vec<egui::Event>, viewing: &Viewing) {
    frame_with(ctx, pane, agents, time, events, viewing, &[]);
}

/// [`frame_viewing`], with host `notes` above the cards.
fn frame_with(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    events: Vec<egui::Event>,
    viewing: &Viewing,
    notes: &[crate::ui::notice::Notice],
) {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        time: Some(*time),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: true, c: &theme, agents, notes, shown_tab: None, viewing });
        });
    });
}

fn click(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, at: Pos2) {
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
        frame(ctx, pane, agents, time, events);
    }
}

/// A helper of card 1 that `nex-host` started as `session`, at `started`.
fn helper(pane: u64, session: &str, role: Option<&str>, started: u64) -> Agent {
    let mut a = agent(pane, Some(1));
    a.name = session.into();
    a.session = Some(session.into());
    a.team.role = role.map(Into::into);
    a.team.started = started;
    a
}

fn sub(pane: u64, kind: Option<&str>, started: u64) -> Agent {
    let mut a = agent(pane, Some(1));
    a.name = "Find where titles are set".into();
    a.task = Some(a.name.clone());
    a.team = Team { parent: Some(key(1)), role: kind.map(Into::into), started, sub: true };
    a
}

/// A finger on `pane` at `at` (`phase`), as egui-winit sends it: a touch with the pointer.
fn touch(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, phase: egui::TouchPhase, at: Pos2) {
    use egui::{Event, PointerButton};
    let mut ev = vec![Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None }];
    match phase {
        egui::TouchPhase::Start => {
            ev.push(Event::PointerMoved(at));
            ev.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
        }
        egui::TouchPhase::Move => ev.push(Event::PointerMoved(at)),
        _ => {
            ev.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
            ev.push(Event::PointerGone);
        }
    }
    frame(ctx, pane, agents, time, ev);
}

/// Where card `key` is drawn in [`frame`]'s window, before any scrolling.
fn card_rect(agents: &Agents, expanded: &HashMap<AgentKey, bool>, id: u64) -> Rect {
    let body = Rect::from_min_max(Pos2::new(0.0, 6.0), Pos2::new(800.0, 600.0));
    let teams = groups(agents);
    let laid = layout(&teams, body.width() - 2.0 * SIDE, expanded);
    laid.cards.iter().find(|(c, _)| c.key() == key(id)).unwrap().1.translate(body.min.to_vec2())
}

fn reveal_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    ctx
}
