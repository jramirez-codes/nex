//! What a backend re-exports for the things its OS doesn't have (or winit already does).
//!
//! - `desktop`: Linux, macOS and Windows: no soft keyboard, haptics, mic prompt or system bars.
//!   Start here; also queues the `nex://` links a desktop is opened with.
//! - `phone`: Android and iOS: the thin client's missing local processes, apps and window.
//! - `no_dnd`: drag and drop where winit already handles it.
//! - `no_watch`: folder watching where nothing can tell (explorers re-read their folder).

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod desktop;
#[cfg(not(target_os = "linux"))]
pub mod no_dnd;
#[cfg(not(target_os = "linux"))]
pub mod no_watch;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub mod phone;
