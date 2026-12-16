//! Linux backend for `platform::Dnd`: drag and drop with other Wayland clients (another nex
//! window, a file manager, a browser).
//!
//! winit 0.30 has no drag and drop on Wayland (only on X11), so nex talks to the compositor
//! itself. It shares winit's connection but has its own event queue, dispatched on a
//! background thread:
//!
//! - **Out:** an explorer drag that leaves the window becomes a compositor drag of
//!   `text/uri-list` (`start_drag`), with the dragged icon on a surface of its own so it
//!   keeps following the pointer outside the window. A drag must name the press (or touch) that started it, so
//!   the thread also listens to the seat's pointer and touch for their serials.
//! - **In:** a drag over the window is reported to egui the way winit reports one on X11:
//!   hovered files and the pointer moving with it, then dropped files. The app's existing drop
//!   handling takes it from there (a terminal types the paths, an explorer moves the files, or
//!   copies them when the drag's source only allows a copy).
//! - **Move vs copy:** drags out offer both; drags in prefer a move. As with Thunar or
//!   Nautilus, the side that receives a move moves the files itself; the source just re-reads
//!   its listings once the drag is finished.
//! - **First device:** Hyprland sends drags and the clipboard only to the first data device a
//!   client made, and egui's clipboard (smithay-clipboard) makes one as the window opens. So
//!   `main` creates this one first (`prepare`, on its own event loop, before eframe opens the
//!   window), and with it nex reads the clipboard itself: a paste key (see `note_paste_key`)
//!   becomes a paste of the selection this device was offered. The app holding the clipboard
//!   can take seconds to send it, so it's read on a worker thread and lands on a later frame
//!   (see `paste`, which also says how typing keeps its order meanwhile).
//! - **Touch:** sway keeps a finger's drag on the window it started in, so this window passes
//!   it on to the nex under the finger itself (see `relay`).
//!
//! `connection.rs`: the Wayland connection and its thread's loop (`Early`, `Dnd::connect`).
//! `drag_out.rs`: dragging files out of this window: the data source and the drag icon.
//! `wayland.rs`: the compositor's events: the `Dispatch` impls that feed `State`.

// Before the `mod` lines, so that child modules see it.
macro_rules! trace {
    ($($t:tt)*) => { log(format_args!($($t)*)) };
}

mod connection;
mod drag_out;
mod paste;
mod relay;
mod wayland;

use connection::{Early, read_until_closed};
use drag_out::SourceData;

