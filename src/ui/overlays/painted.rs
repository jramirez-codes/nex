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

/// The overlay `id` has just painted itself over `rect`.
pub fn note(ctx: &Context, id: &str, rect: Rect) {
    let (id, pass) = (Id::new(id), ctx.cumulative_pass_nr());
    ctx.data_mut(|d| {
        let all = &mut d.get_temp_mut_or_default::<Painted>(Id::NULL).0;
        all.retain(|&(other, _, at)| other != id && current(at, pass));
        all.push((id, rect, pass));
    });
}

/// Where the overlays on screen are: those painted this pass or the one before (one painted after
/// whoever asks has not painted yet this pass).
pub fn rects(ctx: &Context) -> Vec<Rect> {
    let now = ctx.cumulative_pass_nr();
    let all = ctx.data_mut(|d| d.get_temp::<Painted>(Id::NULL)).unwrap_or_default();
    all.0.into_iter().filter(|&(_, _, pass)| current(pass, now)).map(|(_, rect, _)| rect).collect()
}
