//! What dragging files between windows needs on every OS: the picture of what is dragged, and the
//! debug log of each step. The drag itself is each backend's `Dnd`.

/// `NEX_DEBUG_DND=1` logs each step of a drag between windows to stderr.
pub fn dnd_log(args: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("NEX_DEBUG_DND").is_some()) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        eprintln!("nex dnd {} {}.{:03}: {args}", std::process::id(), t.as_secs() % 100, t.subsec_millis());
    }
}

/// A picture of what is being dragged, for the OS to show under the pointer once a drag
/// leaves the window (where nex can no longer draw it). Only the Linux backend hands it to
/// the OS so far; elsewhere it is built and dropped.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct DragImage {
    /// Premultiplied RGBA, row by row.
    pub pixels: Vec<[u8; 4]>,
    /// Width and height in pixels.
    pub size: [usize; 2],
    /// Pixels per logical pixel of the window (a Wayland buffer scale).
    pub scale: i32,
    /// Where the pointer is on the image, in logical pixels from its top-left corner.
    pub hotspot: [i32; 2],
}