use std::io::Read;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use egui::{DroppedFile, Event, HoveredFile, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_data_device::WlDataDevice;
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::wl_touch::WlTouch;
use wayland_client::{Connection, Proxy, QueueHandle};

use crate::platform::{ClipboardFiles, dnd_log as log};
use crate::uri::{file_uri, parse_paths};

const URI_LIST: &str = "text/uri-list";
const TEXT: &str = "text/plain;charset=utf-8";
const PNG: &str = "image/png";
/// Text types a pasted selection may come in, best first.
const PASTE_TYPES: [&str; 5] = [TEXT, "UTF8_STRING", "text/plain", "TEXT", "STRING"];
/// How long a paste waits for the app holding the clipboard to send it.
const PASTE_TIMEOUT: Duration = Duration::from_secs(2);
/// The same for an image, which can be megabytes.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(8);
/// Image types a drop with no files (an image dragged out of a browser) is read as, best
/// first, with the extension it's saved under. Other `image/*` types come after these.
const DROP_IMAGE_TYPES: [(&str, &str); 4] = [(PNG, "png"), ("image/jpeg", "jpg"), ("image/gif", "gif"), ("image/webp", "webp")];

/// A paste key was pressed in the window since the last frame (set by `note_paste_key`).
static PASTE_KEY: AtomicBool = AtomicBool::new(false);

/// Lock state shared between the UI thread and the Wayland thread. A panic on either side while
/// it holds the lock poisons it; the state is still usable, so the other side carries on
/// rather than panicking too.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The data device made by `prepare`, before eframe opened the window, waiting for `Dnd::new`.
static EARLY: Mutex<Option<Early>> = Mutex::new(None);

/// What the background thread has seen, for the UI thread.
#[derive(Default)]
struct Shared {
    /// Serial of the latest button press or touch down on this client.
    press_serial: Option<u32>,
    /// A drag of files is over the window, at this surface-local position.
    hover: Option<(f64, f64)>,
    /// Files dropped on the window, with where, and whether the drag was a move.
    dropped: Vec<(Vec<PathBuf>, (f64, f64), bool)>,
    /// The window's size in surface coordinates, once drawn.
    size: Option<(f64, f64)>,
    /// The clipboard's offer to this device (what a paste reads).
    selection: Option<WlDataOffer>,
}

impl Shared {
    /// `at` (surface coordinates) is on the window, or its size isn't known yet.
    fn on_window(&self, (x, y): (f64, f64)) -> bool {
        self.size.is_none_or(|(w, h)| x >= 0.0 && y >= 0.0 && x < w && y < h)
    }
}

pub struct Dnd {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    surface: WlSurface,
    /// For drag icons (`None` if the compositor lacks them: drags go out without one).
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    shared: Arc<Mutex<Shared>>,
    /// An incoming drag was hovering last frame (so egui hears when it leaves).
    hovering: bool,
    /// Accepts touch drags relayed by other nex windows.
    _relay: Option<relay::Listener>,
    /// A drag out of this window was handed to the compositor at this position. The compositor
    /// keeps the release of the finger or button that started it, so the app is told the press
    /// ended (or it would think the finger is still down: a long press, a stuck drag).
    handed_off: Option<Pos2>,
    /// The touch the app saw last, still down (to end it after a hand-off).
    touch_down: Option<(TouchDeviceId, TouchId, Pos2)>,
    /// The files fed to egui last were dropped as a move (not a copy).
    drop_moves: bool,
    /// Pastes being read, and the typing held back behind them.
    pastes: paste::Queue,
    /// The copied files or image read for the paste that landed this frame.
    pasted_files: Option<ClipboardFiles>,
    /// Dropped to tell the thread to stop (see [`Drop`] for `Dnd`).
    stop: Option<std::io::PipeWriter>,
    /// Disconnects when the thread has stopped.
    stopped: std::sync::mpsc::Receiver<()>,
}

/// Stop the thread before the Wayland connection goes. `main` drops the event loop, which
/// disconnects from the display, after the app (and this) is dropped; a thread still
/// reading the display then would use freed memory and crash nex as it quits.
impl Drop for Dnd {
    fn drop(&mut self) {
        self.stop.take();
        // Waits for the thread, but never holds up quitting for long.
        let _ = self.stopped.recv_timeout(Duration::from_secs(1));
    }
}

impl Dnd {
    /// Set up on the window's Wayland connection; `None` on X11 or if the compositor lacks
    /// drag and drop.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) =
            (cc.display_handle().ok()?.as_raw(), cc.window_handle().ok()?.as_raw())
        else {
            return None;
        };
        match Self::connect(cc.egui_ctx.clone(), display.display.as_ptr(), window.surface.as_ptr()) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("nex: drag and drop with other windows is unavailable: {e}");
                None
            }
        }
    }

    /// Make the data device on `event_loop`'s connection now, before eframe opens the window
    /// (and egui's clipboard makes its own device): see "First device" above. `new` picks it up.
    pub fn prepare(event_loop: &impl HasDisplayHandle) {
        let Ok(handle) = event_loop.display_handle() else { return };
        let RawDisplayHandle::Wayland(display) = handle.as_raw() else { return };
        match Early::connect(display.display.as_ptr()) {
            Ok(early) => *lock(&EARLY) = Some(early),
            Err(e) => trace!("prepare: {e}"),
        }
    }

    /// A paste key went down in the window. egui only pastes what its own clipboard holds,
    /// which on Hyprland is never offered anything, so the next frame pastes the selection
    /// this device holds instead.
    pub fn note_paste_key() {
        PASTE_KEY.store(true, Ordering::Relaxed);
    }

    /// Ask the app holding the clipboard for its contents: its text, and its copied files and
    /// image too if `files` says the paste would use them (it's only asked when the clipboard
    /// offers either). Doesn't wait for them: `Pipes::read` does, on a worker thread. The
    /// requests are made here, on the UI thread, so the worker never touches the Wayland
    /// connection (which may be gone before a slow read ends, see [`Drop`] for `Dnd`).
    fn paste_pipes(&self, files: impl FnOnce() -> bool) -> paste::Pipes {
        let Some(offer) = lock(&self.shared).selection.clone() else { return paste::Pipes::default() };
        let Some(types) = offer.data::<OfferData>().map(|data| lock(&data.types).clone()) else { return paste::Pipes::default() };
        let has = |t: &str| types.iter().any(|x| x == t);
        let receive = |mime: &str| {
            let (reader, writer) = std::io::pipe().ok()?;
            offer.receive(mime.into(), writer.as_fd());
            Some(reader)
        };
        let text = PASTE_TYPES.into_iter().find(|t| has(t));
        if text.is_none() {
            trace!("paste: no text in the clipboard ({types:?})");
        }
        let files = (has(URI_LIST) || has(PNG)) && files();
        let pipes = paste::Pipes {
            text: text.and_then(receive),
            uris: (files && has(URI_LIST)).then(|| receive(URI_LIST)).flatten(),
            png: (files && has(PNG)).then(|| receive(PNG)).flatten(),
        };
        // An unsent request is never answered: the read would only time out.
        if self.conn.flush().is_err() {
            return paste::Pipes::default();
        }
        pipes
    }

    /// Copied files (a file manager's copy) or an image (a screenshot) on the clipboard, for
    /// the paste that landed this frame: read with it if `feed` was told the paste would use
    /// them, so this never waits. `None` on any other frame.
    pub fn clipboard_files(&mut self) -> Option<ClipboardFiles> {
        self.pasted_files.take()
    }

    /// Files from another window were dropped on this one: bring it to the front (keyboard
    /// focus), as a drop within the window focuses the pane it landed on.
    pub fn focus_window(&self) {
        std::thread::spawn(relay::focus_this_window);
    }

    /// The files dropped this frame (egui's `dropped_files`) came from a drag that moves them;
    /// otherwise they're copied.
    pub fn drop_moves(&self) -> bool {
        self.drop_moves
    }

    /// Before each frame: report an incoming drag to egui as winit does on X11, and a paste
    /// key egui couldn't paste for.
    ///
    /// The paste never waits for the clipboard here: the key starts a read on a worker thread
    /// and the paste lands on the frame after the read ends, as an `Event::Paste`, or, with no
    /// text read, as the paste key the app looks for (`platform::take_paste_key`). Keyboard
    /// input typed meanwhile is held to follow it; `paste` has the rules. `uploads_files` says
    /// whether a paste now would use the clipboard's copied files or image (then they're read
    /// too, for `clipboard_files`); it's only called for a paste key.
    pub fn feed(&mut self, ctx: &egui::Context, raw: &mut RawInput, uploads_files: impl FnOnce() -> bool) {
        self.pasted_files = None;
        let egui_pasted = raw.events.iter().any(|e| matches!(e, Event::Paste(_)));
        let holding = self.pastes.len() > 0;
        self.pastes.hold(raw);
        if PASTE_KEY.swap(false, Ordering::Relaxed) {
            // The app takes a paste key with no `Event::Paste` in its frame as a paste without
            // text, so the key is kept from it until its paste lands.
            if !egui_pasted {
                let shift = crate::platform::take_paste_key().unwrap_or(raw.modifiers.shift);
                let ctx = ctx.clone();
                self.pastes.request(self.paste_pipes(uploads_files), shift, raw.modifiers, move || ctx.request_repaint());
            } else if holding {
                // egui pasted from its own clipboard, and that paste is held with the rest.
                crate::platform::take_paste_key();
            }
        }
        let queued = self.pastes.len();
        if let Some(landed) = self.pastes.release(raw) {
            trace!("paste: landed ({})", if landed.text { "text" } else { "no text" });
            self.pasted_files = landed.files;
            if !landed.text {
                crate::platform::paste_key_pressed(landed.shift);
            }
        }
        // What is left that isn't waiting for a read goes in the next frame: draw one.
        if (1..queued).contains(&self.pastes.len()) {
            ctx.request_repaint();
        }
        let (hover, dropped) = {
            let mut s = lock(&self.shared);
            let size = ctx.content_rect().size() * ctx.zoom_factor();
            s.size = Some((size.x as f64, size.y as f64));
            (s.hover, std::mem::take(&mut s.dropped))
        };
        // Surface coordinates are logical pixels; egui points are those over the zoom.
        let to_pos = |(x, y): (f64, f64)| Pos2::new(x as f32, y as f32) / ctx.zoom_factor();
        if !dropped.is_empty() {
            trace!("delivering {} drop(s) to the app", dropped.len());
        }
        // End the press that a drag out of this window took with it.
        for e in &raw.events {
            if let Event::Touch { device_id, id, phase, pos, .. } = *e {
                self.touch_down = matches!(phase, TouchPhase::Start | TouchPhase::Move).then_some((device_id, id, pos));
            }
        }
        if let Some(at) = self.handed_off.take() {
            trace!("ending the press that started the drag");
            if let Some((device_id, id, pos)) = self.touch_down.take() {
                raw.events.push(Event::Touch { device_id, id, phase: TouchPhase::Cancel, pos, force: None });
            }
            raw.events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: raw.modifiers });
            raw.events.push(Event::PointerGone);
        }
        for (paths, at, moves) in dropped {
            self.drop_moves = moves;
            raw.events.push(Event::PointerMoved(to_pos(at)));
            raw.dropped_files.extend(paths.into_iter().map(|p| DroppedFile { path: Some(p), ..Default::default() }));
        }
        if let Some(at) = hover {
            raw.events.push(Event::PointerMoved(to_pos(at)));
            raw.hovered_files.push(HoveredFile::default());
        } else if self.hovering {
            raw.events.push(Event::PointerGone);
        }
        self.hovering = hover.is_some();
    }
}

