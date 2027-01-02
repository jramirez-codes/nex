//! The Agents view's tests: rows, text and layout checked directly, and whole frames run
//! through egui to check what's drawn, where clicks go and how things move. Shared helpers
//! are here; a file for each of the view's:
//!
//! - `agent_menu`: an agent's right-click menu.
//! - `rows`: what the list's rows show, worked out once per list.
//! - `text`: the rows' words.
//! - `layout`: sections, rows, groups, separators and connectors.
//! - `connectors`: the connectors' pieces tied to their rows, and placed as the rows move.
//! - `paint`: rows, badges and step bars as painted.
//! - `blob`: the liquid blob badge: which rows have it, how it moves and how it's drawn.
//! - `frame` (`view/mod.rs`): whole frames — keys and clicks, motion and caching, cards,
//!   widths, the selection's glass, connectors, teams, notices and scrolling, a file each.
//! - `glass`: the selection's glass gliding to every kind of row, asleep agents' too.
//! - `project_notes`: the Notes group in a local agent's card.
//! - `perf`: what a frame saves (the pulse's repaints, caches), pinned.
//! - `reveal`: holding or right-clicking to scroll cut-off lines.
//! - `viewing`: what's on screen, and teams opening for it.

use super::*;
use std::collections::HashMap;
use std::time::Instant;

use crate::agents::model::{Agent, AgentKey, AgentKind, Source, Status, Team};
use crate::project_notes::Library;
use egui::Pos2;

mod agent_menu;
mod blob;
mod connectors;
mod frame;
mod glass;
mod layout;
mod paint;
mod perf;
mod project_notes;
mod reveal;
mod rows;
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
        finished: Instant::now(),
        source: Source::Local,
        team: Team { parent: parent.map(key), role: None, started: pane, sub: false },
    }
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
    notes: &[crate::ui::overlays::notice::Notice],
) {
    frame_library(ctx, pane, agents, time, events, viewing, notes, &Library::new(), None);
}

/// [`frame_with`], with the folders' project `library` and the note `open` in a note pane.
#[allow(clippy::too_many_arguments)]
fn frame_library(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    events: Vec<egui::Event>,
    viewing: &Viewing,
    notes: &[crate::ui::overlays::notice::Notice],
    library: &Library,
    open: Option<(&crate::project_notes::Folder, &str)>,
) {
    frame_input(ctx, pane, agents, time, events, viewing, notes, library, open, egui::Modifiers::NONE);
}

#[allow(clippy::too_many_arguments)]
fn frame_input(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    events: Vec<egui::Event>,
    viewing: &Viewing,
    notes: &[crate::ui::overlays::notice::Notice],
    library: &Library,
    open: Option<(&crate::project_notes::Folder, &str)>,
    modifiers: egui::Modifiers,
) {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        time: Some(*time),
        events,
        modifiers,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(
                ui,
                ui.painter(),
                rect,
                PaintArgs {
                    pane: 1,
                    focused: true,
                    c: &theme,
                    agents,
                    traffic: &Traffic::default(),
                    notes,
                    viewing,
                    project_notes: library,
                    open_note: open,
                },
            );
        });
    });
}

/// A frame of `pane` with the folders' project `library`, the keys `held` down.
#[allow(clippy::too_many_arguments)]
fn frame_held(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    events: Vec<egui::Event>,
    held: egui::Modifiers,
    viewing: &Viewing,
    library: &Library,
) {
    frame_input(ctx, pane, agents, time, events, viewing, &[], library, None, held);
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

fn reveal_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::motion::glide::set_animations(&ctx, true);
    ctx
}
