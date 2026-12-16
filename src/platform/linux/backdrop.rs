//! The OS's blur behind the see-through window (`background-style = wallpaper`). KDE Wayland
//! blurs through `org_kde_kwin_blur`, and nex reports blur while it holds one for its window.
//! X11, GNOME and wlroots compositors have no blur API: there it reports no blur.
//!
//! eframe doesn't expose its winit window, so this does what winit's `set_blur` does, on its
//! own event queue over winit's connection.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{BindError, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur::{self, OrgKdeKwinBlur};
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::{self, OrgKdeKwinBlurManager};

/// Made by the first `set_backdrop` that wants blur on Wayland, and kept: the blur lasts only
/// as long as its objects do.
static WAYLAND: Mutex<Option<Wayland>> = Mutex::new(None);

struct Wayland {
    conn: Connection,
    queue: EventQueue<State>,
    surface: WlSurface,
    /// `None` when the compositor has no blur.
    manager: Option<OrgKdeKwinBlurManager>,
    blur: Option<OrgKdeKwinBlur>,
}

/// Asks the compositor to blur what is behind the window (`on`), or to stop. Called when the
/// window first draws and whenever `background-style` changes.
pub fn set_backdrop(ctx: &egui::Context, frame: &eframe::Frame, on: bool) {
    let display = frame.display_handle().ok().map(|handle| handle.as_raw());
    let window = frame.window_handle().ok().map(|handle| handle.as_raw());
    set_for_handles(ctx, display, window, on);
}

/// Whether the compositor was asked to blur what is behind the window.
pub fn backdrop_blurred(_ctx: &egui::Context) -> bool {
    lock().as_ref().is_some_and(|wayland| wayland.blur.is_some())
}

fn lock() -> MutexGuard<'static, Option<Wayland>> {
    WAYLAND.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_for_handles(ctx: &egui::Context, display: Option<RawDisplayHandle>, window: Option<RawWindowHandle>, on: bool) {
    let Some((display, surface)) = wayland_pointers(display, window) else { return };
    let mut state = lock();
    if state.is_none() {
        if !on {
            return;
        }
        // SAFETY: the pointers come from eframe's live window, whose display and surface
        // outlive the app, and so these objects.
        match unsafe { Wayland::connect(display, surface) } {
            Ok(wayland) => *state = Some(wayland),
            Err(e) => {
                eprintln!("nex: can't ask for background blur: {e}");
                return;
            }
        }
    }
    if let Some(wayland) = state.as_mut() {
        wayland.set(ctx, on);
    }
}

/// The `wl_display` and the window's `wl_surface`; `None` when not on Wayland.
fn wayland_pointers(display: Option<RawDisplayHandle>, window: Option<RawWindowHandle>) -> Option<(*mut c_void, *mut c_void)> {
    match (display?, window?) {
        (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) => Some((display.display.as_ptr(), window.surface.as_ptr())),
        _ => None,
    }
}

impl Wayland {
    /// # Safety
    ///
    /// `display` must be a live `wl_display` and `surface` a live `wl_surface` on it, both for
    /// as long as the result is used.
    unsafe fn connect(display: *mut c_void, surface: *mut c_void) -> Result<Self, Box<dyn std::error::Error>> {
        // SAFETY: the caller's promise about `display`.
        let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
        // SAFETY: the caller's promise about `surface`; the interface is checked against it.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }?;
        let surface = WlSurface::from_id(&conn, id)?;
        let (globals, queue) = registry_queue_init::<State>(&conn)?;
        let manager = match globals.bind(&queue.handle(), 1..=1, ()) {
            Ok(manager) => Some(manager),
            Err(BindError::NotPresent) => None,
            Err(e) => return Err(e.into()),
        };
        Ok(Self { conn, queue, surface, manager, blur: None })
    }

    fn set(&mut self, ctx: &egui::Context, on: bool) {
        // Drops what has queued up for the registry; winit's thread reads the socket.
        if let Err(e) = self.queue.dispatch_pending(&mut State) {
            eprintln!("nex: background blur: {e}");
        }
        let Some(manager) = &self.manager else { return };
        if on && self.blur.is_none() {
            let blur = manager.create(&self.surface, &self.queue.handle(), ());
            // No region: the whole surface.
            blur.commit();
            self.blur = Some(blur);
        } else if let Some(blur) = self.blur.take_if(|_| !on) {
            manager.unset(&self.surface);
            blur.release();
        } else {
            return;
        }
        if let Err(e) = self.conn.flush() {
            eprintln!("nex: background blur: {e}");
        }
        // The change applies at the surface's next commit, which the next frame makes.
        ctx.request_repaint();
    }
}

/// None of these objects send events nex needs.
struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<OrgKdeKwinBlurManager, ()> for State {
    fn event(_: &mut Self, _: &OrgKdeKwinBlurManager, _: org_kde_kwin_blur_manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<OrgKdeKwinBlur, ()> for State {
    fn event(_: &mut Self, _: &OrgKdeKwinBlur, _: org_kde_kwin_blur::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

#[cfg(test)]
mod tests {
    use std::ptr::NonNull;

    use raw_window_handle::{WaylandDisplayHandle, XlibDisplayHandle, XlibWindowHandle};

    use super::*;

    #[test]
    fn no_blur_without_wayland() {
        let ctx = egui::Context::default();
        assert!(!backdrop_blurred(&ctx));

        let x11_display = RawDisplayHandle::Xlib(XlibDisplayHandle::new(None, 0));
        let x11_window = RawWindowHandle::Xlib(XlibWindowHandle::new(1));
        // A Wayland display without a Wayland window is never dereferenced.
        let wayland_display = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(NonNull::dangling()));
        for on in [true, false] {
            set_for_handles(&ctx, None, None, on);
            set_for_handles(&ctx, Some(x11_display), Some(x11_window), on);
            set_for_handles(&ctx, Some(wayland_display), Some(x11_window), on);
        }
        assert!(!backdrop_blurred(&ctx));
    }
}