/// What an offered drag (or selection) carries.
#[derive(Default)]
struct OfferData {
    uris: AtomicBool,
    /// Every type it's offered as.
    types: Mutex<Vec<String>>,
    /// The action the compositor settled on for the drag (`DndAction` bits).
    action: AtomicU32,
}

impl OfferData {
    fn moves(&self) -> bool {
        self.action.load(Ordering::Relaxed) == DndAction::Move.bits()
    }

    /// The image type to read a drop as when it carries no local files, with the extension
    /// to save it under. A browser's image drag offers the image's URL as `text/uri-list`
    /// (an `https://` one, not a file) and the image itself as `image/png` and the like.
    fn image_type(&self) -> Option<(String, String)> {
        let types = lock(&self.types);
        for (mime, ext) in DROP_IMAGE_TYPES {
            if types.iter().any(|t| t == mime) {
                return Some((mime.to_string(), ext.to_string()));
            }
        }
        let other = types.iter().find(|t| t.starts_with("image/") && !t.contains(';'))?;
        let ext = other["image/".len()..].trim_start_matches("x-").split('+').next().unwrap_or("img").to_string();
        Some((other.clone(), ext))
    }
}

/// The background thread's state.
struct State {
    ctx: egui::Context,
    conn: Connection,
    shared: Arc<Mutex<Shared>>,
    seat: Option<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    pointer: Option<WlPointer>,
    touch: Option<WlTouch>,
    /// The drag over the window now, if it carries files (or an image).
    offer: Option<WlDataOffer>,
    /// Where the drag over this window's surface is now (possibly off the window).
    at: Option<(f64, f64)>,
    /// The other nex windows, looked up once per drag the first time it goes off the window.
    layout: Option<Option<relay::Layout>>,
    /// The nex window a drag off this one is being relayed to.
    relaying_to: Option<u32>,
}

