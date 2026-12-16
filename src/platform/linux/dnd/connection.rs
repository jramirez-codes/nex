//! The Wayland connection the drag-and-drop thread runs on: the data device made before the
//! window opens (`Early`), the thread's dispatch loop, and reading a pipe to its end.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wayland_client::backend::{Backend, ObjectId, WaylandError};
use wayland_client::protocol::wl_data_device::WlDataDevice;
use wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, EventQueue, Proxy};

use super::{Dnd, EARLY, Shared, State, lock, log, paste, relay};

/// A connection with its data device made, its events queued until the thread starts.
pub(super) struct Early {
    /// The `wl_display` it was made on, to check `Dnd::new` gets the same one.
    display: usize,
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
}

impl Early {
    pub(super) fn connect(display: *mut std::ffi::c_void) -> Result<Self, String> {
        // SAFETY: the pointer comes from winit's live event loop, which outlives the app (and
        // so this connection and its thread, which only use it through libwayland).
        let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
        let mut queue: EventQueue<State> = conn.new_event_queue();
        let qh = queue.handle();
        let mut state = State {
            // Replaced by the app's context before the thread starts.
            ctx: egui::Context::default(),
            conn: conn.clone(),
            shared: Arc::new(Mutex::new(Shared::default())),
            seat: None,
            manager: None,
            compositor: None,
            shm: None,
            pointer: None,
            touch: None,
            offer: None,
            at: None,
            layout: None,
            relaying_to: None,
        };
        conn.display().get_registry(&qh, ());
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        let (Some(seat), Some(manager)) = (state.seat.clone(), state.manager.clone()) else {
            return Err("no seat or data device manager".into());
        };
        let device = manager.get_data_device(&seat, &qh, ());
        conn.flush().map_err(|e| e.to_string())?;
        trace!("data device made");
        Ok(Self { display: display as usize, conn, queue, state, manager, device })
    }
}

/// `blocking_dispatch` in a loop, that also wakes when `stop` is readable or closed, and then
/// returns, leaving the socket alone. Returns too when the connection fails.
fn dispatch_until_stopped(queue: &mut EventQueue<State>, state: &mut State, stop: &std::io::PipeReader) {
    use std::os::fd::AsRawFd;
    let would_block = |e: &WaylandError| matches!(e, WaylandError::Io(e) if e.kind() == std::io::ErrorKind::WouldBlock);
    loop {
        if queue.dispatch_pending(state).is_err() {
            return;
        }
        match queue.flush() {
            Err(e) if !would_block(&e) => return,
            _ => {}
        }
        // `None`: events arrived for this queue meanwhile; dispatch them first.
        let Some(guard) = queue.prepare_read() else { continue };
        let mut fds = [
            libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: two valid pollfds for open fds.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue; // Dropping `guard` cancels the read.
            }
            return;
        }
        if fds[1].revents != 0 {
            trace!("dispatch thread stopping");
            return;
        }
        if fds[0].revents != 0 {
            match guard.read() {
                Err(e) if !would_block(&e) => return,
                _ => {}
            }
        }
    }
}

/// Read `reader` to its end, giving up (`None`) after `timeout`.
pub(super) fn read_until_closed(mut reader: std::io::PipeReader, timeout: Duration) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            trace!("paste: timed out");
            return None;
        }
        let mut pfd = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd for an open fd.
        let ready = unsafe { libc::poll(&mut pfd, 1, left.as_millis().clamp(1, i32::MAX as u128) as i32) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            continue;
        }
        match reader.read(&mut buf) {
            Ok(0) => return Some(out),
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

impl Dnd {
    pub(super) fn connect(ctx: egui::Context, display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Result<Self, String> {
        let early = lock(&EARLY).take().filter(|e| e.display == display as usize);
        let Early { conn, mut queue, mut state, manager, device, .. } = match early {
            Some(e) => e,
            None => {
                trace!("no data device made before the window: making one now");
                Early::connect(display)?
            }
        };
        // SAFETY: the pointer comes from the live winit window, which outlives the app (and
        // so this struct and its thread, which only use it through libwayland).
        let surface_id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.map_err(|e| e.to_string())?;
        let surface = WlSurface::from_id(&conn, surface_id).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let shared = state.shared.clone();
        let _relay = relay::listen(shared.clone(), ctx.clone());
        state.ctx = ctx;
        let (compositor, shm) = (state.compositor.clone(), state.shm.clone());
        conn.flush().map_err(|e| e.to_string())?;

        let (stop_rx, stop) = std::io::pipe().map_err(|e| e.to_string())?;
        let (done, stopped) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("nex-wl-dnd".into())
            .spawn(move || {
                dispatch_until_stopped(&mut queue, &mut state, &stop_rx);
                // Let go of the connection's objects while the display is still there.
                drop((queue, state));
                drop(done);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            conn,
            qh,
            manager,
            device,
            surface,
            compositor,
            shm,
            shared,
            hovering: false,
            _relay,
            handed_off: None,
            touch_down: None,
            drop_moves: false,
            pastes: paste::Queue::default(),
            pasted_files: None,
            stop: Some(stop),
            stopped,
        })
    }
}
