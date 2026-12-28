//! Whole frames, and the helpers every file here shares (the context, settling, row positions).
//! Start with these helpers; a file for each thing tested:
//!
//! - `keys`: keys and clicks.
//! - `motion`: gliding, fading, rows and layout kept between frames.
//! - `cards`: whole names and titles, section headers and icons.
//! - `widths`: every width's lines, heights and rhythm.
//! - `drawn`: helpers that read the drawn shapes.
//! - `glass`: the selection's glass, where it sits, glides, opens and fades.
//! - `highlight`: only the viewed agent is highlighted, until a key moves the keyboard.
//! - `teams`: teams, their members, and the helpers and runs drawn under an agent.
//! - `connectors`: the connectors moving with their rows as a team opens and closes.
//! - `notices`: host notices above the list, dismissing and swiping them.
//! - `scroll`: the wheel, the scrollbar and a card's border at the list's edge.

use super::*;
use crate::agents::{Request, Target};
use crate::ui::motion::glide::set_animations;

mod cards;
mod connectors;
mod drawn;
mod glass;
mod highlight;
mod keys;
mod motion;
mod notices;
mod scroll;
mod teams;
mod widths;

pub(super) use drawn::{card_rects, close, glasses_on, header_ink_tops, selection_fills};
use drawn::{drawn_texts, texts_at};

/// An egui context with fonts and animations `on` or off.
pub(super) fn context(on: bool) -> egui::Context {
    let ctx = reveal_ctx();
    set_animations(&ctx, on);
    ctx
}

/// Frames until nothing moves any more (a second's worth).
pub(super) fn settle(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) {
    for _ in 0..24 {
        frame(ctx, pane, agents, time, vec![]);
    }
}

/// Where a member row `k`'s highlight and glass go (see `paint::member_rect`).
pub(super) fn member_glass(pane: &AgentsPane, k: u64) -> Rect {
    let l = laid(pane);
    let last = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(k)).is_some_and(|p| p.last);
    crate::agents::view::paint::member_rect(row_rect(pane, k), last)
}

/// The layout the pane last drew.
pub(super) fn laid(pane: &AgentsPane) -> Arc<LaidOut> {
    Arc::clone(pane.view.laid.as_ref().expect("painted"))
}

/// Where the row of `k` is on screen (the body starts at the pane's top, and its content below
/// the notices).
pub(super) fn row_rect(pane: &AgentsPane, k: u64) -> Rect {
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key(k))).expect("a stop").1;
    r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos))
}

/// A point on the row of `k` clear of its chevron and links.
pub(super) fn on_row(pane: &AgentsPane, k: u64) -> Pos2 {
    row_rect(pane, k).left_top() + Vec2::new(120.0, 20.0)
}

/// Where the row of `k`'s chevron is.
pub(super) fn chevron(pane: &AgentsPane, k: u64) -> Pos2 {
    let l = laid(pane);
    let at = l.rows.find(key(k)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("shown");
    let r = row_rect(pane, k);
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// The keys of the rows in the order the pane's stops go.
pub(super) fn stops(pane: &AgentsPane) -> Vec<u64> {
    pane.targets.iter().map(|(Target::Row(k), _)| num(*k)).collect()
}

/// Where the row of `k` is drawn now, in content coordinates.
pub(super) fn drawn_y(pane: &AgentsPane, time: f64, k: u64) -> f32 {
    pane.view.motion.rows.get(&key(k)).expect("drawn").y(time)
}

pub(super) fn with_status(mut a: Agent, status: Status) -> Agent {
    a.status = status;
    a
}

/// [`frame_with`] in a window `width` wide, returning the shapes drawn.
pub(super) fn frame_wide(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, width: f32) -> Vec<egui::epaint::ClippedShape> {
    frame_wide_with(ctx, pane, agents, time, width, &[])
}

/// [`frame_wide`], with host `notes` above the cards.
pub(super) fn frame_wide_with(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    width: f32,
    notes: &[crate::ui::overlays::notice::Notice],
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))), time: Some(*time), ..Default::default() };
    let viewing = Viewing::default();
    ctx.run(input, |ctx| {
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
                    viewing: &viewing,
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    })
    .shapes
}

/// Enough agents that their rows overflow [`frame`]'s window, and a pane that has drawn
/// them once.
pub(super) fn overflowing(ctx: &egui::Context, time: &mut f64) -> (Agents, AgentsPane) {
    let agents = Agents::new((1..40).map(|p| agent(p, None)).collect());
    let mut pane = AgentsPane::new();
    frame(ctx, &mut pane, &agents, time, vec![]);
    (agents, pane)
}