/// Where dropped files go.
enum Dest {
    /// This window, at this position.
    Here((f64, f64)),
    /// Another nex window (process id), at this position in it.
    Relay(u32, (f64, f64)),
}

impl State {
    fn set_hover(&self, hover: Option<(f64, f64)>) {
        lock(&self.shared).hover = hover;
        self.ctx.request_repaint();
    }

    /// The drag moved to `at`. On the window it hovers here; off it (a finger's drag, which
    /// sway leaves with this window), it's relayed to the nex window under it, if any.
    fn track(&mut self, at: (f64, f64)) {
        self.at = Some(at);
        if lock(&self.shared).on_window(at) {
            self.stop_relaying();
            self.set_hover(Some(at));
            return;
        }
        self.set_hover(None);
        let target = self.relay_target(at);
        if target.map(|(pid, _)| pid) != self.relaying_to {
            self.stop_relaying();
        }
        if let Some((pid, (x, y))) = target {
            relay::send(pid, &format!("hover {x} {y}\n"));
            self.relaying_to = Some(pid);
        }
    }

    fn relay_target(&mut self, at: (f64, f64)) -> Option<(u32, (f64, f64))> {
        self.layout.get_or_insert_with(relay::Layout::query).as_ref()?.target(at)
    }

    fn stop_relaying(&mut self) {
        if let Some(pid) = self.relaying_to.take() {
            relay::send(pid, "leave\n");
        }
    }

