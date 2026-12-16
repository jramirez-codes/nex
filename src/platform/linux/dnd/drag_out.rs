//! Dragging files out of this window to other apps: the data source nex offers the compositor
//! and the icon under the pointer.

use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};
use std::path::PathBuf;
use std::sync::Mutex;

use egui::Pos2;
use wayland_client::Proxy;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_client::protocol::wl_shm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;

use super::{Dnd, TEXT, URI_LIST, lock, log};
use crate::platform::DragImage;
use crate::uri::file_uri;

impl Dnd {
    /// Hand `paths` to the compositor as a drag out of this window, continuing the press that
    /// is dragging them now (at `at`, in egui points), showing `image` under the pointer.
    /// Returns false if there's no press to continue.
    pub fn start_drag(&mut self, paths: &[PathBuf], at: Pos2, image: Option<DragImage>) -> bool {
        let Some(serial) = lock(&self.shared).press_serial else {
            trace!("start_drag: no press serial yet");
            return false;
        };
        trace!("start_drag: {} path(s), serial {serial}", paths.len());
        let data = SourceData {
            uri_list: paths.iter().map(|p| file_uri(p) + "\r\n").collect(),
            text: paths.iter().map(|p| crate::platform::shell_quote(p)).collect::<Vec<_>>().join(" "),
            icon: Mutex::new(None),
        };
        let source = self.manager.create_data_source(&self.qh, data);
        source.offer(URI_LIST.into());
        source.offer(TEXT.into());
        if source.version() >= 3 {
            // The receiver picks: a file manager (or another nex) moves the files by default.
            source.set_actions(DndAction::Copy | DndAction::Move);
        }
        let icon = image.and_then(|img| self.icon_surface(&img).map(|i| (i, img.hotspot)));
        self.device.start_drag(Some(&source), &self.surface, icon.as_ref().map(|(i, _)| &i.surface), serial);
        if let Some((icon, [hx, hy])) = icon {
            // The icon's top-left starts at the pointer: move it so the pointer is where the
            // file was grabbed.
            if icon.surface.version() >= 5 {
                icon.surface.offset(-hx, -hy);
                icon.surface.attach(Some(&icon.buffer), 0, 0);
            } else {
                icon.surface.attach(Some(&icon.buffer), -hx, -hy);
            }
            icon.surface.damage(0, 0, i32::MAX, i32::MAX);
            icon.surface.commit();
            // Kept until the drag ends (see the source's events).
            match source.data::<SourceData>() {
                Some(data) => *lock(&data.icon) = Some(icon),
                // Not a source of ours (it always is): nothing would destroy the icon later.
                None => icon.destroy(),
            }
        }
        self.handed_off = Some(at);
        self.conn.flush().is_ok()
    }

    /// A surface showing `img`, for a drag icon.
    fn icon_surface(&self, img: &DragImage) -> Option<DragIcon> {
        let (compositor, shm) = (self.compositor.as_ref()?, self.shm.as_ref()?);
        let [w, h] = img.size;
        if w == 0 || h == 0 {
            return None;
        }
        // ARGB8888 is premultiplied, little-endian: B, G, R, A in memory.
        let bytes: Vec<u8> = img.pixels.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]).collect();
        // SAFETY: plain syscall; the name is a valid C string and the fd is checked.
        let fd = unsafe { libc::memfd_create(c"nex-drag-icon".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            trace!("drag icon: memfd_create failed");
            return None;
        }
        // SAFETY: `fd` was just created and is owned by nothing else.
        let mut file = std::fs::File::from(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) });
        file.write_all(&bytes).ok()?;
        let len = i32::try_from(bytes.len()).ok()?;
        let pool = shm.create_pool(file.as_fd(), len, &self.qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888, &self.qh, ());
        let surface = compositor.create_surface(&self.qh, ());
        if surface.version() >= 3 {
            surface.set_buffer_scale(img.scale.max(1));
        }
        trace!("drag icon: {w}x{h} px, scale {}, hotspot {:?}", img.scale, img.hotspot);
        Some(DragIcon { surface, buffer, pool })
    }
}

/// What a drag out of this window offers.
pub(super) struct SourceData {
    pub(super) uri_list: String,
    pub(super) text: String,
    /// The icon following the pointer, destroyed when the drag ends.
    pub(super) icon: Mutex<Option<DragIcon>>,
}

/// The surface (and its memory) showing a drag's icon.
pub(super) struct DragIcon {
    surface: WlSurface,
    buffer: WlBuffer,
    pool: WlShmPool,
}

impl DragIcon {
    pub(super) fn destroy(self) {
        self.surface.destroy();
        self.buffer.destroy();
        self.pool.destroy();
    }
}
