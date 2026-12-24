//! Where something was painted over the window without an egui `Area` (a toast): egui doesn't know
//! it is there and lets presses through, so what must not be pressed through it (a note's Run
//! button) asks here. Each one says where it is every time it paints.

use egui::{Context, Id, Rect};

/// Every overlay's rect, and the egui pass that painted it.
#[derive(Clone, Default)]
struct Painted(Vec<(Id, Rect, u64)>);

/// Whether what `pass` painted is still on screen at `now`.
fn current(pass: u64, now: u64) -> bool {
    now <= pass + 1
}

/// The edit menu's id here, whichever pane it is over.
pub const EDIT_MENU: &str = "edit-menu";

/// The overlay `id` has just painted itself over `rect`.
pub fn note(ctx: &Context, id: &str, rect: Rect) {
    let (id, pass) = (Id::new(id), ctx.cumulative_pass_nr());
    ctx.data_mut(|d| {
        let all = &mut d.get_temp_mut_or_default::<Painted>(Id::NULL).0;
        all.retain(|&(other, _, at)| other != id && current(at, pass));
        all.push((id, rect, pass));
    });
}

/// The overlays on screen: those painted this pass or the one before (one painted after whoever
/// asks has not painted yet this pass).
fn on_screen(ctx: &Context) -> impl Iterator<Item = (Id, Rect)> {
    let now = ctx.cumulative_pass_nr();
    let all = ctx.data_mut(|d| d.get_temp::<Painted>(Id::NULL)).unwrap_or_default();
    all.0.into_iter().filter(move |&(_, _, pass)| current(pass, now)).map(|(id, rect, _)| (id, rect))
}

/// Where the overlays on screen are.
pub fn rects(ctx: &Context) -> Vec<Rect> {
    on_screen(ctx).map(|(_, rect)| rect).collect()
}

/// Whether the overlay `id` is on screen.
pub fn shown(ctx: &Context, id: &str) -> bool {
    on_screen(ctx).any(|(other, _)| other == Id::new(id))
}