    /// The drag is over (dropped or gone).
    fn end_drag(&mut self) {
        self.stop_relaying();
        self.at = None;
        self.layout = None;
        self.set_hover(None);
    }

    /// Read the dropped file list on another thread (the drag may come from this very
    /// process, whose source answers on this thread), then deliver it.
    fn receive_drop(&mut self, offer: WlDataOffer, dest: Dest) {
        // Before version 3 there are no actions: a drop is a copy.
        let moves = offer.version() >= 3 && offer.data::<OfferData>().is_some_and(OfferData::moves);
        trace!("receiving drop (offer v{}), move: {moves}", offer.version());
        let data = offer.data::<OfferData>();
        let uris = data.is_some_and(|d| d.uris.load(Ordering::Relaxed));
        let image = data.and_then(OfferData::image_type);
        let reader = if uris {
            let Ok((reader, writer)) = std::io::pipe() else { return };
            offer.receive(URI_LIST.into(), writer.as_fd());
            drop(writer);
            let _ = self.conn.flush();
            Some(reader)
        } else {
            None
        };
        let (conn, shared, ctx) = (self.conn.clone(), self.shared.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut reader) = reader {
                let _ = reader.read_to_string(&mut text);
            }
            let mut paths = parse_paths(&text);
            trace!("received {} bytes, {} existing path(s)", text.len(), paths.len());
            // No local files (a browser's image, whose URI is a web URL): save the image
            // itself and drop that file, so a terminal types its path as for any file.
            if paths.is_empty()
                && let Some((mime, ext)) = image
                && let Some(path) = receive_image(&conn, &offer, &mime, &ext)
            {
                text = file_uri(&path);
                paths = vec![path];
            }
            if offer.version() >= 3 {
                offer.finish();
            }
            offer.destroy();
            let _ = conn.flush();
            match dest {
                Dest::Here(at) if !paths.is_empty() => {
                    lock(&shared).dropped.push((paths, at, moves));
                    ctx.request_repaint();
                }
                Dest::Relay(pid, (x, y)) => {
                    let verb = if moves { "move" } else { "drop" };
                    relay::send(pid, &format!("{verb} {x} {y}\n{text}"));
                }
                Dest::Here(_) => {}
            }
        });
    }
}

/// Read a drop's image as `mime` and save it to a temp file (see `platform::save_image`).
fn receive_image(conn: &Connection, offer: &WlDataOffer, mime: &str, ext: &str) -> Option<PathBuf> {
    let (reader, writer) = std::io::pipe().ok()?;
    offer.receive(mime.into(), writer.as_fd());
    drop(writer);
    conn.flush().ok()?;
    let bytes = read_until_closed(reader, IMAGE_TIMEOUT).filter(|b| !b.is_empty())?;
    trace!("received {} bytes of {mime}", bytes.len());
    match crate::platform::save_image(&bytes, "dropped", ext) {
        Ok(path) => Some(path),
        Err(e) => {
            trace!("couldn't save the dropped image: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poisoned_lock_still_opens() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let held = shared.clone();
        let panicked = std::thread::spawn(move || {
            let _guard = lock(&held);
            panic!("poison the lock");
        })
        .join();
        assert!(panicked.is_err() && shared.is_poisoned());
        lock(&shared).hover = Some((1.0, 2.0));
        assert_eq!(lock(&shared).hover, Some((1.0, 2.0)));
    }

    #[test]
    fn dropped_images_prefer_png() {
        let offer = |types: &[&str]| OfferData { types: Mutex::new(types.iter().map(|t| t.to_string()).collect()), ..Default::default() };
        let pick = |types: &[&str]| offer(types).image_type();
        // Firefox: the page's URL as a uri-list, the image in several formats.
        assert_eq!(pick(&["text/x-moz-url", URI_LIST, "text/html", "image/jpeg", PNG]), Some((PNG.into(), "png".into())));
        assert_eq!(pick(&["image/svg+xml"]), Some(("image/svg+xml".into(), "svg".into())));
        assert_eq!(pick(&[URI_LIST, TEXT]), None);
    }
}
