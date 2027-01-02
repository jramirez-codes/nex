//! The OS suspending the app (a phone's user left it), noted for the app to ask about: egui
//! passes on no event for it.

use std::cell::Cell;

thread_local! {
    /// The app was suspended since [`take_suspended`] last asked. The event loop and the frames
    /// it draws share one thread.
    static SUSPENDED: Cell<bool> = const { Cell::new(false) };
}

/// The app is being suspended (see `winit_app`).
pub fn note_suspended() {
    SUSPENDED.set(true);
}

/// Whether the app was suspended since the last call.
pub fn take_suspended() -> bool {
    SUSPENDED.take()
}
