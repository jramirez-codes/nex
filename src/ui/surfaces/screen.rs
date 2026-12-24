//! The whole screen, as against the part of it nex lays out in. On a phone the window also
//! covers the status bar, the navigation bar and the keyboard: egui is given only the area
//! they leave free, so nothing lands under them, and what should reach the screen's edges (the
//! dim behind a dialog) asks here how far they are.

use egui::{Context, Id, Pos2, RawInput, Rect};

fn id() -> Id {
    Id::new("nex::whole-screen")
}

/// Keeps nex out from under the system bars: `raw`'s screen becomes the `free` part of the
/// window (`[left, top, right, bottom]` in pixels, see `platform::content_rect_px`), and the
/// whole of it is kept for [`whole`]. `None` leaves the screen as it is (desktop).
pub fn keep_to_free_area(ctx: &Context, raw: &mut RawInput, free: Option<[f32; 4]>) {
    let Some(screen) = raw.screen_rect else { return };
    ctx.data_mut(|d| d.insert_temp(id(), screen));
    let Some([l, t, r, b]) = free else { return };
    let ppp = ctx.pixels_per_point();
    let free = Rect::from_min_max(Pos2::new(l / ppp, t / ppp), Pos2::new(r / ppp, b / ppp)).intersect(screen);
    if free.is_positive() {
        raw.screen_rect = Some(free);
    }
}

/// The whole screen, system bars included; the window on desktop. Painting outside egui's
/// content rect also needs `Painter::set_clip_rect` (`with_clip_rect` can only shrink it).
pub fn whole(ctx: &Context) -> Rect {
    ctx.data(|d| d.get_temp(id())).unwrap_or_else(|| ctx.content_rect())
}
